use super::*;
use crate::{nav::Page, settings, touch::Pointer};
use std::time::Duration;

fn choose(nav: &mut App, index: usize) {
    let p = settings::row(index).center();
    nav.input(Pointer::Down(p.into()));
    assert!(nav.input(Pointer::Up(p.into())));
    assert_eq!(
        nav.navigation.page,
        Page::Weather(settings::weather::View::Kind)
    );
}

#[test]
fn reconnect_queues_one_refresh_in_the_background() {
    use super::super::tests::station;
    let (mut nav, mut panel) = station();
    let now = Instant::now();
    panel.feed.next = Some(now + super::super::REFRESH);
    let mut service = Service {
        active: nav.editors.weather.current().clone(),
        city: nav.screen.prefs.location,
        outdoor: Some(panel),
        ..Service::default()
    };
    nav.begin_guide();
    service.network_restored();
    service.update(&mut nav, now);
    assert!(service.outdoor.as_ref().unwrap().feed.request.is_none());
    nav.finish_guide();
    // The home page shows no weather, but the report is refreshed anyway.
    service.update(&mut nav, now);
    assert!(service.outdoor.as_ref().unwrap().feed.request.is_some());
}

#[test]
fn successful_selection_reuses_the_checked_forecast_until_refresh() {
    let (mut nav, _) = super::super::tests::station();
    let mut service = Service::default();
    service.apply(&mut nav);
    nav.open_weather();
    choose(&mut nav, 1);
    let (ticket, config) = nav.editors.weather.take_check().unwrap();
    let worker = thread::spawn(|| Ok(super::super::tests::report()));
    while !worker.is_finished() {
        thread::yield_now();
    }
    service.check = Some(Check {
        ticket,
        config,
        city: nav.screen.prefs.location,
        worker,
    });
    let now = Instant::now();
    assert!(service.update(&mut nav, now));
    assert_eq!(nav.editors.weather.current().kind, Kind::OpenMeteoDirect);
    assert!(nav.outdoor_ready());
    nav.navigation.page = Page::Summary;
    service.update(&mut nav, now + Duration::from_secs(1));
    let feed = &service.outdoor.as_ref().unwrap().feed;
    assert!(feed.request.is_none());
    assert_eq!(feed.next, Some(now + super::super::REFRESH));
}

#[test]
fn profile_change_waits_for_the_previous_request() {
    let (mut nav, _) = super::super::tests::station();
    // The relay refuses connections, so the fresh request never leaves the host.
    let relay = Config {
        kind: Kind::OpenMeteo,
        url: "127.0.0.1:1".into(),
        ..Config::default()
    };
    nav.editors.weather.load(relay.clone());
    let mut service = Service::default();
    service.apply(&mut nav);
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let worker = thread::spawn(move || {
        let _ = wait.recv();
        Ok(super::super::tests::report())
    });
    service.outdoor.as_mut().unwrap().feed.request = Some(Request {
        worker,
        obsolete: false,
    });
    // A provider change with the same city and hour must still retire
    // the in-flight response before another feed can use it.
    nav.editors.weather.load(Config {
        kind: Kind::Local,
        url: "http://127.0.0.1:1/weather".into(),
        ..Config::default()
    });
    nav.navigation.page = Page::Summary;
    let now = Instant::now();
    service.update(&mut nav, now);
    assert_eq!(service.active.kind, Kind::Local);
    let feed = &service.outdoor.as_ref().unwrap().feed;
    assert!(feed.request.as_ref().is_some_and(|r| r.obsolete));
    assert!(!nav.outdoor_ready());

    // Switch to a provider without a feed, then back.
    nav.editors.weather.load(Config::default());
    service.apply(&mut nav);
    assert!(service.outdoor.is_none());
    assert!(service.orphan.is_some());
    nav.editors.weather.load(relay);
    service.apply(&mut nav);
    assert!(service.orphan.is_none());
    let request = service.outdoor.as_ref().unwrap().feed.request.as_ref();
    assert!(request.is_some_and(|r| r.obsolete));
    service.update(&mut nav, now);
    let feed = &service.outdoor.as_ref().unwrap().feed;
    assert!(feed.request.as_ref().is_some_and(|r| r.obsolete));
    release.send(()).unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while !feed_idle(&service) {
        assert!(Instant::now() < until);
        thread::yield_now();
    }
    // The obsolete report is discarded and a fresh request starts.
    service.outdoor.as_mut().unwrap().next_poll = None;
    service.update(&mut nav, now + Duration::from_secs(2));
    let feed = &service.outdoor.as_ref().unwrap().feed;
    assert!(feed.request.as_ref().is_some_and(|r| !r.obsolete));
    assert!(!nav.outdoor_ready());
}

