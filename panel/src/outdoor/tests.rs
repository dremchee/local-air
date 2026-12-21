use super::*;
use crate::{app::App, location::Selection, nav::Page};
use serde_json::json;
use std::net::TcpListener;

const NOON: i64 = 1_797_411_600;

pub(super) fn report() -> Value {
    let hours: Vec<_> = (0..24)
        .map(|i| {
            json!({
                "at_s": NOON + i * 3600, "temp": -6, "sky": "sun", "aqi": 43
            })
        })
        .collect();
    json!({"status":"ready", "city":"Europe/Moscow", "source":"open_meteo_v1",
    "issued_s":NOON, "hourly":hours, "uv":1, "daily":[
        {"at_s":NOON,"low":-10,"high":-3,"day":"sun","night":"moon"}
    ]})
}

pub(super) fn station() -> (App, Outdoor) {
    let mut nav = App::co2();
    nav.navigation.page = Page::Summary;
    nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
    nav.sync_display_time(Some(NOON));
    let mut feed = Feed::new("127.0.0.1:1".parse().unwrap()).unwrap();
    feed.hour = nav.outdoor_key();
    assert!(feed.hour.is_some());
    (
        nav,
        Outdoor {
            feed,
            next_poll: None,
        },
    )
}

fn finish(feed: &Feed) {
    let end = Instant::now() + Duration::from_secs(3);
    while !feed.request.as_ref().unwrap().worker.is_finished() {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(1));
    }
}

fn deliver(panel: &mut Outdoor, nav: &mut App, now: Instant, response: Outcome) -> bool {
    assert!(panel.feed.request.is_none());
    panel.feed.request = Some(Request {
        worker: thread::spawn(move || response),
        obsolete: false,
    });
    finish(&panel.feed);
    let redraw = panel.update(nav, now);
    assert!(panel.feed.request.is_none());
    redraw
}

#[test]
fn only_a_valid_report_resets_backoff_even_without_a_redraw() {
    let (mut nav, mut panel) = station();
    let mut now = Instant::now();
    let mut other = report();
    other["city"] = json!("Asia/Kathmandu");
    let mut stale = report();
    stale["issued_s"] = json!(NOON - 1);
    let mut broken = report();
    broken["hourly"][7]["at_s"] = json!(NOON);
    for (reply, seconds) in [
        (Ok(other), 60),
        (Ok(stale), 120),
        (Ok(broken), 240),
        (Err(()), 300),
        (Err(()), 300),
    ] {
        deliver(&mut panel, &mut nav, now, reply);
        assert!(!nav.outdoor_ready());
        now += Duration::from_secs(seconds);
        assert_eq!(panel.feed.next, Some(now));
        assert!(!panel.update(&mut nav, now - Duration::from_secs(1)));
        assert_eq!(panel.feed.next, Some(now));
        assert!(panel.feed.request.is_none());
    }
    assert!(deliver(&mut panel, &mut nav, now, Ok(report())));
    assert!(nav.outdoor_ready());
    assert_eq!(panel.feed.next, Some(now + REFRESH));
    now += REFRESH;
    assert!(!deliver(&mut panel, &mut nav, now, Ok(report())));
    assert_eq!(panel.feed.next, Some(now + REFRESH));
    now += REFRESH;
    deliver(&mut panel, &mut nav, now, Err(()));
    assert_eq!(panel.feed.next, Some(now + RETRY_MIN));
}

#[test]
fn a_rejected_future_report_cannot_appear_without_another_request() {
    let (mut nav, mut panel) = station();
    let mut future = report();
    future["issued_s"] = json!(NOON + 5);
    let now = Instant::now();
    deliver(&mut panel, &mut nav, now, Ok(future));
    assert!(!nav.outdoor_ready());
    nav.sync_display_time(Some(NOON + 6));
    panel.update(&mut nav, now + Duration::from_secs(6));
    assert!(!nav.outdoor_ready());
    assert_eq!(panel.feed.next, Some(now + RETRY_MIN));
}

