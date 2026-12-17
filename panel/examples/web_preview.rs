//! Loopback-only UI preview. Never load a real profile or connect to a broker.
use air_display::{nav::Navigation, web::Server};
use mqtt_profile::Profile;
use std::{
    fs,
    net::Ipv4Addr,
    os::unix::fs::DirBuilderExt,
    time::{Duration, Instant},
};

fn main() -> air_display::Result<()> {
    let dir = std::env::temp_dir().join(format!("cgs1-preview-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let mut nav = Navigation::co2();
    nav.screen.prefs.web_enabled = true;
    nav.cjk = true;
    nav.can_pm25 = true;
    nav.sync_display_time(Some(1_797_379_200));
    Profile {
        host: Ipv4Addr::new(192, 168, 1, 20),
        enabled: true,
        revision: 1,
        discovery: true,
        ..Default::default()
    }
    .save(&dir)?;
    // Simulate changing the panel language without restarting the preview.
    let locale_file = std::env::var_os("CGS1_PREVIEW_LOCALE_FILE");
    let read_locale = || {
        let tag = fs::read_to_string(locale_file.as_ref()?).ok()?;
        serde_json::from_value(serde_json::json!(tag.trim())).ok()
    };
    if let Some(locale) = read_locale() {
        nav.screen.prefs.locale = locale;
    }
    let mut last_check = Instant::now();
    let server = Server::start(
        &mut nav,
        std::net::SocketAddrV4::new(
            Ipv4Addr::LOCALHOST,
            // A second preview can run next to one already open.
            std::env::var("CGS1_PREVIEW_PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(18443),
        ),
        &dir,
        || serde_json::json!({"demo":true,"mqtt_source":"profile","mqtt":{"connected":false}}),
    )?;
    println!(
        "{} — demo, simulated device confirmation, root / root",
        nav.web.address
    );
    let mut approved = None;
    while !server.finished() {
        if locale_file.is_some() && last_check.elapsed() >= Duration::from_millis(250) {
            if let Some(locale) = read_locale() {
                nav.screen.prefs.locale = locale;
            }
            last_check = Instant::now();
        }
        server.poll(&mut nav, &dir, |n| n.screen.prefs.save(&dir).is_ok());
        if let Some(cmd) = nav.wifi.take_request() {
            use air_display::wifi::{Command, Event, Network};
            nav.wifi_reply(match cmd {
                Command::Scan => Event::Networks(vec![Network {
                    ssid: "Demo Wi-Fi".into(),
                    signal: 80,
                    saved: true,
                    connected: true,
                    ..Default::default()
                }]),
                Command::Forget { .. } => Event::Forgotten,
                _ => Event::Connected,
            });
        }
        if nav.web.pending.is_some()
            && approved.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(1)
        {
            nav.web.approve(true);
            approved = None;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}