fn feed_idle(service: &Service) -> bool {
    let feed = &service.outdoor.as_ref().unwrap().feed;
    feed.request
        .as_ref()
        .is_some_and(|r| r.worker.is_finished())
}

#[test]
fn first_launch_waits_for_city_and_respects_saved_off() {
    let dir = std::env::temp_dir().join(format!("weather-initial-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut nav = App::co2();
    let mut service = Service::load(&dir, &mut nav);
    assert_eq!(nav.editors.weather.current().kind, Kind::OpenMeteoDirect);
    service.update(&mut nav, Instant::now());
    assert!(service.outdoor.is_none());
    assert!(!dir.join("weather.json").exists());
    nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
    service.apply(&mut nav);
    assert!(service.outdoor.is_some());
    Config::default().save(&dir, None).unwrap();
    assert!(Service::load(&dir, &mut nav).outdoor.is_none());
    assert_eq!(nav.editors.weather.current().kind, Kind::Off);
    fs::write(dir.join("weather.json"), "corrupt").unwrap();
    assert!(Service::load(&dir, &mut nav).outdoor.is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires public HTTPS access to Open-Meteo"]
fn direct_forecast_after_one_tap_and_restart() {
    use crate::{locale::Locale, screen::Preferences};
    use std::time::{SystemTime, UNIX_EPOCH};
    let start = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let dir = std::env::temp_dir().join(format!(
        "weather-direct-{}-{}",
        std::process::id(),
        start.as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    // An untouched legacy address must not receive either searches or forecasts
    // once the user has selected the direct provider.
    let relay = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    relay.set_nonblocking(true).unwrap();
    fs::write(
        dir.join("forecast.addr"),
        relay.local_addr().unwrap().to_string(),
    )
    .unwrap();
    let mut prefs = Preferences::default();
    prefs.locale = Locale::En;
    prefs.location = Selection::named("Europe/Moscow", 500096, "Рязань").unwrap();
    prefs.save(&dir).unwrap();
    for first in [true, false] {
        let mut nav = App::co2();
        nav.screen.prefs = Preferences::load_station(&dir, "").unwrap();
        assert_eq!(nav.screen.prefs.location, prefs.location);
        assert_eq!(nav.screen.prefs.clock, prefs.clock);
        nav.sync_display_time(Some(start.as_secs() as i64));
        let mut service = Service::load(&dir, &mut nav);
        if first {
            assert_eq!(nav.editors.weather.current().kind, Kind::OpenMeteo);
            nav.open_weather();
            choose(&mut nav, 1);
        } else {
            assert_eq!(nav.editors.weather.current().kind, Kind::OpenMeteoDirect);
            nav.navigation.page = Page::Summary;
        }
        let deadline = Instant::now() + Duration::from_secs(24);
        while !nav.outdoor_ready() {
            assert!(Instant::now() < deadline, "first={first}");
            let utc = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            nav.sync_display_time(Some(utc.as_secs() as i64));
            service.update(&mut nav, Instant::now());
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(nav.editors.weather.current().kind, Kind::OpenMeteoDirect);
        assert!(service
            .outdoor
            .as_ref()
            .unwrap()
            .feed
            .endpoint
            .relay()
            .is_none());
        if first {
            super::super::tests::choose_paris(&mut nav, &mut service);
            prefs = nav.screen.prefs;
            assert_eq!(prefs.location.key(), Some("Europe/Paris"));
            assert!(prefs.location.coordinates().is_some());
            prefs.save(&dir).unwrap();
        }
        assert_eq!(relay.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    fs::remove_dir_all(dir).unwrap();
}