#[test]
fn partial_reports_keep_weather_until_relay_can_refresh_missing_values() {
    for field in ["/uv", "/hourly/0/aqi"] {
        let (mut nav, mut panel) = station();
        let mut partial = report();
        *partial.pointer_mut(field).unwrap() = Value::Null;
        let now = Instant::now();
        deliver(&mut panel, &mut nav, now, Ok(partial));
        assert!(nav.outdoor_ready());
        assert_eq!(panel.feed.next, Some(now + PARTIAL_REFRESH));
        nav.sync_display_time(Some(NOON + 60));
        assert!(panel.update(&mut nav, now + Duration::from_secs(60)));
        assert_eq!(panel.feed.next, Some(now + PARTIAL_REFRESH));
        let mut full = report();
        full["uv"] = json!(0);
        full["hourly"][0]["aqi"] = json!(0);
        let next = now + PARTIAL_REFRESH;
        deliver(&mut panel, &mut nav, next, Ok(full));
        assert!(nav.outdoor_ready());
        assert_eq!(panel.feed.next, Some(next + REFRESH));
    }
}

#[test]
fn reopening_weather_hides_expired_observations_while_refreshing() {
    let (mut nav, mut panel) = station();
    nav.editors.weather.load(Config {
        kind: Kind::Json,
        url: "http://127.0.0.1:1/weather".into(),
        ..Config::default()
    });
    let now = Instant::now();
    nav.sync_display_time(Some(NOON + 3599));
    assert!(deliver(
        &mut panel,
        &mut nav,
        now,
        Ok(json!({"temperature":6}))
    ));
    nav.sync_display_time(Some(NOON + 3600));
    panel.update(&mut nav, now + Duration::from_secs(1));
    assert!(nav.outdoor_ready());
    assert!(panel.feed.request.is_none());
    nav.navigation.page = Page::Sensors;
    panel.update(&mut nav, now + Duration::from_secs(2));
    nav.navigation.page = Page::Summary;
    nav.sync_display_time(Some(NOON + 3600 + 50 * 60));
    let reopened = now + Duration::from_secs(1 + 50 * 60);
    assert!(panel.update(&mut nav, reopened));
    assert!(!nav.outdoor_ready());
    assert!(panel.feed.request.is_some());
    assert_eq!(panel.feed.retry, RETRY_MIN);
}

#[test]
fn observation_expiry_does_not_count_as_a_failed_refresh() {
    let (mut nav, mut panel) = station();
    nav.editors.weather.load(Config {
        kind: Kind::Json,
        url: "http://127.0.0.1:1/weather".into(),
        ..Config::default()
    });
    let now = Instant::now();
    deliver(&mut panel, &mut nav, now, Ok(json!({"temperature":6})));
    // The source clock counts whole seconds and may cross the boundary
    // before the monotonic deadline for the next request.
    nav.sync_display_time(Some(NOON + REFRESH.as_secs() as i64));
    panel.update(&mut nav, now + REFRESH - Duration::from_millis(100));
    assert!(!nav.outdoor_ready());
    assert_eq!(panel.feed.retry, RETRY_MIN);
    panel.update(&mut nav, now + REFRESH + Duration::from_secs(1));
    assert!(panel.feed.request.is_some());
}

#[test]
fn same_hour_clock_rollback_invalidates_the_latest_issue() {
    let (mut nav, mut panel) = station();
    let now = Instant::now();
    nav.sync_display_time(Some(NOON + 30));
    let mut latest = report();
    latest["issued_s"] = json!(NOON + 25);
    deliver(&mut panel, &mut nav, now, Ok(latest));
    assert!(nav.outdoor_ready());
    nav.sync_display_time(Some(NOON + 20));
    let rollback = now + Duration::from_secs(1);
    assert!(panel.update(&mut nav, rollback));
    assert!(!nav.outdoor_ready());
    assert_eq!(panel.feed.next, Some(rollback + RETRY_MIN));
    nav.sync_display_time(Some(NOON + 31));
    assert!(!panel.update(&mut nav, rollback + Duration::from_secs(11)));
    assert!(!nav.outdoor_ready());
}

fn serve(response: impl AsRef<[u8]> + Send + 'static) -> (SocketAddrV4, JoinHandle<()>) {
    serve_path("/v1/forecast", response)
}

fn serve_path(
    path: &'static str,
    response: impl AsRef<[u8]> + Send + 'static,
) -> (SocketAddrV4, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let SocketAddr::V4(addr) = listener.local_addr().unwrap() else {
        unreachable!();
    };
    let worker = thread::spawn(move || reply(&listener, path, response.as_ref()));
    (addr, worker)
}

fn reply(listener: &TcpListener, path: &str, response: &[u8]) {
    let (mut client, _) = listener.accept().unwrap();
    assert_eq!(request_path(&mut client), path);
    client.write_all(response).unwrap();
}

