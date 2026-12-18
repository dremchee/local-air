use super::settings::Request;
use super::*;
use mqtt_profile::Profile;
use serde_json::json;
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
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
    assert!(a.session(&old).is_some());
    let record = a.admit("10.0.0.2", Instant::now()).unwrap();
    let staged = auth::Auth::stage(&tmp.0, "test-only-secret").unwrap();
    a.settle("10.0.0.2", &record, true, Instant::now()).unwrap();
    a.commit(&tmp.0, &record, staged).unwrap();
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
fn sessions_expire_when_idle_and_after_a_week() {
    let tmp = Temp::new();
    let mut a = auth::Auth::load(&tmp.0).unwrap();
    let t = Instant::now();
    let hour = Duration::from_secs(3600);
    let idle = a.issue_at(t).unwrap();
    let busy = a.issue_at(t).unwrap();
    for h in 1..=24 * 7 - 1 {
        assert!(a.session_at(&busy, t + hour * h).is_some(), "{h}");
        if h == 11 {
            assert!(a.session_at(&idle, t + hour * h).is_some());
        }
    }
    assert!(a.session_at(&idle, t + hour * 24).is_none());
    assert!(a.session_at(&busy, t + auth::LIFETIME).is_none());
}

#[test]
fn damaged_certificate_is_replaced_without_rotating_the_key() {
    let tmp = Temp::new();
    let ip = Ipv4Addr::new(192, 168, 1, 20);
    let first = tls::identity(&tmp.0, ip).unwrap();
    let path = tmp.0.join("web-cert.v1");
    let mut record = fs::read(&path).unwrap();
    *record.last_mut().unwrap() ^= 1;
    fs::write(&path, &record).unwrap();
    let repaired = tls::identity(&tmp.0, ip).unwrap();
    assert_ne!(fs::read(&path).unwrap(), record);
    assert_eq!(
        first.key.secret_pkcs8_der(),
        repaired.key.secret_pkcs8_der()
    );
    assert_eq!(repaired.cert, tls::identity(&tmp.0, ip).unwrap().cert);
}

#[test]
fn https_identity_survives_restarts_and_follows_the_address() {
    let tmp = Temp::new();
    let ip = Ipv4Addr::new(192, 168, 1, 20);
    let first = tls::identity(&tmp.0, ip).unwrap();
    let again = tls::identity(&tmp.0, ip).unwrap();
    assert_eq!(first.cert, again.cert);
    assert_eq!(first.key.secret_pkcs8_der(), again.key.secret_pkcs8_der());
    let key = fs::symlink_metadata(tmp.0.join("web-key.v1")).unwrap();
    assert_eq!(key.permissions().mode() & 0o777, 0o600);
    let moved = tls::identity(&tmp.0, Ipv4Addr::new(192, 168, 1, 21)).unwrap();
    assert_ne!(first.cert, moved.cert);
    assert_eq!(first.key.secret_pkcs8_der(), moved.key.secret_pkcs8_der());
    // A damaged key is replaced together with its certificate.
    fs::write(tmp.0.join("web-key.v1"), "broken").unwrap();
    let fresh = tls::identity(&tmp.0, Ipv4Addr::new(192, 168, 1, 21)).unwrap();
    assert_ne!(fresh.key.secret_pkcs8_der(), moved.key.secret_pkcs8_der());
    assert_ne!(fresh.cert, moved.cert);
}

fn apply(nav: &mut Navigation, dir: &Path, path: &str, data: Value) -> settings::Reply {
    let (reply, rx) = mpsc::channel();
    Request {
        route: path.into(),
        body: data.to_string().into_bytes(),
        deadline: Instant::now() + Duration::from_secs(2),
        reply,
    }
    .apply(nav, dir, &mut |n| n.screen.prefs.save(dir).is_ok());
    rx.recv().unwrap()
}

