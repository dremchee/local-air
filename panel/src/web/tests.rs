use super::settings::Request;
use super::*;
use mqtt_profile::Profile;
use serde_json::json;
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("web-test-{}", hex(&random::<10>().unwrap())));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn check(
    a: &mut auth::Auth,
    peer: &str,
    login: &str,
    password: &str,
) -> std::result::Result<(), u16> {
    let now = Instant::now();
    let record = a.admit(peer, now)?;
    let ok = auth::Auth::verify(&record, login, password);
    a.settle(peer, &record, ok, now)
}

#[test]
fn password_is_private_and_revokes_sessions() {
    let tmp = Temp::new();
    let mut a = auth::Auth::load(&tmp.0).unwrap();
    assert!(a.initial());
    check(&mut a, "10.0.0.2", "root", "root").unwrap();
    let old = a.issue().unwrap();
    let session = a.session(&old).unwrap();
    let permit = a.permit(session);
    assert!(permit.valid(Instant::now()));
    let record = a.admit("10.0.0.2", Instant::now()).unwrap();
    let staged = auth::Auth::stage(&tmp.0, "test-only-secret").unwrap();
    a.settle("10.0.0.2", &record, true, Instant::now()).unwrap();
    a.commit(&tmp.0, &record, staged).unwrap();
    assert!(!permit.valid(Instant::now()));
    assert!(a.session(&old).is_none());
    // A verification that started before the change is stale.
    let stale = auth::Auth::stage(&tmp.0, "another-secret").unwrap();
    assert_eq!(a.commit(&tmp.0, &record, stale), Err(409));
    let names = fs::read_dir(&tmp.0).unwrap().count();
    assert_eq!(names, 1, "staged files are removed");
    let mut a = auth::Auth::load(&tmp.0).unwrap();
    assert!(!a.initial());
    assert_eq!(check(&mut a, "10.0.0.2", "root", "root"), Err(401));
    check(&mut a, "10.0.0.2", "root", "test-only-secret").unwrap();
    for _ in 0..4 {
        assert_eq!(check(&mut a, "10.0.0.9", "other", "bad"), Err(401));
    }
    assert_eq!(check(&mut a, "10.0.0.9", "other", "bad"), Err(429));
    assert_eq!(
        check(&mut a, "10.0.0.9", "root", "test-only-secret"),
        Err(429)
    );
    // Another host on the LAN can't lock the owner out.
    check(&mut a, "10.0.0.2", "root", "test-only-secret").unwrap();
    fs::write(tmp.0.join("web-login.v1"), "broken").unwrap();
    assert!(auth::Auth::load(&tmp.0).is_err());
}

#[test]
fn login_throttle_is_per_client_with_backoff_and_a_global_ceiling() {
    let tmp = Temp::new();
    let mut a = auth::Auth::load(&tmp.0).unwrap();
    let t = Instant::now();
    let fail = |a: &mut auth::Auth, peer: &str, at: Instant| {
        let record = a.admit(peer, at)?;
        a.settle(peer, &record, false, at)
    };
    // Parallel guesses from one client are not allowed.
    let record = a.admit("10.0.0.5", t).unwrap();
    assert_eq!(a.admit("10.0.0.5", t), Err(429));
    a.settle("10.0.0.5", &record, true, t).unwrap();
    for _ in 0..4 {
        assert_eq!(fail(&mut a, "10.0.0.5", t), Err(401));
    }
    assert_eq!(fail(&mut a, "10.0.0.5", t), Err(429));
    assert_eq!(a.admit("10.0.0.5", t + Duration::from_secs(59)), Err(429));
    let later = t + Duration::from_secs(61);
    for _ in 0..4 {
        assert_eq!(fail(&mut a, "10.0.0.5", later), Err(401));
    }
    assert_eq!(fail(&mut a, "10.0.0.5", later), Err(429));
    // The second pause is twice as long.
    assert_eq!(
        a.admit("10.0.0.5", later + Duration::from_secs(119)),
        Err(429)
    );
    let record = a
        .admit("10.0.0.5", later + Duration::from_secs(121))
        .unwrap();
    a.settle("10.0.0.5", &record, true, later + Duration::from_secs(121))
        .unwrap();
    // Rotating addresses hits the global ceiling.
    let mut blocked = false;
    for i in 0..80 {
        let peer = format!("10.0.1.{}", i % 40);
        if fail(&mut a, &peer, later) == Err(429) && a.admit("10.0.0.2", later) == Err(429) {
            blocked = true;
            break;
        }
    }
    assert!(blocked);
    let record = a
        .admit("10.0.0.2", later + Duration::from_secs(61))
        .unwrap();
    a.settle("10.0.0.2", &record, true, later + Duration::from_secs(61))
        .unwrap();
}

#[test]
fn a_refused_address_waits_before_it_asks_the_operator_again() {
    let tmp = Temp::new();
    let mut a = auth::Auth::load(&tmp.0).unwrap();
    let t = Instant::now();
    let ask = |a: &mut auth::Auth, peer: &str, at: Instant| {
        let record = a.admit(peer, at)?;
        a.settle(peer, &record, true, at)
    };
    // One tap on "Deny" may be a mistake.
    ask(&mut a, "10.0.0.9", t).unwrap();
    a.refuse("10.0.0.9", t);
    ask(&mut a, "10.0.0.9", t).unwrap();
    a.refuse("10.0.0.9", t);
    assert_eq!(ask(&mut a, "10.0.0.9", t), Err(429));
    ask(&mut a, "10.0.0.2", t).unwrap();
    let later = t + Duration::from_secs(61);
    ask(&mut a, "10.0.0.9", later).unwrap();
    a.refuse("10.0.0.9", later);
    assert_eq!(
        ask(&mut a, "10.0.0.9", later + Duration::from_secs(119)),
        Err(429)
    );
    // A sign-in forgets the refusals.
    let end = later + Duration::from_secs(121);
    ask(&mut a, "10.0.0.9", end).unwrap();
    a.approve("10.0.0.9");
    ask(&mut a, "10.0.0.9", end).unwrap();
    a.refuse("10.0.0.9", end);
    ask(&mut a, "10.0.0.9", end).unwrap();
}