fn request_path(client: &mut std::net::TcpStream) -> String {
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        client.read_exact(&mut byte).unwrap();
        request.push(byte[0]);
    }
    assert!(request.ends_with(b"Accept: application/json\r\nConnection: close\r\n\r\n"));
    let line = std::str::from_utf8(&request)
        .unwrap()
        .lines()
        .next()
        .unwrap();
    let path = line
        .strip_prefix("GET ")
        .unwrap()
        .strip_suffix(" HTTP/1.1")
        .unwrap();
    path.to_owned()
}

pub(super) fn choose_paris(nav: &mut App, service: &mut Service) {
    use crate::{
        locale::Locale,
        location::View,
        settings,
        touch::Pointer,
        wifi::{Keyboard, KeyboardKey},
    };
    let initial = nav.screen.prefs;
    assert_eq!(initial.locale, Locale::En);
    let tap = |nav: &mut App, point| {
        nav.input(Pointer::Down(point));
        nav.input(Pointer::Up(point));
    };
    nav.navigation.page = Page::Location(View::Main);
    for _ in 0..2 {
        tap(nav, settings::row(0).center().into());
    }
    assert_eq!(nav.navigation.page, Page::Location(View::Search));
    let mut keyboard = Keyboard::default();
    keyboard.configure(Locale::En, true);
    let press = |nav: &mut App, target| {
        let mut point = None;
        keyboard.layout(|key, rect| {
            if key == target {
                point = Some(rect.center());
            }
        });
        tap(nav, point.unwrap().into());
    };
    for c in "paris".chars() {
        press(nav, KeyboardKey::Char(c));
    }
    for back in [true, false] {
        press(nav, KeyboardKey::Submit);
        assert_eq!(nav.navigation.page, Page::Location(View::Results));
        let deadline = Instant::now() + DEADLINE;
        while !service.update(nav, Instant::now()) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        if back {
            tap(nav, egui::pos2(60., 60.).into());
            assert_eq!(nav.navigation.page, Page::Location(View::Search));
            assert_eq!(nav.screen.prefs, initial);
        }
    }
    tap(nav, settings::row(0).center().into());
    assert_eq!(nav.navigation.page, Page::Location(View::Main));
    assert_eq!(nav.screen.prefs.location.place_id(), Some(2988507));
    assert_eq!(nav.screen.prefs.clock, initial.clock);
}