#[test]
fn never_leak_or_redirect_mqtt_credentials_or_overwrite_a_newer_edit() {
    let tmp = Temp::new();
    let mut nav = Navigation::co2();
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
fn https_requires_origin_login_and_panel_approval() {
    let dir = Temp::new();
    let mut nav = Navigation::co2();
    nav.screen.prefs.web_enabled = true;
    nav.screen.prefs.locale = crate::locale::Locale::De;
    let server = Server::start(
        &mut nav,
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
        &dir.0,
        || Value::Null,
    )
    .unwrap();
    let host = nav.web.address.trim_start_matches("https://").to_owned();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(server.cert.clone()).unwrap();
    #[allow(deprecated)]
    let config = Arc::new(
        rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth(),
    );
    let tester = thread::spawn(move || {
        let cleartext = |path: &str| {
            let mut socket = TcpStream::connect(&host).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            write!(socket, "GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
            let mut out = String::new();
            socket.read_to_string(&mut out).unwrap();
            out
        };
        let redirect = cleartext("/");
        assert!(redirect.starts_with("HTTP/1.1 302"));
        assert!(redirect.contains(&format!("Location: https://{host}/\r\n")));
        assert!(cleartext("/api/settings").starts_with("HTTP/1.1 400"));
        let connect = |req: String| {
            let socket = TcpStream::connect(&host).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(7)))
                .unwrap();
            let conn =
                rustls::ClientConnection::new(config.clone(), Ipv4Addr::LOCALHOST.into()).unwrap();
            let mut s = rustls::StreamOwned::new(conn, socket);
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
        assert!(page.contains(r#"<html lang="de">"#));
        assert!(page.contains(r#"<script type="module" src="/app.mjs">"#));
        for route in ["/app.mjs", "/components/display/display.mjs", "/alpine.js"] {
            assert!(public(route).contains("Content-Type: text/javascript; charset=utf-8"));
        }
        assert!(public("/api/session").contains(r#""locale":"de""#));
        assert!(get("").starts_with("HTTP/1.1 401"));
        for route in [
            "/api/info",
            "/api/samples",
            "/api/events/status",
            "/api/events/samples",
        ] {
            assert!(public(route).starts_with("HTTP/1.1 401"), "{route}");
        }
        let body = r#"{"username":"root","password":"root"}"#;
        let login = |origin: &str| {
            request(format!("POST /api/login HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()))
        };
        assert!(login("https://other.invalid").starts_with("HTTP/1.1 400"));
        let local = format!("https://{host}");
        assert!(login(&local).starts_with("HTTP/1.1 403"));
        let language = public("/api/locale");
        assert!(language.contains(r#""locale":"zh-Hant""#));
        assert!(
            language.contains(crate::locale::Locale::ZhHant.text(crate::locale::Key::WebSignIn))
        );
        assert!(get("").starts_with("HTTP/1.1 401"));
        let ok = login(&local);
        assert!(ok.starts_with("HTTP/1.1 200"));
        let token = ok
            .split_once("Set-Cookie: ")
            .unwrap()
            .1
            .split(';')
            .next()
            .unwrap();
        assert!(get(token).contains("\"has_password\":false"));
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
        if nav.web.pending.is_some() {
            approvals += 1;
            nav.screen.prefs.locale = crate::locale::Locale::ZhHant;
            server.poll(&mut nav, &dir.0, |n| n.screen.prefs.save(&dir.0).is_ok());
            assert_eq!(nav.page, crate::nav::Page::Web);
            assert_eq!(nav.screen.mode, crate::screen::Mode::Active);
            let x = if approvals == 1 { 195. } else { 525. };
            nav.input(crate::touch::Pointer::button(x, 660., true));
            nav.input(crate::touch::Pointer::button(x, 660., false));
            assert!(nav.web.pending.is_none());
        }
        thread::sleep(Duration::from_millis(10));
    }
    tester.join().unwrap();
    assert_eq!(approvals, 2);
    assert!(server.finished());
    assert!(
        !crate::screen::Preferences::load(&dir.0, "")
            .unwrap()
            .web_enabled
    );
}

#[test]
fn web_components_are_embedded_with_external_scoped_css() {
    let html = include_str!(concat!(env!("OUT_DIR"), "/index.html"));
    let css = include_str!(concat!(env!("OUT_DIR"), "/style.css"));
    assert!(!html.contains("<style"));
    assert!(!html.contains("<!-- components -->"));
    assert!(html.contains(r#"<template id="cgs-regional">"#));
    assert!(css.contains("@scope (cgs-regional) to ([data-cgs])"));
    for tag in html.split("<cgs-").skip(1) {
        let name = tag.split(['>', ' ']).next().unwrap();
        let template = format!(r#"<template id="cgs-{name}">"#);
        assert_eq!(html.matches(&template).count(), 1, "{name}");
    }
    for (path, module) in http::MODULES {
        assert!(!module.contains("innerHTML"), "{path}");
        assert!(!module.contains("<template"), "{path}");
    }
}

#[test]
fn templates_use_only_what_the_csp_build_of_alpine_parses() {
    let html = include_str!(concat!(env!("OUT_DIR"), "/index.html"));
    for attr in html
        .split(" x-")
        .chain(html.split(" :"))
        .chain(html.split(" @"))
        .skip(1)
    {
        let Some((_, rest)) = attr.split_once("=\"") else {
            continue;
        };
        let expr = rest.split('"').next().unwrap();
        for bad in ["?.", "??", "=>", "`"] {
            assert!(!expr.contains(bad), "{bad} in {expr}");
        }
    }
}

#[test]
fn web_copy_uses_the_panel_catalogue() {
    use crate::locale::Locale;
    let html = include_str!(concat!(env!("OUT_DIR"), "/index.html"));
    let js = http::MODULES
        .iter()
        .map(|(_, src)| *src)
        .collect::<Vec<_>>()
        .join("\n");
    let mut keys = std::collections::BTreeSet::new();
    for src in [html, js.as_str()] {
        assert!(!src.chars().any(|c| ('\u{0400}'..='\u{04ff}').contains(&c)));
        for reference in src.split("words.").skip(1) {
            keys.insert(
                reference
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .next()
                    .unwrap(),
            );
        }
    }
    // Message keys are kept until render so outstanding errors also change language.
    for literal in js
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(|line| line.split('\'').skip(1).step_by(2))
    {
        if literal.starts_with(char::is_uppercase)
            && literal.chars().all(char::is_alphabetic)
            && !matches!(literal, "POST" | "Qingping" | "Open")
        {
            keys.insert(literal);
        }
    }
    for locale in Locale::ALL {
        let page = i18n::page(locale);
        let payload = page
            .split_once(r#"id="translations">"#)
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0;
        let data: Value = serde_json::from_str(payload).unwrap();
        assert_eq!(data["locale"], json!(locale));
        let words = data["words"].as_object().unwrap();
        for key in &keys {
            assert!(
                words
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty()),
                "{locale:?}: {key}"
            );
        }
        assert_eq!(words.len(), keys.len());
    }
}

fn edit(data: &Value, key: &str) -> Value {
    json!({"before":data[key],"after":data[key]})
}

#[test]
fn web_display_and_sensors_preserve_other_settings_and_validate_ranges() {
    let dir = Temp::new();
    let mut nav = Navigation::co2();
    nav.screen.prefs.pm25_enabled = false;
    let load = |nav: &mut Navigation| apply(nav, &dir.0, "/api/settings", Value::Null).unwrap();
    let data = load(&mut nav);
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
    nav.can_pm25 = true;
    sensors["after"]["offsets"][4]["percent"] = json!(true);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/sensors", sensors.clone()),
        Err(422)
    );
    assert_eq!(nav.screen.prefs.pm25_run, 0);
    sensors["after"]["offsets"][4]["percent"] = json!(false);
    apply(&mut nav, &dir.0, "/api/sensors", sensors.clone()).unwrap();
    assert_eq!(apply(&mut nav, &dir.0, "/api/sensors", sensors), Err(409));
    let p = crate::screen::Preferences::load(&dir.0, "").unwrap();
    assert_eq!(p, nav.screen.prefs);
    assert_eq!((p.pm25_run, p.saver, p.from), (1, 2, 1350));
    assert!(p.units.china && p.offsets.0[1].percent);
    assert_eq!(p.offsets.0[1].milli, -2350);
    let mut reset = load(&mut nav);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/reset", reset.clone()),
        Err(422)
    );
    reset["confirm"] = json!(true);
    nav.screen.prefs.percent = !p.percent;
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/reset", reset.clone()),
        Err(409)
    );
    nav.screen.prefs = p;
    apply(&mut nav, &dir.0, "/api/reset", reset).unwrap();
    assert_eq!(nav.screen.prefs.pm25_run, 1);
    assert!(nav.screen.prefs.pm25_enabled);
    assert_eq!(nav.screen.prefs.offsets, Default::default());
}

#[test]
fn web_region_honors_zone_transitions_and_never_changes_station_utc() {
    let dir = Temp::new();
    let mut nav = Navigation::co2();
    let utc = 1_780_000_000;
    nav.sync_display_time(Some(utc));
    let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    let mut form = edit(&data, "regional");
    form["after"]["locale"] = json!("fr");
    form["after"]["automatic"] = json!(false);
    form["after"]["zone"] = json!("Europe/London");
    form["after"]["location"] = json!("unknown");
    let submit = |nav: &mut Navigation, b: &Value| apply(nav, &dir.0, "/api/regional", b.clone());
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
        let mut nav = Navigation::co2();
        nav.page = Page::Menu;
        nav.screen.mode = mode;
        for success in [true, false] {
            let start = apply(&mut nav, &dir.0, "/api/wifi", json!({"action":"scan"})).unwrap();
            assert_eq!(start["wifiBusy"], true);
            assert!(nav.wifi.web_scan_pending());
            assert_eq!(nav.page, Page::Menu);
            assert_eq!(nav.screen.mode, mode);
            assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
            let event = if success {
                Event::Networks(vec![Network {
                    ssid: "lab".into(),
                    ..Default::default()
                }])
            } else {
                Event::Error(Failure::Timeout)
            };
            assert!(!nav.wifi_reply(event));
            assert_eq!(nav.page, Page::Menu);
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
    let mut nav = Navigation::co2();
    let send = |nav: &mut Navigation, b| apply(nav, &dir.0, "/api/wifi", b);
    nav.wifi.read_only = true;
    let cmd = json!({"action":"connect","ssid":"lab","password":"demo-password","security":"Wpa2"});
    assert_eq!(send(&mut nav, cmd.clone()), Err(409));
    nav.wifi.read_only = false;
    assert_eq!(send(&mut nav, cmd.clone()), Err(422));
    send(&mut nav, json!({"action":"scan"})).unwrap();
    assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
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
        matches!(nav.wifi.take_request(),Some(Command::Connect{ssid,password,..}) if ssid=="lab" && password=="demo-password")
    );
}

#[test]
fn web_report_only_queues_a_confirmed_connection_once() {
    let dir = Temp::new();
    let mut nav = Navigation::co2();
    let mut health = json!({"simulated":false,"mqtt_source":"profile","mqtt_revision":7,
            "mqtt_profile_error":false,"mqtt":{"id":"local_air_room","port":1883,
                "connected":false,"ha_discovery":false,"report_token":1234}});
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/report", health.clone()),
        Err(409)
    );
    health["mqtt"]["connected"] = json!(true);
    let result = apply(&mut nav, &dir.0, "/api/report", health.clone()).unwrap();
    assert!(nav.mqtt_report.busy());
    assert!(!result.to_string().contains("report_token"));
    assert_eq!(apply(&mut nav, &dir.0, "/api/report", health), Err(409));
}

#[test]
fn web_cold_clock_requires_lcd_approval_and_respects_archive_minimum() {
    let dir = Temp::new();
    let mut nav = Navigation::co2();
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
    edit["local"] = json!([2026, 1, 3, 10, 0]);
    let response = apply(&mut nav, &dir.0, "/api/regional", edit).unwrap();
    assert_eq!(response["review"], true);
    assert_eq!(
        nav.page,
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
    use crate::{nav::Page, screen::Preferences, touch::Pointer};
    let tmp = Temp::new();
    let mut nav = Navigation::co2();
    let path = tmp.0.join("display.json");
    let mut legacy = json!(nav.screen.prefs);
    legacy.as_object_mut().unwrap().remove("web_enabled");
    fs::write(&path, legacy.to_string()).unwrap();
    nav.screen.prefs = Preferences::load(&tmp.0, "").unwrap();
    assert!(!nav.screen.prefs.web_enabled);
    let switch = |nav: &mut Navigation| {
        nav.page = Page::Web;
        let pos = egui::pos2(600., 160.);
        nav.input(Pointer::Down(pos));
        nav.input(Pointer::Up(pos));
        nav.screen.prefs.save(&tmp.0).unwrap();
    };
    switch(&mut nav);
    let mut restored = Navigation::co2();
    restored.screen.prefs = Preferences::load(&tmp.0, "").unwrap();
    assert!(restored.screen.prefs.web_enabled);
    let mut service = Service::default();
    let t = Instant::now();
    let loopback = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
    let health = || Value::Null;
    service.reconcile(&mut restored, &tmp.0, health, t, || None);
    assert!(restored.web.address.is_empty() && restored.screen.prefs.web_enabled);
    let after = |n| t + Duration::from_secs(n);
    service.reconcile(&mut restored, &tmp.0, health, after(1), || {
        panic!("too early")
    });
    assert!(service.reconcile(&mut restored, &tmp.0, health, after(4), || Some(loopback)));
    let first = restored.web.fingerprint.clone();
    assert!(!first.is_empty());
    assert!(!service.reconcile(&mut restored, &tmp.0, health, after(20), || Some(loopback)));
    assert_eq!(restored.web.fingerprint, first);
    assert!(service.reconcile(&mut restored, &tmp.0, health, after(40), || None));
    assert!(restored.web.address.is_empty() && restored.screen.prefs.web_enabled);
    assert!(service.reconcile(&mut restored, &tmp.0, health, after(44), || Some(loopback)));
    // The same address keeps the stored certificate.
    assert_eq!(restored.web.fingerprint, first);
    switch(&mut restored);
    assert!(service.reconcile(&mut restored, &tmp.0, health, after(45), || panic!("off")));
    assert!(!Preferences::load(&tmp.0, "").unwrap().web_enabled);
    assert!(restored.web.address.is_empty());
    assert!(!service.reconcile(&mut restored, &tmp.0, health, after(60), || panic!("off")));
}

#[test]
fn named_city_outside_clock_menu_survives_a_web_edit_and_station_reload() {
    let dir = Temp::new();
    let mut nav = Navigation::co2();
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
    let saved = crate::screen::Preferences::load_station(&dir.0, "").unwrap();
    assert_eq!(saved.location, city);
    assert_eq!(saved.clock, clock);
    assert_eq!(saved.locale, crate::locale::Locale::Fr);
}

#[test]
fn named_city_survives_web_edits_and_can_be_replaced_by_its_zone_capital() {
    let dir = Temp::new();
    let mut nav = Navigation::co2();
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
    let mut nav = Navigation::co2();
    nav.screen.prefs.web_enabled = true;
    nav.web.initial = true;
    let request = |until| {
        let (reply, rx) = mpsc::channel();
        (
            Approval {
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