#[test]
fn guesses_from_many_addresses_slow_down_and_spare_a_known_one() {
    let tmp = Temp::new();
    let mut a = auth::Auth::load(&tmp.0).unwrap();
    let record = a.admit("10.0.0.2", Instant::now()).unwrap();
    let staged = auth::Auth::stage(&tmp.0, "test-only-secret").unwrap();
    a.settle("10.0.0.2", &record, true, Instant::now()).unwrap();
    a.commit(&tmp.0, &record, staged).unwrap();
    let start = Instant::now();
    let mut now = start;
    let settle = |a: &mut auth::Auth, peer: &str, ok: bool, at: Instant| {
        let record = a.admit(peer, at)?;
        a.settle(peer, &record, ok, at)
    };
    settle(&mut a, "10.0.0.2", true, now).unwrap();
    let mut peers = 0;
    let mut flood = |a: &mut auth::Auth, now: Instant| {
        for _ in 0..64 {
            peers += 1;
            let peer = format!("10.1.{}.{}", peers / 250, peers % 250);
            assert_eq!(settle(a, &peer, false, now), Err(401));
        }
    };
    for minutes in [1, 2, 4, 8, 15, 15] {
        flood(&mut a, now);
        let pause = Duration::from_secs(minutes * 60);
        let early = now + pause - Duration::from_secs(1);
        assert_eq!(a.admit("10.0.0.3", early), Err(429), "{minutes}");
        // The owner's computer still signs in.
        settle(&mut a, "10.0.0.2", true, now).unwrap();
        now += pause;
    }
    // A quiet quarter of an hour starts over.
    now += Duration::from_secs(15 * 60);
    flood(&mut a, now);
    now += Duration::from_secs(60);
    settle(&mut a, "10.0.0.3", true, now).unwrap();
}

#[test]
fn sessions_expire_when_idle_and_after_a_week() {
    let tmp = Temp::new();
    let mut a = auth::Auth::load(&tmp.0).unwrap();
    let t = Instant::now();
    let hour = Duration::from_secs(3600);
    let idle = a.issue_at(t).unwrap();
    let busy = a.issue_at(t).unwrap();
    let permit = a.permit(0);
    assert!(!permit.valid(t + auth::IDLE));
    for h in 1..=24 * 7 - 1 {
        assert!(a.session_at(&busy, t + hour * h).is_some(), "{h}");
        if h == 11 {
            assert!(a.session_at(&idle, t + hour * h).is_some());
        }
    }
    assert!(a.session_at(&idle, t + hour * 24).is_none());
    let permit = a.permit(0);
    assert!(permit.valid(t + auth::LIFETIME - Duration::from_secs(1)));
    assert!(!permit.valid(t + auth::LIFETIME));
    assert!(a.session_at(&busy, t + auth::LIFETIME).is_none());
}

fn apply(nav: &mut App, dir: &Path, path: &str, data: Value) -> settings::Reply {
    let mut auth = auth::Auth::load(dir).unwrap();
    auth.issue().unwrap();
    let (reply, rx) = mpsc::channel();
    Request {
        permit: auth.permit(0),
        route: path.into(),
        body: data.to_string().into_bytes(),
        deadline: Instant::now() + Duration::from_secs(2),
        reply,
    }
    .apply(nav, dir, &mut |n| n.screen.prefs.save(dir).is_ok());
    rx.recv().unwrap()
}

#[test]
fn logout_cancels_a_queued_change_even_if_the_session_slot_is_reused() {
    let tmp = Temp::new();
    let mut nav = App::co2();
    nav.screen.prefs.web_enabled = true;
    let mut auth = auth::Auth::load(&tmp.0).unwrap();
    let token = auth.issue().unwrap();
    let session = auth.session(&token).unwrap();
    let (reply, result) = mpsc::channel();
    let request = Request {
        permit: auth.permit(session),
        route: "/api/stop".into(),
        body: json!({"confirm":true}).to_string().into_bytes(),
        deadline: Instant::now() + Duration::from_secs(3),
        reply,
    };
    auth.logout(session);
    let replacement = auth.issue().unwrap();
    assert_eq!(auth.session(&replacement), Some(session));
    assert!(!request.apply(&mut nav, &tmp.0, &mut |_| true));
    assert_eq!(result.recv().unwrap(), Err(401));
    assert!(nav.screen.prefs.web_enabled);
}

#[test]
fn web_mqtt_save_clears_the_old_report_and_retries_without_replacing_the_profile() {
    use crate::{locale::Key, mqtt_panel::Status, nav::Page};

    let tmp = Temp::new();
    let mut nav = App::co2();
    nav.navigation.page = Page::PrivateCloud;
    let old = Profile {
        enabled: true,
        revision: 4,
        ..Default::default()
    };
    old.save(&tmp.0).unwrap();
    nav.update_mqtt(&json!({"simulated":false,"mqtt_source":"profile",
        "mqtt_revision":4,"mqtt_profile_error":false,
        "mqtt":{"id":"local_air_cgs1","port":1883,"connected":true,
            "ha_discovery":false,"report_token":42}}));
    assert_eq!(nav.connectivity.mqtt.report.label(), Some(Key::MqttReport));
    let mut draft = json!({"revision":"4","enabled":true,"host":"127.0.0.1",
        "port":18787,"suffix":"cgs1","format":"local_air","discovery":false,
        "username":"","password":""});
    assert_eq!(
        apply(&mut nav, &tmp.0, "/api/mqtt", draft.clone()),
        Err(422)
    );
    assert!(Profile::load(&tmp.0).unwrap() == old);
    assert_eq!(nav.connectivity.mqtt.report.label(), Some(Key::MqttReport));

    draft["enabled"] = json!(false);
    let reply = apply(&mut nav, &tmp.0, "/api/mqtt", draft.clone()).unwrap();
    assert_eq!(reply["mqtt"]["revision"], "5");
    assert_eq!(reply["synced"], true);
    assert_eq!(nav.connectivity.mqtt.pending_revision, Some(5));
    assert_eq!(nav.connectivity.mqtt.status, Status::Unknown);
    assert!(nav.connectivity.mqtt.refresh);
    assert!(nav.connectivity.mqtt.report.label().is_none());
    let (saved, file) = Profile::load_watched(&tmp.0).unwrap();
    assert!(!saved.enabled && saved.port == 18787);

    // Repeating the now-current draft confirms a pending directory flush
    // without replacing the publisher's file or advancing its revision.
    nav.connectivity.mqtt.unsynced_revision = Some(5);
    nav.connectivity.mqtt.refresh = false;
    draft["revision"] = json!("5");
    let reply = apply(&mut nav, &tmp.0, "/api/mqtt", draft).unwrap();
    assert_eq!(reply["mqtt"]["revision"], "5");
    assert_eq!(reply["synced"], true);
    assert!(file.unwrap().current());
    assert_eq!(nav.connectivity.mqtt.unsynced_revision, None);
    assert!(!nav.connectivity.mqtt.refresh);
}