#[test]
fn named_city_round_trip_from_keyboard_through_reload_to_weather() {
    use crate::{locale::Locale, screen::Preferences};
    use std::fs;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let dir = std::env::temp_dir().join(format!(
        "city-roundtrip-{}-{}",
        std::process::id(),
        addr.port()
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("forecast.addr"), addr.to_string()).unwrap();
    let server = thread::spawn(move || {
        let places = json!({"places":[{
            "id":2988507, "name":"Paris", "country":"FR", "zone":"Europe/Paris",
            "latitude":48.85, "longitude":2.35
        }]});
        let mut forecast = report();
        forecast["source"] = json!("open_meteo_geo_v1");
        forecast["city"] = json!("Europe/Paris");
        forecast["place_id"] = json!(2988507);
        forecast["daily"][0]["at_s"] = json!(NOON + 2 * 3600);
        let mut searches = 0;
        // Background polling may ask for the previous city's forecast while
        // the search is open. Refuse it so only Paris can become ready.
        loop {
            let (mut client, _) = listener.accept().unwrap();
            let path = request_path(&mut client);
            let body = match path.as_str() {
                "/v1/places?name=paris&language=en" => {
                    searches += 1;
                    places.to_string()
                }
                "/v1/forecast?id=2988507" => forecast.to_string(),
                _ => {
                    client
                        .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                        .unwrap();
                    continue;
                }
            };
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            client.write_all(response.as_bytes()).unwrap();
            if path.starts_with("/v1/forecast") {
                assert_eq!(searches, 2);
                break;
            }
        }
    });
    let (mut nav, _) = station();
    nav.screen.prefs.locale = Locale::En;
    let initial = nav.screen.prefs;
    let mut service = Service::load(&dir, &mut nav);
    choose_paris(&mut nav, &mut service);
    nav.screen.prefs.save(&dir).unwrap();
    drop(service);
    let mut restored = App::co2();
    restored.screen.prefs = Preferences::load_station(&dir, "").unwrap();
    let city = restored.screen.prefs.location;
    assert_eq!(city.label(Locale::En), "Paris");
    assert_eq!(city.coordinates(), Some((48.85, 2.35)));
    assert_eq!(restored.screen.prefs.clock, initial.clock);
    restored.sync_display_time(Some(NOON));
    restored.navigation.page = Page::Summary;
    let mut service = Service::load(&dir, &mut restored);
    let mut now = Instant::now();
    let deadline = now + Duration::from_secs(4);
    while !restored.outdoor_ready() {
        assert!(Instant::now() < deadline);
        service.update(&mut restored, now);
        thread::sleep(Duration::from_millis(2));
        now += Duration::from_secs(1);
    }
    server.join().unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn relay_recovery_and_disabled_profile_make_no_more_requests_after_reload() {
    use crate::{settings, touch::Pointer};
    use std::{fs, io::ErrorKind};
    let (mut nav, _) = station();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let dir = std::env::temp_dir().join(format!(
        "weather-relay-{}-{}",
        std::process::id(),
        addr.port()
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("forecast.addr"), addr.to_string()).unwrap();
    let mut service = Service::load(&dir, &mut nav);
    let body = report().to_string();
    let ok = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    );
    let server = thread::spawn(move || {
        reply(&listener, "/v1/forecast", ok.as_bytes());
        reply(
            &listener,
            "/v1/forecast",
            b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n",
        );
        reply(&listener, "/v1/forecast", ok.as_bytes());
        listener
    });
    let mut now = Instant::now();
    for (delay, ready) in [(Duration::ZERO, true), (REFRESH, false), (RETRY_MIN, true)] {
        now += delay;
        service.update(&mut nav, now);
        let deadline = Instant::now() + Duration::from_secs(3);
        while nav.outdoor_ready() != ready {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
            now += Duration::from_secs(1);
            service.update(&mut nav, now);
        }
    }
    let listener = server.join().unwrap();
    listener.set_nonblocking(true).unwrap();
    nav.navigation.page = Page::Location(crate::location::View::Main);
    for index in [1, 0] {
        let p = settings::row(index).center();
        nav.input(Pointer::Down(p.into()));
        assert!(nav.input(Pointer::Up(p.into())));
    }
    assert!(service.update(&mut nav, now));
    assert_eq!(nav.editors.weather.current().kind, Kind::Off);
    assert!(!nav.outdoor_ready());
    for _ in 0..2 {
        for page in [Page::Summary, Page::Forecast] {
            now += REFRESH;
            nav.navigation.page = page;
            assert!(!service.update(&mut nav, now));
            assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
        }
        service = Service::load(&dir, &mut nav);
        assert_eq!(nav.editors.weather.current().kind, Kind::Off);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn city_change_in_settings_discards_the_old_worker_and_asks_for_the_new_city() {
    let (mut nav, mut panel) = station();
    let now = Instant::now();
    panel.feed.request = Some(Request {
        worker: thread::spawn(|| Ok(report())),
        obsolete: false,
    });
    finish(&panel.feed);
    nav.navigation.page = Page::Menu;
    nav.screen.prefs.location = Selection::from_key("America/New_York");
    panel.update(&mut nav, now);
    // The finished worker answered for the previous city, so its report is
    // dropped and a fresh request starts for the new one.
    assert!(!nav.outdoor_ready());
    assert!(!panel.feed.request.as_ref().unwrap().obsolete);
    assert_eq!(panel.feed.hour, nav.outdoor_key());
}

#[test]
fn timeout_then_city_round_trip_drops_the_old_worker_and_recovers_over_http() {
    let (mut nav, mut panel) = station();
    let now = Instant::now();
    // The socket accepts the TCP connection but never sends a response.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let SocketAddr::V4(addr) = silent.local_addr().unwrap() else {
        unreachable!()
    };
    panel.feed.request = Some(Request {
        worker: thread::spawn(move || {
            fetch(
                addr,
                Instant::now() + Duration::from_millis(100),
                "/v1/forecast",
            )
        }),
        obsolete: false,
    });
    finish(&panel.feed);
    panel.update(&mut nav, now);
    assert!(!nav.outdoor_ready());
    assert_eq!(panel.feed.next, Some(now + RETRY_MIN));

    let (send, receive) = std::sync::mpsc::channel();
    panel.feed.request = Some(Request {
        worker: thread::spawn(move || receive.recv().unwrap()),
        obsolete: false,
    });
    let next = now + RETRY_MIN;
    nav.screen.prefs.location = Selection::from_key("America/New_York");
    panel.update(&mut nav, next);
    assert!(panel.feed.request.as_ref().unwrap().obsolete);
    assert_eq!(panel.feed.retry, RETRY_MIN);
    nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
    send.send(Ok(report())).unwrap();
    finish(&panel.feed);
    let body = report().to_string();
    let (addr, server) = serve(format!(
        "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        body.len(),
        body
    ));
    panel.feed.endpoint = Endpoint::Relay(addr, None);
    panel.update(&mut nav, next);
    assert!(!nav.outdoor_ready());
    assert!(panel.feed.next.is_none());
    finish(&panel.feed);
    let recovered = next + Duration::from_secs(1);
    assert!(panel.update(&mut nav, recovered));
    assert!(nav.outdoor_ready());
    assert_eq!(panel.feed.next, Some(recovered + REFRESH));
    server.join().unwrap();
}

#[test]
fn replay_cannot_start_a_lan_query_or_change_its_clock_via_an_outdoor_refresh() {
    use crate::Preview;
    let (addr, server) = serve(
        b"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: 18\r\n\r\n{\"status\":\"ready\"}",
    );
    let mut outdoor = Outdoor {
        feed: Feed::new(addr).unwrap(),
        next_poll: None,
    };
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.app.navigation.page = Page::Summary;
    let stamp = 1_797_411_600_i64;
    let mut tick = Instant::now();
    for sample in [
        json!({"simulated":true,"version":1,"now_ms":0,"sensors":{},
            "forecast":{"source":"moscow_demo_v1","clock_s":stamp,"status":"offline"}}),
        json!({"simulated":true,"version":1,"now_ms":stamp*1000,"sensors":{}}),
    ] {
        ui.app.observe(&sample).unwrap();
        for _ in 0..3 {
            assert!(ui.app.outdoor_key().is_none());
            assert!(!outdoor.update(&mut ui.app, tick));
            assert!(outdoor.feed.request.is_none());
            tick += Duration::from_secs(1);
        }
    }
    ui.app
        .observe(&json!({"simulated":false,"version":1,"now_ms":stamp*1000,"sensors":{}}))
        .unwrap();
    assert!(ui.app.outdoor_key().is_some());
    assert!(outdoor.update(&mut ui.app, tick));
    let request = outdoor.feed.request.take().unwrap();
    assert_eq!(request.worker.join().unwrap().unwrap()["status"], "ready");
    server.join().unwrap();
}

#[test]
fn fetches_loopback_json_and_rejects_malformed_json() {
    let (addr, server) = serve(
        b"HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: 18\r\n\r\n{\"status\":\"ready\"}",
    );
    assert_eq!(
        fetch(addr, Instant::now() + DEADLINE, "/v1/forecast").unwrap()["status"],
        "ready",
    );
    server.join().unwrap();

    let (addr, server) =
        serve(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 3\r\n\r\n{??");
    assert!(fetch(addr, Instant::now() + DEADLINE, "/v1/forecast").is_err());
    server.join().unwrap();
}

#[test]
fn places_query_percent_encodes_utf8_and_reserved_bytes() {
    let (addr, server) = serve_path(
        "/v1/places?name=%D0%9D%D1%8C%D1%8E%20York%20%26%2B%2F%3F%25%3D%23&language=ru",
        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 14\r\n\r\n{\"results\":[]}",
    );
    let path = places_path("Нью York &+/?%=#", "ru");
    let result = fetch(addr, Instant::now() + DEADLINE, &path).unwrap();
    assert_eq!(result, json!({"results":[]}));
    server.join().unwrap();
}

#[test]
fn selected_place_id_changes_the_forecast_path_and_discards_the_old_reply() {
    let (addr, server) = serve_path(
        "/v1/forecast?id=123",
        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 10\r\n\r\n{\"id\":123}",
    );
    let mut feed = Feed::new(addr).unwrap();
    let now = Instant::now();
    feed.hour = Some((10, time::Date::MIN, "Europe/Moscow", None));
    feed.request = Some(Request {
        worker: thread::spawn(|| Ok(json!({"old": true}))),
        obsolete: false,
    });
    finish(&feed);

    let selected = Some((10, time::Date::MIN, "Europe/Moscow", Some(123)));
    assert!(feed.poll(now, selected, Some(NOON)).is_none());
    finish(&feed);
    assert_eq!(
        feed.poll(now, selected, Some(NOON)).unwrap().unwrap(),
        json!({"id":123})
    );
    server.join().unwrap();
}

#[test]
fn rejects_disallowed_endpoints_and_http_framing() {
    for addr in [
        "8.8.8.8:80",
        "169.254.1.1:80",
        "127.0.0.1:0",
        "100.64.1.1:80",
    ] {
        assert!(Feed::new(addr.parse().unwrap()).is_none());
    }
    for headers in [
        "Content-Length: 10\r\ncontent-length: 10",
        "Content-Length: 5\r\nTransfer-Encoding: chunked",
        "Content-Length: 12289",
        "Content-Length: +98",
    ] {
        let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{headers}");
        assert!(content_length(response.as_bytes()).is_err());
    }
}

#[cfg(unix)]
#[test]
fn loads_only_bounded_regular_endpoint_files() {
    let config = std::env::temp_dir().join(format!(
        "air-display-outdoor-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    std::fs::create_dir(&config).unwrap();
    let endpoint = config.join("endpoint");
    let alias = config.join("alias");
    assert!(Feed::load(&endpoint).is_none());
    assert!(Feed::load(&config).is_none());
    std::fs::write(&endpoint, "127.0.0.1:8000\n").unwrap();
    assert_eq!(
        Feed::load(&endpoint).unwrap().endpoint.relay().unwrap(),
        "127.0.0.1:8000".parse().unwrap()
    );
    std::os::unix::fs::symlink(&endpoint, &alias).unwrap();
    assert!(Feed::load(&alias).is_none());
    std::fs::write(&endpoint, format!("{}127.0.0.1:8000", " ".repeat(64))).unwrap();
    assert!(Feed::load(&endpoint).is_none());
    std::fs::remove_dir_all(config).unwrap();
}

#[test]
fn discards_obsolete_work_when_time_is_lost() {
    let mut feed = Feed::new("127.0.0.1:1".parse().unwrap()).unwrap();
    let now = Instant::now();
    feed.hour = Some((10, time::Date::MIN, "Europe/Moscow", None));
    let (send, receive) = std::sync::mpsc::channel();
    feed.request = Some(Request {
        worker: thread::spawn(move || receive.recv().unwrap()),
        obsolete: false,
    });
    assert!(feed.poll(now, None, None).is_none());
    assert!(feed.request.as_ref().unwrap().obsolete);
    send.send(Ok(serde_json::json!({"status": "ready"})))
        .unwrap();
    finish(&feed);
    assert!(feed.poll(now, None, None).is_none());
    assert!(feed.request.is_none());
    assert!(feed.next.is_none());
}

#[test]
fn full_provider_uses_correct_city_and_does_not_replace_data_on_check() {
    let (mut nav, _) = station();
    let local = Config {
        kind: Kind::Local,
        url: "http://127.0.0.1:8080/weather".into(),
        ..Default::default()
    };
    let mut data = report();
    data["source"] = json!("local_v1");
    assert!(nav.check_weather(&local, &data));
    nav.screen.prefs.location = Selection::default();
    assert!(nav.check_weather(&local, &data));
    assert!(nav.screen.prefs.location.key().is_none());
    nav.screen.prefs.location = Selection::named("Europe/Moscow", 123, "Рязань").unwrap();
    assert!(!nav.check_weather(&local, &data));
    data["place_id"] = json!(123);
    assert!(nav.check_weather(&local, &data));
    assert!(!nav.outdoor_ready());
    nav.editors.weather.load(local.clone());
    nav.outdoor_update(Some(Ok(&data)));
    assert!(nav.outdoor_ready());
    data["place_id"] = json!(124);
    assert!(!nav.check_weather(&local, &data));
    data["place_id"] = json!(123);
    data["hourly"] = json!([]);
    assert!(!nav.check_weather(&local, &data));
    assert!(nav.outdoor_ready());
}

#[test]
fn profile_override_and_disable_survive_restarts_including_bad_files() {
    use crate::{settings, touch::Pointer};
    use std::{fs, os::unix::fs::MetadataExt};
    let (mut nav, _) = station();
    let dir = std::env::temp_dir().join(format!(
        "weather-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("forecast.addr"), "127.0.0.1:8000").unwrap();
    let mut legacy = Service::load(&dir, &mut nav);
    assert_eq!(nav.editors.weather.current().kind, Kind::OpenMeteo);
    nav.open_weather();
    let open_meteo = settings::row(1).center();
    nav.input(Pointer::Down(open_meteo.into()));
    assert!(nav.input(Pointer::Up(open_meteo.into())));
    let (ticket, draft) = nav.editors.weather.take_check().unwrap();
    assert_eq!(draft.kind, Kind::OpenMeteoDirect);
    assert!(nav
        .editors
        .weather
        .checked(ticket, nav.check_weather(&draft, &report())));
    assert!(legacy.update(&mut nav, Instant::now()));
    assert!(dir.join("forecast.addr").is_file());
    let mut restarted = station().0;
    Service::load(&dir, &mut restarted);
    assert!(restarted.editors.weather.current() == &draft);
    assert!(matches!(
        Endpoint::from_config(
            restarted.editors.weather.current(),
            restarted.screen.prefs.location
        ),
        Some(Endpoint::OpenMeteo(_))
    ));
    let config = Config {
        kind: Kind::Json,
        url: "https://example.org/weather".into(),
        ..Default::default()
    };
    config.save(&dir, None).unwrap();
    let path = dir.join("weather.json");
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    let mut service = Service::load(&dir, &mut nav);
    assert!(nav.editors.weather.current() == &config);
    nav.screen.prefs.location = Selection::default();
    assert!(nav.outdoor_key().is_some());
    nav.outdoor_update(Some(Ok(&json!({"temperature":6}))));
    assert!(nav.outdoor_ready());
    assert!(!nav.outdoor_partial());
    nav.open_weather();
    let off = settings::row(0).center();
    nav.input(Pointer::Down(off.into()));
    assert!(nav.input(Pointer::Up(off.into())));
    assert!(service.update(&mut nav, Instant::now()));
    assert!(!nav.outdoor_ready());
    assert_eq!(nav.editors.weather.current().kind, Kind::Off);
    let (off, custom) = Config::load(&dir).unwrap();
    assert_eq!(off.kind, Kind::Off);
    assert!(custom.as_ref() == Some(&config));
    for contents in [None, Some("{")] {
        if let Some(text) = contents {
            fs::write(&path, text).unwrap();
        }
        let mut service = Service::load(&dir, &mut nav);
        nav.navigation.page = Page::Summary;
        assert!(!service.update(&mut nav, Instant::now()));
        assert_eq!(nav.editors.weather.current().kind, Kind::Off);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn one_city_drives_all_providers_and_legacy_queries_keep_a_fallback() {
    use crate::location::Selection;
    let city = Selection::named("Europe/Moscow", 500096, "Рязань")
        .unwrap()
        .with_coordinates(54.62696, 39.70415)
        .unwrap();
    let other = Selection::from_key("America/New_York");
    for (kind, needle, key) in [
        (Kind::MetNorway, "lat=54.6269&lon=39.7041", ""),
        (Kind::Wttr, "/54.62696,39.70415?", ""),
        (Kind::WeatherApi, "q=54.62696,39.70415", "test"),
        (Kind::OpenWeather, "lat=54.62696&lon=39.70415", "test"),
    ] {
        let mut profile = Config {
            kind,
            api_key: key.into(),
            ..Default::default()
        };
        assert!(profile.valid());
        assert!(profile.named_for(city).unwrap().contains(needle));
        assert!(profile.named_for(other).unwrap().contains("40.71"));
        assert!(profile.named_for(Selection::default()).is_none());
        profile.query = "10,20".into();
        assert!(profile
            .named_for(Selection::default())
            .unwrap()
            .contains("10"));
        assert!(profile.named_for(city).unwrap().contains(needle));
    }
    let profile = Config {
        kind: Kind::OpenMeteo,
        url: "127.0.0.1:8080".into(),
        ..Default::default()
    };
    assert!(matches!(
        Endpoint::from_config(&profile, city),
        Some(Endpoint::Relay(_, None))
    ));
    assert!(
        matches!(Endpoint::from_config(&profile,other),Some(Endpoint::Relay(_,Some(point))) if point=="America/New_York,40.71,-74.01")
    );
}

#[test]
fn custom_coordinates_are_optional_and_cannot_change_the_host() {
    use crate::location::Selection;
    let city = Selection::from_key("America/New_York");
    for kind in [Kind::Local, Kind::Json] {
        let mut profile = Config {
            kind,
            url: "https://example.org/{lat}?lon={lon}".into(),
            ..Default::default()
        };
        assert!(profile.valid());
        assert_eq!(
            profile.url_for(city).as_deref(),
            Some("https://example.org/40.71?lon=-74.01")
        );
        assert!(profile.url_for(Selection::default()).is_none());
        for bad in [
            "https://{lat}.org/{lon}",
            "https://example.org/{lon}",
            "https://example.org/{token}",
        ] {
            profile.url = bad.into();
            assert!(!profile.valid() && profile.url_for(city).is_none());
        }
        profile.url = "https://example.org/fixed".into();
        assert_eq!(
            profile.url_for(Selection::default()).as_ref(),
            Some(&profile.url)
        );
    }
}

#[test]
fn direct_forecast_survives_the_hour_boundary_and_a_timeout_while_retrying() {
    let (mut nav, mut panel) = station();
    nav.editors.weather.load(Config {
        kind: Kind::OpenMeteoDirect,
        ..Config::default()
    });
    nav.navigation.page = Page::Summary;
    let mut now = Instant::now();
    assert!(deliver(&mut panel, &mut nav, now, Ok(report())));
    nav.sync_display_time(Some(NOON + 3600));
    // Hold the new request in flight without contacting a provider.
    let (tx, rx) = std::sync::mpsc::channel();
    panel.feed.request = Some(Request {
        worker: thread::spawn(move || rx.recv().unwrap()),
        obsolete: false,
    });
    now += REFRESH;
    assert!(panel.update(&mut nav, now));
    assert!(nav.outdoor_ready(), "blank summary on the hour");
    tx.send(Err(())).unwrap();
    finish(&panel.feed);
    assert!(panel.feed.request.take().unwrap().obsolete);
    now += Duration::from_secs(2);
    deliver(&mut panel, &mut nav, now, Err(()));
    assert!(nav.outdoor_ready());
    assert_eq!(panel.feed.next, Some(now + RETRY_MIN));
    let mut fresh = report();
    fresh["issued_s"] = json!(NOON + 3600);
    for hour in fresh["hourly"].as_array_mut().unwrap() {
        hour["at_s"] = json!(hour["at_s"].as_i64().unwrap() + 3600);
    }
    now += RETRY_MIN;
    assert!(deliver(&mut panel, &mut nav, now, Ok(fresh)));
    assert!(nav.outdoor_ready());
    assert_eq!(panel.feed.next, Some(now + REFRESH));
}

#[test]
fn a_full_forecast_keeps_its_half_hour_deadline_across_the_hour() {
    let (mut nav, mut panel) = station();
    nav.editors.weather.load(Config {
        kind: Kind::OpenMeteoDirect,
        ..Config::default()
    });
    nav.navigation.page = Page::Summary;
    nav.sync_display_time(Some(NOON + 3599));
    let now = Instant::now();
    deliver(&mut panel, &mut nav, now, Ok(report()));
    let due = now + Duration::from_secs(1800);
    assert_eq!(panel.feed.next, Some(due));
    for seconds in [1, 900, 1799] {
        nav.sync_display_time(Some(NOON + 3599 + seconds));
        panel.update(&mut nav, now + Duration::from_secs(seconds as u64));
        assert!(nav.outdoor_ready());
        assert!(panel.feed.request.is_none());
        assert_eq!(panel.feed.next, Some(due));
    }
    panel.update(&mut nav, due);
    finish(&panel.feed);
    assert!(panel
        .feed
        .request
        .take()
        .unwrap()
        .worker
        .join()
        .unwrap()
        .is_err());
}

#[test]
fn opening_direct_details_reuses_a_recent_reply_and_refreshes_only_on_entry() {
    let (mut nav, mut panel) = station();
    panel.feed.endpoint = Endpoint::OpenMeteo(Box::new(nav.screen.prefs.location));
    let now = Instant::now();
    deliver(&mut panel, &mut nav, now, Ok(report()));
    let due = Some(now + REFRESH);
    nav.navigation.page = Page::Forecast;
    panel.update(&mut nav, now + Duration::from_secs(10));
    panel.update(&mut nav, now + Duration::from_secs(70));
    assert_eq!(panel.feed.next, due);
    assert!(panel.feed.request.is_none());
    nav.navigation.page = Page::Summary;
    panel.update(&mut nav, now + Duration::from_secs(71));
    // Observe the requested deadline without issuing a real HTTPS request.
    let (tx, rx) = std::sync::mpsc::channel();
    panel.feed.request = Some(Request {
        worker: thread::spawn(move || rx.recv().unwrap()),
        obsolete: false,
    });
    nav.navigation.page = Page::Forecast;
    panel.update(&mut nav, now + Duration::from_secs(72));
    assert_eq!(panel.feed.next, None);
    tx.send(Ok(report())).unwrap();
    finish(&panel.feed);
    panel.update(&mut nav, now + Duration::from_secs(74));
    assert_eq!(
        panel.feed.next,
        Some(now + Duration::from_secs(74) + REFRESH)
    );
}