#[test]
fn never_leak_or_redirect_mqtt_credentials_or_overwrite_a_newer_edit() {
    let tmp = Temp::new();
    let mut nav = App::co2();
    let p = Profile {
        username: "test".into(),
        password: "private-test-value".into(),
        ..Default::default()
    };
    p.save(&tmp.0).unwrap();
    let data = apply(&mut nav, &tmp.0, "/api/settings", json!(null)).unwrap();
    assert!(!data.to_string().contains(&p.password));
    let mut b = data["mqtt"].clone();
    assert_eq!(
        b.as_object_mut().unwrap().remove("has_password"),
        Some(json!(true))
    );
    b["password"] = Value::Null;
    b["host"] = json!("192.168.10.3");
    assert_eq!(apply(&mut nav, &tmp.0, "/api/mqtt", b.clone()), Err(422));
    b["host"] = json!(p.host);
    b["format"] = json!("qingping");
    let r = apply(&mut nav, &tmp.0, "/api/mqtt", b.clone()).unwrap();
    assert_eq!(r["mqtt"]["revision"], "1");
    assert_eq!(Profile::load(&tmp.0).unwrap().password, p.password);
    assert_eq!(apply(&mut nav, &tmp.0, "/api/mqtt", b), Err(409));
    let mut screen = json!({"before":data["display"],"after":data["display"]});
    screen["after"]["manual"] = json!(1);
    assert_eq!(
        apply(&mut nav, &tmp.0, "/api/display", screen.clone()),
        Err(422)
    );
    screen["after"]["manual"] = json!(475);
    apply(&mut nav, &tmp.0, "/api/display", screen.clone()).unwrap();
    assert_eq!(nav.screen.prefs.manual, 475);
    assert_eq!(apply(&mut nav, &tmp.0, "/api/display", screen), Err(409));
}

#[test]
fn silent_connections_do_not_delay_a_request() {
    let dir = Temp::new();
    let mut nav = App::co2();
    let bind = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
    let _server = Server::start(&mut nav, bind, &dir.0, || Value::Null).unwrap();
    let host = nav.connectivity.web.address.replace("http://", "");
    let _silent: Vec<_> = (0..12)
        .map(|i| {
            let mut s = TcpStream::connect(&host).unwrap();
            if i % 2 == 0 {
                s.write_all(b"GET /api/session HTTP/1.1\r\n").unwrap();
            }
            s
        })
        .collect();
    let start = Instant::now();
    let mut s = TcpStream::connect(&host).unwrap();
    write!(s, "GET /api/session HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn http_requires_origin_login_and_panel_approval() {
    let dir = Temp::new();
    #[cfg(feature = "reset-sim")]
    let _archive = air_service::archive::Archive::open(&dir.0.join("history.sqlite3")).unwrap();
    let mut nav = App::co2();
    nav.editors.cjk = true;
    nav.screen.prefs.web_enabled = true;
    nav.screen.prefs.locale = crate::locale::Locale::De;
    let server = Server::start(
        &mut nav,
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
        &dir.0,
        || Value::Null,
    )
    .unwrap();
    let host = nav
        .connectivity
        .web
        .address
        .trim_start_matches("http://")
        .to_owned();
    let tester = thread::spawn(move || {
        let connect = |req: String| {
            let socket = TcpStream::connect(&host).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(7)))
                .unwrap();
            let mut s = socket;
            s.write_all(req.as_bytes()).unwrap();
            s
        };
        let request = |req: String| {
            let mut s = connect(req);
            let mut out = String::new();
            if let Err(e) = s.read_to_string(&mut out) {
                assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
            }
            out
        };
        let get = |cookie: &str| {
            request(format!(
                "GET /api/settings HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\n\r\n"
            ))
        };
        let public = |route: &str| request(format!("GET {route} HTTP/1.1\r\nHost: {host}\r\n\r\n"));
        let page = public("/");
        assert!(page.contains("Content-Type: text/html; charset=utf-8"));
        assert!(!page.contains(r#"id="translations""#));
        assert!(!page.contains(r#""weatherProviders""#));
        let initial = public("/api/locale");
        assert!(initial.starts_with("HTTP/1.1 200"));
        assert!(initial.contains("Content-Type: application/json; charset=utf-8"));
        assert!(initial.contains(r#""locale":"de""#));
        assert!(page.contains(r#"src="/app.js""#));
        assert!(page.contains(r#"href="/style.css""#));
        assert!(public("/app.js").contains("Content-Type: text/javascript; charset=utf-8"));
        assert!(public("/style.css").contains("Content-Type: text/css; charset=utf-8"));
        for route in [
            "/overview",
            "/history",
            "/screen",
            "/settings",
            "/display",
            "/sensors",
            "/location",
            "/regional",
            "/mqtt",
            "/system",
            "/account",
            "/wifi",
            "/wifi/?page=1",
            "/sensors/home",
            "/sensors/pm25",
            "/sensors/offsets",
            "/sensors/calibration",
            "/display/sleep",
            "/display/navigation",
            "/display/units",
            "/system/update",
            "/system/about",
            "/system/diagnostics",
            "/system/diagnostics/processes",
        ] {
            assert_eq!(public(route), page, "{route}");
        }
        for route in [
            "/api/unknown",
            "/app.js.map",
            "/src/main.ts",
            "/alpine.js",
            "/sensors/more",
        ] {
            assert!(
                !public(route).contains("Content-Type: text/html"),
                "{route}"
            );
        }
        assert!(public("/api/session").contains(r#""locale":"de""#));
        assert!(get("").starts_with("HTTP/1.1 401"));
        for route in [
            "/api/info",
            "/api/samples",
            "/api/forecast",
            "/api/resources",
            "/api/resources/processes",
            "/api/events/status",
            "/api/events/samples",
            "/api/maintenance",
            "/api/backup",
            "/api/history/24h/all",
            "/api/history/30d/all",
            "/api/history/24h/co2",
            "/api/history/30d/temperature",
        ] {
            assert!(public(route).starts_with("HTTP/1.1 401"), "{route}");
        }
        let body = r#"{"username":"root","password":"root"}"#;
        let login = |origin: &str| {
            request(format!("POST /api/login HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()))
        };
        assert!(login("https://other.invalid").starts_with("HTTP/1.1 400"));
        assert!(login(&format!("https://{host}")).starts_with("HTTP/1.1 400"));
        let local = format!("http://{host}");
        assert!(login(&local).starts_with("HTTP/1.1 403"));
        assert_eq!(
            public("/"),
            page,
            "the HTML must be independent of the LCD language"
        );
        let language = public("/api/locale");
        assert!(language.contains(r#""locale":"zh-Hant""#));
        assert!(
            language.contains(crate::locale::Locale::ZhHant.text(crate::locale::Key::WebSignIn))
        );
        assert!(get("").starts_with("HTTP/1.1 401"));
        let ok = login(&local);
        assert!(ok.starts_with("HTTP/1.1 200"));
        // Over plain HTTP a Secure cookie would never come back.
        assert!(!ok.contains("Secure") && ok.contains("Set-Cookie: cgs1="));
        let token = ok
            .split_once("Set-Cookie: ")
            .unwrap()
            .1
            .split(';')
            .next()
            .unwrap();
        assert!(get(token).contains("\"has_password\":false"));
        let download = |route: &str| {
            request(format!(
                "GET /api/{route} HTTP/1.1\r\nHost: {host}\r\nCookie: {token}\r\n\r\n"
            ))
        };
        let info = download("maintenance");
        assert!(info.contains("\"enabled\":false") && info.contains("\"backup\":true"));
        let backup = download("backup");
        assert!(backup.starts_with("HTTP/1.1 200"), "{backup}");
        let data = backup.split_once("\r\n\r\n").unwrap().1;
        assert!(!data.contains("password") && data.contains("quarters"));
        let upload = |route: &str, cookie: &str, data: &str| {
            request(format!("POST /api/{route} HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\nOrigin: {local}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n{data}",data.len()))
        };
        assert!(upload("ota/upload", "", "bad").starts_with("HTTP/1.1 401"));
        assert!(upload("ota/upload", token, "bad").starts_with("HTTP/1.1 409"));
        assert!(upload("restore", token, "{}").starts_with("HTTP/1.1 422"));
        // A browser reads the reply only after it has sent the whole file.
        let large = "x".repeat(8 << 20);
        assert!(upload("ota/upload", "", &large).starts_with("HTTP/1.1 401"));
        assert!(upload("ota/upload", token, &large).starts_with("HTTP/1.1 409"));
        let mut file: Value = serde_json::from_str(data).unwrap();
        if cfg!(feature = "reset-sim") {
            // Exercise the HTTP worker and LCD queue against a real station schema.
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs();
            let slot = (now / 900 - 1) * 900_000;
            file["quarters"] = json!([[slot, slot, [790, 21, 40, 120, 7], null]]);
        }
        // A pause longer than the socket timeout is no conflict.
        let restored = {
            let file = file.to_string();
            let (head, tail) = file.split_at(file.len() / 2);
            let mut s = connect(format!("POST /api/restore HTTP/1.1\r\nHost: {host}\r\nCookie: {token}\r\nOrigin: {local}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n{head}", file.len()));
            thread::sleep(Duration::from_millis(3300));
            s.write_all(tail.as_bytes()).unwrap();
            let mut out = String::new();
            if let Err(e) = s.read_to_string(&mut out) {
                assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
            }
            out
        };
        assert!(restored.starts_with("HTTP/1.1 200"), "{restored}");
        let result: Value =
            serde_json::from_str(restored.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(result["inserted"], usize::from(cfg!(feature = "reset-sim")));
        // Two live views must leave capacity for a settings read and reject
        // another stream without emitting credentials or the list of networks.
        let events = |topic: &str| {
            format!("GET /api/events/{topic} HTTP/1.1\r\nHost: {host}\r\nCookie: {token}\r\n\r\n")
        };
        let subscribe = |topic: &str| {
            use std::io::{BufRead, BufReader};
            let mut reader = BufReader::new(connect(events(topic)));
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            assert!(headers.contains("Content-Type: text/event-stream"));
            let mut event = String::new();
            reader.read_line(&mut event).unwrap();
            let data: Value = serde_json::from_str(event.strip_prefix("data: ").unwrap()).unwrap();
            assert_eq!(data["locale"], "zh-Hant");
            assert!(data.get("networks").is_none());
            assert!(data.get("password").is_none());
            (reader, data)
        };
        let (_status, status) = subscribe("status");
        assert!(status.get("connected").is_some());
        let (_samples, samples) = subscribe("samples");
        assert!(samples["samples"].is_array());
        assert_eq!(
            samples["readings"].as_array().unwrap().len(),
            crate::KEYS.len()
        );
        assert!(request(events("status")).starts_with("HTTP/1.1 503"));
        assert!(get(token).starts_with("HTTP/1.1 200"));
        let stop = |token: &str, form: &str| {
            request(format!("POST /api/stop HTTP/1.1\r\nHost: {host}\r\nCookie: {token}\r\nOrigin: {local}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{form}",form.len()))
        };
        let confirm = r#"{"confirm":true}"#;
        assert!(stop("", confirm).starts_with("HTTP/1.1 401"));
        assert!(stop(token, "{}").starts_with("HTTP/1.1 422"));
        assert!(stop(token, confirm).starts_with("HTTP/1.1 200"));
    });
    let mut approvals = 0;
    nav.screen.mode = crate::screen::Mode::Off;
    let end = Instant::now() + Duration::from_secs(20);
    while !tester.is_finished() {
        assert!(Instant::now() < end);
        server.poll(&mut nav, &dir.0, |n| n.screen.prefs.save(&dir.0).is_ok());
        if nav.connectivity.web.pending.is_some() {
            approvals += 1;
            if approvals == 3 {
                assert!(matches!(
                    nav.connectivity.web.pending.as_ref().unwrap().purpose,
                    Purpose::Restore
                ));
            }
            nav.screen.prefs.locale = crate::locale::Locale::ZhHant;
            server.poll(&mut nav, &dir.0, |n| n.screen.prefs.save(&dir.0).is_ok());
            assert_eq!(nav.navigation.page, crate::nav::Page::Web);
            assert_eq!(nav.screen.mode, crate::screen::Mode::Active);
            let x = if approvals == 1 { 195. } else { 525. };
            nav.input(crate::touch::Pointer::button(x, 660., true));
            nav.input(crate::touch::Pointer::button(x, 660., false));
            assert!(nav.connectivity.web.pending.is_none());
        }
        thread::sleep(Duration::from_millis(10));
    }
    tester.join().unwrap();
    assert_eq!(approvals, 3);
    assert!(!dir.0.join(device_paths::RESTORE_MARKER).exists());
    assert!(server.finished());
    assert!(
        !crate::app::preferences::Preferences::load(&dir.0, "")
            .unwrap()
            .web_enabled
    );
}

#[cfg(feature = "web-gzip")]
#[test]
fn web_assets_negotiate_gzip_and_match_the_build() {
    let dir = Temp::new();
    let mut nav = App::co2();
    let bind = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
    let _server = Server::start(&mut nav, bind, &dir.0, || Value::Null).unwrap();
    let host = nav.connectivity.web.address.trim_start_matches("http://");
    let get = |route: &str, accept: &str| {
        let mut socket = TcpStream::connect(host).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            socket,
            "GET {route} HTTP/1.1\r\nHost: {host}\r\nAccept-Encoding: {accept}\r\n\r\n"
        )
        .unwrap();
        let mut data = Vec::new();
        socket.read_to_end(&mut data).unwrap();
        let split = data.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let body = data.split_off(split + 4);
        let headers = String::from_utf8(data).unwrap();
        assert!(headers.contains(&format!("Content-Length: {}\r\n", body.len())));
        (headers, body)
    };
    for (route, file) in [
        ("/wifi/?v=1", "index.html"),
        ("/app.js?v=1", "app.js"),
        ("/style.css", "style.css"),
    ] {
        let source = fs::read(PathBuf::from(env!("OUT_DIR")).join("dist").join(file)).unwrap();
        let (headers, body) = get(route, "br, GZip, deflate");
        assert!(headers.starts_with("HTTP/1.1 200"));
        assert!(headers.contains("Vary: Accept-Encoding\r\n"));
        assert!(headers.contains("Content-Encoding: gzip\r\n"));
        assert!(body.len() < source.len());
        let mut decoded = Vec::new();
        flate2::bufread::GzDecoder::new(body.as_slice())
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, source);
        let (headers, plain) = get(route, "gzip;q=0, *");
        assert!(headers.contains("Vary: Accept-Encoding\r\n"));
        assert!(!headers.contains("Content-Encoding:"));
        assert_eq!(plain, source);
    }
    let (headers, _) = get("/api/locale", "gzip");
    assert!(headers.starts_with("HTTP/1.1 200"));
    assert!(!headers.contains("Content-Encoding:"));
    assert!(get("/", "identity;q=0, gzip;q=0")
        .0
        .starts_with("HTTP/1.1 406"));
}

#[test]
fn web_dist_is_self_contained() {
    let html = include_str!(concat!(env!("OUT_DIR"), "/dist/index.html"));
    let js = include_str!(concat!(env!("OUT_DIR"), "/dist/app.js"));
    let css = include_str!(concat!(env!("OUT_DIR"), "/dist/style.css"));
    assert!(!html.contains("<style"));
    assert!(!html.contains("://"));
    assert!(html.contains(r#"id="app""#));
    assert!(!css.is_empty());
    assert!(!js.contains("sourceMappingURL"));
    assert!(!js.contains("root / root"));
    assert!(js.contains("Eduardo San Martin Morote"));
    assert!(js.contains("Yuxi (Evan) You"));
}

#[test]
fn web_copy_uses_the_panel_catalogue() {
    use crate::locale::Locale;
    // Inspect authored expressions before minification. Never link sources into the device.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
    let mut keys = std::collections::BTreeSet::new();
    for dir in [root.clone(), root.join("components")] {
        for file in fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            if path.ends_with("types.ts")
                || !matches!(
                    path.extension().and_then(|v| v.to_str()),
                    Some("vue" | "ts")
                )
            {
                continue;
            }
            let src = fs::read_to_string(path).unwrap();
            assert!(!src.contains("v-html="));
            assert!(!src.chars().any(|c| ('\u{0400}'..='\u{04ff}').contains(&c)));
            let src = src.replace("words.value.", "words.");
            for reference in src.split("words.").skip(1) {
                let key = reference
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .next()
                    .unwrap();
                if key.starts_with(char::is_uppercase) {
                    keys.insert(key.to_owned());
                }
            }
            for literal in src
                .lines()
                .filter(|line| !line.trim_start().starts_with("//"))
                .flat_map(|line| line.split('\'').skip(1).step_by(2))
            {
                if literal.starts_with(char::is_uppercase)
                    && literal
                        .chars()
                        .all(|c| c.is_alphabetic() || c.is_ascii_digit())
                    && !matches!(literal, "POST" | "Qingping" | "Open" | "MQTT" | "Wpa2")
                {
                    keys.insert(literal.to_owned());
                }
            }
        }
    }
    for locale in Locale::ALL {
        let data = i18n::dictionary(locale);
        assert_eq!(data["locale"], json!(locale));
        let choices = data["weatherProviders"].as_array().unwrap();
        let builtins = crate::weather_provider::BUILTIN;
        assert_eq!(choices.len(), builtins.len() + 1);
        for (entry, kind) in choices.iter().zip(builtins) {
            assert_eq!(entry["kind"], json!(kind));
            assert_eq!(
                entry["label"],
                crate::weather_provider::source(kind, locale)
            );
            assert_eq!(entry["keyed"], kind.keyed());
            assert_eq!(entry["currentOnly"], kind.current_only());
        }
        assert_eq!(
            choices.last().unwrap()["label"],
            locale.text(crate::locale::Key::WeatherCustom)
        );
        let words = data["words"].as_object().unwrap();
        for key in &keys {
            assert!(
                words
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty()),
                "{locale:?}: {key}"
            );
        }
        assert_eq!(
            words.len(),
            keys.len(),
            "unused keys: {:?}",
            words
                .keys()
                .filter(|k| !keys.contains(*k))
                .collect::<Vec<_>>()
        );
    }
}

fn edit(data: &Value, key: &str) -> Value {
    json!({"before":data[key],"after":data[key]})
}

#[test]
fn web_display_and_sensors_preserve_other_settings_and_validate_ranges() {
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.screen.prefs.pm25.enabled = false;
    let load = |nav: &mut App| apply(nav, &dir.0, "/api/settings", Value::Null).unwrap();
    let data = load(&mut nav);
    assert_eq!(data["info"]["panelVersion"], env!("CARGO_PKG_VERSION"));
    let mut screen = edit(&data, "display");
    screen["after"]["saver"] = json!(2);
    screen["after"]["from"] = json!(1440);
    screen["after"]["units"]["china"] = json!(true);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/display", screen.clone()),
        Err(422)
    );
    screen["after"]["from"] = json!(1350);
    apply(&mut nav, &dir.0, "/api/display", screen).unwrap();
    let mut sensors = edit(&data, "sensors");
    sensors["after"]["pm25"] = json!(true);
    sensors["after"]["offsets"][1] = json!({"milli":-2350,"percent":true});
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/sensors", sensors.clone()),
        Err(409)
    );
    nav.sensors.can_pm25 = true;
    sensors["after"]["offsets"][4]["percent"] = json!(true);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/sensors", sensors.clone()),
        Err(422)
    );
    assert_eq!(nav.screen.prefs.pm25.run, 0);
    sensors["after"]["offsets"][4]["percent"] = json!(false);
    apply(&mut nav, &dir.0, "/api/sensors", sensors.clone()).unwrap();
    assert_eq!(apply(&mut nav, &dir.0, "/api/sensors", sensors), Err(409));
    let p = crate::app::preferences::Preferences::load(&dir.0, "").unwrap();
    assert_eq!(p, nav.screen.prefs);
    assert_eq!((p.pm25.run, p.saver, p.from), (1, 2, 1350));
    assert!(p.units.china && p.offsets.0[1].percent);
    assert_eq!(p.offsets.0[1].milli, -2350);
    let mut reset = load(&mut nav);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/reset", reset.clone()),
        Err(422)
    );
    reset["confirm"] = json!(true);
    // Stale pages predate the warning about deleting shared Wi-Fi profiles.
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/reset", reset.clone()),
        Err(422)
    );
    reset["forgetWifi"] = json!(true);
    nav.screen.prefs.percent = !p.percent;
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/reset", reset.clone()),
        Err(409)
    );
    nav.screen.prefs = p;
    nav.screen.prefs.web_enabled = true;
    nav.screen.prefs.tvoc_reset_run = 13;
    nav.screen.prefs.co2_calibration_run = 4;
    for name in ["history.sqlite3", "time.json", "mqtt.json", "weather.json"] {
        fs::write(dir.0.join(name), b"stored").unwrap();
    }
    apply(&mut nav, &dir.0, "/api/reset", reset).unwrap();
    assert_eq!(nav.navigation.page, crate::nav::Page::Language);
    assert!(!nav.screen.prefs.web_enabled);
    assert_eq!(nav.screen.prefs.co2_calibration_run, 4);
    assert_eq!(nav.screen.prefs.tvoc_reset_run, 13);
    assert_eq!(fs::read(dir.0.join("history.sqlite3")).unwrap(), b"stored");
    for name in ["time.json", "mqtt.json", "weather.json"] {
        assert!(!dir.0.join(name).exists());
    }
    assert_eq!(nav.screen.prefs.pm25.run, 1);
    assert!(nav.screen.prefs.pm25.enabled);
    assert_eq!(nav.screen.prefs.offsets, Default::default());
}

#[test]
fn web_region_honors_zone_transitions_and_never_changes_station_utc() {
    let dir = Temp::new();
    let mut nav = App::co2();
    let utc = 1_780_000_000;
    nav.sync_display_time(Some(utc));
    let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    let mut form = edit(&data, "regional");
    form["after"]["locale"] = json!("fr");
    form["after"]["automatic"] = json!(false);
    form["after"]["zone"] = json!("Europe/London");
    form["after"]["location"] = json!("unknown");
    let submit = |nav: &mut App, b: &Value| apply(nav, &dir.0, "/api/regional", b.clone());
    assert_eq!(submit(&mut nav, &form), Err(422));
    form["after"]["location"] = json!("Europe/Moscow");
    form["local"] = json!([2026, 3, 29, 1, 30]);
    assert_eq!(submit(&mut nav, &form), Err(422));
    form["local"] = json!([2026, 10, 25, 1, 30]);
    let first = submit(&mut nav, &form).unwrap();
    assert_eq!(nav.screen.source_utc(), Some(utc));
    assert_eq!(nav.screen.prefs.locale, crate::locale::Locale::Fr);
    assert_eq!(nav.screen.prefs.location.key(), Some("Europe/Moscow"));
    let initial = nav.screen.unix;
    assert_eq!(submit(&mut nav, &form), Err(409));
    let mut next = edit(&first, "regional");
    next["local"] = form["local"].clone();
    next["second"] = json!(true);
    let result = submit(&mut nav, &next).unwrap();
    assert_eq!(nav.screen.unix, initial + 3600);
    let mut auto = edit(&result, "regional");
    auto["after"]["automatic"] = json!(true);
    submit(&mut nav, &auto).unwrap();
    assert_eq!(nav.screen.unix, utc);
}

#[test]
fn web_scan_keeps_the_lcd_page_and_power_state() {
    use crate::{
        nav::Page,
        screen::Mode,
        wifi::{Command, Event, Failure, Network},
    };
    let dir = Temp::new();
    for mode in [Mode::Active, Mode::Saver, Mode::Off] {
        let mut nav = App::co2();
        nav.navigation.page = Page::Menu;
        nav.screen.mode = mode;
        for success in [true, false] {
            let start = apply(&mut nav, &dir.0, "/api/wifi", json!({"action":"scan"})).unwrap();
            assert_eq!(start["wifiBusy"], true);
            assert!(nav.connectivity.wifi.web_scan_pending());
            assert_eq!(nav.navigation.page, Page::Menu);
            assert_eq!(nav.screen.mode, mode);
            assert!(matches!(
                nav.connectivity.wifi.take_request(),
                Some(Command::Scan)
            ));
            let event = if success {
                Event::Networks(vec![Network {
                    ssid: "lab".into(),
                    ..Default::default()
                }])
            } else {
                Event::Error(Failure::Timeout)
            };
            assert!(!nav.wifi_reply(event));
            assert_eq!(nav.navigation.page, Page::Menu);
            assert_eq!(nav.screen.mode, mode);
            let result = panel::info(&nav);
            assert_eq!(result["wifiBusy"], false);
            assert_eq!(result["networks"][0]["ssid"], "lab");
            assert_eq!(result["wifiError"].is_null(), success);
        }
    }
}

#[test]
fn web_wifi_uses_panel_queue_and_never_returns_credentials() {
    use crate::wifi::{Command, Event, Network};
    let dir = Temp::new();
    let mut nav = App::co2();
    let send = |nav: &mut App, b| apply(nav, &dir.0, "/api/wifi", b);
    nav.connectivity.wifi.read_only = true;
    let cmd = json!({"action":"connect","ssid":"lab","password":"demo-password","security":"Wpa2"});
    assert_eq!(send(&mut nav, cmd.clone()), Err(409));
    nav.connectivity.wifi.read_only = false;
    assert_eq!(send(&mut nav, cmd.clone()), Err(422));
    send(&mut nav, json!({"action":"scan"})).unwrap();
    assert!(matches!(
        nav.connectivity.wifi.take_request(),
        Some(Command::Scan)
    ));
    assert_eq!(send(&mut nav, cmd.clone()), Err(409));
    nav.wifi_reply(Event::Networks(vec![
        Network {
            ssid: "lab".into(),
            ..Default::default()
        },
        Network {
            ssid: "dacha".into(),
            saved: true,
            away: true,
            ..Default::default()
        },
    ]));
    let result = send(&mut nav, cmd).unwrap();
    assert!(!result.to_string().contains("demo-password"));
    assert_eq!(result["networks"][0]["away"], false);
    assert_eq!(result["networks"][1]["away"], true);
    assert!(
        matches!(nav.connectivity.wifi.take_request(),Some(Command::Connect{ssid,password,..}) if ssid=="lab" && password=="demo-password")
    );
}

#[test]
fn web_report_only_queues_a_confirmed_connection_once() {
    let dir = Temp::new();
    let mut nav = App::co2();
    let mut health = json!({"simulated":false,"mqtt_source":"profile","mqtt_revision":7,
            "mqtt_profile_error":false,"mqtt":{"id":"local_air_room","port":1883,
                "connected":false,"ha_discovery":false,"report_token":1234}});
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/report", health.clone()),
        Err(409)
    );
    health["mqtt"]["connected"] = json!(true);
    let result = apply(&mut nav, &dir.0, "/api/report", health.clone()).unwrap();
    assert!(nav.connectivity.mqtt.report.busy());
    assert!(!result.to_string().contains("report_token"));
    assert_eq!(apply(&mut nav, &dir.0, "/api/report", health), Err(409));
}

#[test]
fn web_cold_clock_requires_lcd_approval_and_respects_archive_minimum() {
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.sync_display_time(None);
    let minimum = 1_767_225_600_000;
    nav.clock_recovery(
        Duration::ZERO,
        false,
        Some(minimum),
        |_| panic!("premature clock write"),
        |_| None,
    );
    let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    let mut edit = edit(&data, "regional");
    edit["local"] = json!([2025, 12, 30, 10, 0]);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/regional", edit.clone()),
        Err(422)
    );
    // The zone picked in the same form is saved before the review.
    let zone = |nav: &App| nav.screen.prefs.clock.zone;
    let old = zone(&nav);
    edit["after"]["zone"] = json!("Asia/Tokyo");
    edit["after"]["automatic"] = json!(false);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/regional", edit.clone()),
        Err(422)
    );
    assert_eq!(zone(&nav), old);
    edit["local"] = json!([2026, 1, 3, 10, 0]);
    let body = serde_json::to_vec(&edit).unwrap();
    let failed = panel::handle("/api/regional", &body, &mut nav, &dir.0, &mut |_| false);
    assert_eq!(failed, Err(500));
    assert_eq!(zone(&nav), old);
    assert!(!nav.editors.datetime.recovering());
    let response = apply(&mut nav, &dir.0, "/api/regional", edit).unwrap();
    assert_eq!(response["review"], true);
    assert_eq!(response["regional"]["zone"], "Asia/Tokyo");
    assert_ne!(zone(&nav), old);
    assert_eq!(
        nav.navigation.page,
        crate::nav::Page::DateTime(crate::datetime::View::Review)
    );
    nav.clock_recovery(
        Duration::from_secs(1),
        false,
        Some(minimum),
        |_| panic!("premature clock write"),
        |_| None,
    );
    assert!(nav.screen.clock_unavailable);
}

#[test]
fn web_switch_survives_reload_waits_for_dhcp_and_stops_retrying_when_off() {
    use crate::{app::preferences::Preferences, nav::Page, touch::Pointer};
    let tmp = Temp::new();
    let mut nav = App::co2();
    let path = tmp.0.join("display.json");
    let mut legacy = json!(nav.screen.prefs);
    legacy.as_object_mut().unwrap().remove("web_enabled");
    fs::write(&path, legacy.to_string()).unwrap();
    nav.screen.prefs = Preferences::load(&tmp.0, "").unwrap();
    assert!(!nav.screen.prefs.web_enabled);
    let switch = |nav: &mut App| {
        nav.navigation.page = Page::Web;
        let pos = egui::pos2(600., 160.);
        nav.input(Pointer::Down(pos.into()));
        nav.input(Pointer::Up(pos.into()));
        nav.screen.prefs.save(&tmp.0).unwrap();
    };
    switch(&mut nav);
    let mut restored = App::co2();
    restored.screen.prefs = Preferences::load(&tmp.0, "").unwrap();
    assert!(restored.screen.prefs.web_enabled);
    let mut service = Service::default();
    let t = Instant::now();
    let loopback = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
    let health = || Value::Null;
    service.reconcile(&mut restored, &tmp.0, health, t, || None);
    assert!(restored.connectivity.web.address.is_empty() && restored.screen.prefs.web_enabled);
    let after = |n| t + Duration::from_secs(n);
    service.reconcile(&mut restored, &tmp.0, health, after(1), || {
        panic!("too early")
    });
    assert!(service.reconcile(&mut restored, &tmp.0, health, after(4), || Some(loopback)));
    let first = restored.connectivity.web.address.clone();
    assert!(first.starts_with("http://127.0.0.1:"));
    assert!(!service.reconcile(&mut restored, &tmp.0, health, after(20), || Some(loopback)));
    assert_eq!(restored.connectivity.web.address, first);
    assert!(service.reconcile(&mut restored, &tmp.0, health, after(40), || None));
    assert!(restored.connectivity.web.address.is_empty() && restored.screen.prefs.web_enabled);
    assert!(service.reconcile(&mut restored, &tmp.0, health, after(44), || Some(loopback)));
    assert!(restored
        .connectivity
        .web
        .address
        .starts_with("http://127.0.0.1:"));
    switch(&mut restored);
    assert!(service.reconcile(&mut restored, &tmp.0, health, after(45), || panic!("off")));
    assert!(!Preferences::load(&tmp.0, "").unwrap().web_enabled);
    assert!(restored.connectivity.web.address.is_empty());
    assert!(!service.reconcile(&mut restored, &tmp.0, health, after(60), || panic!("off")));
}

#[test]
fn named_city_outside_clock_menu_survives_a_web_edit_and_station_reload() {
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.sync_display_time(Some(1_780_000_000));
    let clock = nav.screen.prefs.clock;
    let city = crate::location::Selection::named("Europe/Paris", 2988507, "Paris")
        .unwrap()
        .with_coordinates(48.85, 2.35)
        .unwrap();
    nav.screen.prefs.location = city;
    let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    assert_eq!(data["regional"]["location"], "Europe/Paris");
    let mut form = edit(&data, "regional");
    form["after"]["locale"] = json!("fr");
    apply(&mut nav, &dir.0, "/api/regional", form).unwrap();
    let saved = crate::app::preferences::Preferences::load_station(&dir.0, "").unwrap();
    assert_eq!(saved.location, city);
    assert_eq!(saved.clock, clock);
    assert_eq!(saved.locale, crate::locale::Locale::Fr);
}

#[test]
fn named_city_survives_web_edits_and_can_be_replaced_by_its_zone_capital() {
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.sync_display_time(Some(1_780_000_000));
    let city = crate::location::Selection::named("Europe/Moscow", 500096, "Рязань")
        .unwrap()
        .with_coordinates(54.62696, 39.70415)
        .unwrap();
    nav.screen.prefs.location = city;
    let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    assert_eq!(data["regional"]["place"], json!([500096, "Рязань"]));
    let mut form = edit(&data, "regional");
    form["after"]["locale"] = json!("fr");
    let result = apply(&mut nav, &dir.0, "/api/regional", form).unwrap();
    assert_eq!(nav.screen.prefs.location, city);
    let mut form = edit(&result, "regional");
    form["after"]["place"] = json!([1, "other"]);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/regional", form.clone()),
        Err(422)
    );
    form["after"]["place"] = Value::Null;
    apply(&mut nav, &dir.0, "/api/regional", form).unwrap();
    assert_eq!(
        nav.screen.prefs.location,
        crate::location::Selection::from_key("Europe/Moscow")
    );
}

#[test]
fn approval_requires_a_fresh_tap_and_cannot_be_replaced() {
    use crate::touch::Pointer;
    let mut nav = App::co2();
    nav.screen.prefs.web_enabled = true;
    nav.connectivity.web.initial = true;
    let request = |until| {
        let (reply, rx) = mpsc::channel();
        (
            Approval {
                purpose: Purpose::Login,
                peer: "127.0.0.1".into(),
                until,
                reply,
            },
            rx,
        )
    };
    let (expired, result) = request(Instant::now());
    assert!(!nav.open_web_approval(expired));
    assert!(!result.try_recv().unwrap());
    let until = Instant::now() + Duration::from_secs(45);
    let (first, result) = request(until);
    nav.input(Pointer::button(525., 660., true));
    assert!(nav.open_web_approval(first));
    nav.input(Pointer::button(525., 660., false));
    assert!(matches!(result.try_recv(), Err(mpsc::TryRecvError::Empty)));
    let (second, duplicate) = request(until);
    assert!(!nav.open_web_approval(second));
    assert!(!duplicate.try_recv().unwrap());
    nav.input(Pointer::button(525., 660., true));
    nav.input(Pointer::button(525., 660., false));
    assert!(result.try_recv().unwrap());
}

#[test]
fn reset_conflicts_are_retryable_and_only_success_closes_the_listener() {
    use crate::{nav::Page, reset::View, touch::Pointer};
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.screen.prefs.web_enabled = true;
    let active = Arc::new(AtomicBool::new(true));
    nav.connectivity.web.active = Some(active.clone());
    let mut reset = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    reset["confirm"] = json!(true);
    reset["forgetWifi"] = json!(true);
    let operation = Slot::claim(&ota::BUSY).unwrap();
    assert_eq!(apply(&mut nav, &dir.0, "/api/reset", reset), Err(503));
    nav.navigation.page = Page::Reset(View::Confirm);
    nav.maintenance.reset_pending = true;
    assert!(!nav.commit_reset(&dir.0).unwrap());
    assert_eq!(nav.navigation.page, Page::Reset(View::Busy));
    assert!(!nav.screen.save_error && !nav.maintenance.reset_pending);
    assert!(active.load(Ordering::Acquire));
    drop(operation);
    nav.input(Pointer::button(525., 660., true));
    nav.input(Pointer::button(525., 660., false));
    assert_eq!(nav.navigation.page, Page::Reset(View::Confirm));
    assert!(!nav.maintenance.reset_pending);
    assert!(nav
        .reset_settings(&dir.0, |_| Err("failure".into()))
        .is_err());
    assert!(active.load(Ordering::Acquire));
    nav.maintenance.reset_pending = true;
    assert!(nav.commit_reset(&dir.0).unwrap());
    assert!(!active.load(Ordering::Acquire));
}

#[test]
fn saving_the_screen_keeps_the_screensaver_of_an_addon() {
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.screen.prefs.select_addon_saver(42);
    let mut save = |field: &str, value: Value| {
        let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
        let mut screen = edit(&data, "display");
        screen["after"][field] = value;
        apply(&mut nav, &dir.0, "/api/display", screen).unwrap();
        let p = nav.screen.prefs;
        (p.addon_saver, p.addon_saver_id, p.saver_kind(), p.manual)
    };
    assert_eq!(save("manual", json!(640)), (true, 42, 1, 640));
    let (addon, _, kind, _) = save("saver", json!(2));
    assert_eq!((addon, kind), (false, 2));
}

#[test]
fn eyes_round_trip_without_invalidating_legacy_station_offsets() {
    use crate::app::preferences::{Preferences, EYES};
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.screen.prefs.offsets.0[air_offsets::CO2].milli = 37_000;
    for kind in [EYES, 0, EYES, 2, 1, 4] {
        let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
        let mut screen = edit(&data, "display");
        screen["after"]["saver"] = json!(kind);
        let result = apply(&mut nav, &dir.0, "/api/display", screen);
        if kind == 4 {
            assert_eq!(result, Err(422));
            break;
        }
        result.unwrap();
        let saved = Preferences::load(&dir.0, "").unwrap();
        assert_eq!(saved.saver_kind(), kind);
        let raw = std::fs::read(dir.0.join("display.json")).unwrap();
        assert_eq!(
            air_offsets::profile::offsets(Some(&raw)),
            nav.screen.prefs.offsets
        );
        let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
        assert_eq!(data["display"]["saver"], kind);
    }
}

mod parity;

/// The paths under `/api/` that `text` names, up to a parameter.
fn routes(text: &str) -> std::collections::BTreeSet<&str> {
    text.split("/api/")
        .skip(1)
        .map(|rest| {
            let end = rest
                .find(|c: char| !c.is_ascii_lowercase() && !matches!(c, '/' | '-'))
                .unwrap_or(rest.len());
            rest[..end].trim_end_matches('/')
        })
        .filter(|route| !route.is_empty())
        .collect()
}

#[test]
fn the_reference_names_every_route() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let reference = fs::read_to_string(root.join("API.md")).unwrap();
    // Every request passes one of these two matches.
    let served = concat!(include_str!("http.rs"), include_str!("http/maintenance.rs"));
    assert!(routes(served).len() > 25);
    assert_eq!(routes(&reference), routes(served));
}

#[test]
fn web_forecast_only_returns_the_current_lcd_report() {
    let mut nav = App::co2();
    let feed = crate::app::forecast::tests::live();
    nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    nav.sync_display_time(feed["issued_s"].as_i64());
    nav.outdoor_update(Some(Ok(&feed)));
    let report = weather::forecast(&nav);
    assert_eq!(report["hourly"].as_array().unwrap().len(), 24);
    assert_eq!(report["daily"].as_array().unwrap().len(), 15);
    assert_eq!(report["hourly"][0]["sky"], "clear_day");
    assert_eq!(report["hourly"][0]["aqi"], 43);
    assert_eq!(report["city"], panel::info(&nav)["outside"]["city"]);
    nav.outdoor_update(Some(Err(())));
    assert!(weather::forecast(&nav).is_null());
}

#[test]
fn web_sampling_is_read_only_and_processes_require_explicit_demand() {
    let mut nav = App::co2();
    let page = nav.navigation.page;
    let summary = panel::resources(&mut nav, false);
    assert_eq!(summary["history"][59], 24);
    assert!(summary["processes"].is_null());
    assert!(nav.about.web_processes_until.is_none());
    let tasks = panel::resources(&mut nav, true);
    assert_eq!(tasks["processes"][0]["name"], "air-display");
    assert!(panel::resources(&mut nav, false)["processes"].is_null());
    assert!(nav.about.web_processes_until.is_some());
    assert_eq!(nav.navigation.page, page);
}
