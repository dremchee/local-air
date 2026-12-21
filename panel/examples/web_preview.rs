//! Loopback-only UI preview. Never load a real profile or connect to a broker.
use air_display::{web::Server, Preview};
use mqtt_profile::Profile;
use serde_json::{json, Value};
use std::sync::OnceLock;
use std::{
    fs,
    net::Ipv4Addr,
    os::unix::fs::DirBuilderExt,
    time::{Duration, Instant},
};

const START: i64 = 1_797_379_200_000;
static CLOCK: OnceLock<Instant> = OnceLock::new();

fn demo_ms() -> i64 {
    START + CLOCK.get_or_init(Instant::now).elapsed().as_millis() as i64
}

// A local fixture with a daily cycle, a gap and a few short peaks. No device I/O.
fn demo_history(path: &str) -> air_display::Result<Value> {
    use air_display::history::Window;
    let now = demo_ms();
    let (path, params) = path.split_once('?').unwrap_or((path, ""));
    let window = match path {
        "v1/history/24h" => Window::Day,
        "v1/history/30d" => Window::Month,
        _ => return Err("unknown preview period".into()),
    };
    let step = window.step();
    let end = (now + 10_800_000).div_euclid(step) * step - 10_800_000;
    let mut data = json!({"simulated":false,"now_ms":now,"window":window.name(),
        "end_ms":end,"step_ms":step,"sensors":{}});
    if let Some(raw) = params.strip_prefix("day_starts_s=") {
        let starts = raw
            .split(',')
            .map(str::parse::<i64>)
            .collect::<Result<Vec<_>, _>>()?;
        data["step_ms"] = Value::Null;
        data["start_ms"] = json!(starts[0] * 1000);
        data["end_ms"] = json!(starts[29] * 1000);
        data["day_starts_s"] = json!(starts);
    }
    for (key, (base, span)) in air_display::KEYS.into_iter().zip([
        (4., 13.),
        (60., 205.),
        (530., 610.),
        (38., 16.),
        (20.8, 4.6),
    ]) {
        let column: Vec<_> = (0..window.count())
            .map(|i| {
                let x = i as f64;
                if i == 12 {
                    return Value::Null;
                }
                if window == Window::Month {
                    let low = base + span * (0.1 + 0.12 * (x * 0.75).sin());
                    let high =
                        base + span * (0.9 + 0.3 * (x * 0.47).sin() + 0.16 * (x * 2.7).cos());
                    json!({"min":low,"max":high})
                } else {
                    let wave = 0.43
                        + 0.31 * (x * 0.15).sin()
                        + 0.14 * (x * 0.34).cos()
                        + 0.06 * (x * 1.83).sin();
                    let peak = 0.6 * (-((x - 46.) / 4.).powi(2)).exp();
                    json!(base + span * (wave + peak))
                }
            })
            .collect();
        data["sensors"][key] = json!(column);
    }
    Ok(data)
}

fn main() -> air_display::Result<()> {
    let dir = std::env::temp_dir().join(format!("cgs1-preview-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let mut ui = Preview::new()?;
    // Packages installed from the Add-ons page live with the preview.
    ui.egui.install_packages(
        &mut ui.app,
        &dir.join("packages"),
        &dir.join("package-values"),
    );
    let nav = &mut ui.app;
    nav.screen.prefs.web_enabled = true;
    nav.editors.cjk = true;
    nav.sensors.can_pm25 = true;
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
        nav,
        std::net::SocketAddrV4::new(
            Ipv4Addr::LOCALHOST,
            // A second preview can run next to one already open.
            std::env::var("CGS1_PREVIEW_PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(18080),
        ),
        &dir,
        || serde_json::json!({"demo":true,"mqtt_source":"profile","mqtt":{"connected":false}}),
    )?;
    println!(
        "{} — demo, simulated device confirmation, root / root",
        nav.connectivity.web.address
    );
    let mut approved = None;
    let start = *CLOCK.get_or_init(Instant::now);
    let mut last_sample = None;
    while !server.finished() {
        if locale_file.is_some() && last_check.elapsed() >= Duration::from_millis(250) {
            if let Some(locale) = read_locale() {
                ui.app.screen.prefs.locale = locale;
            }
            last_check = Instant::now();
        }
        let tick = start.elapsed().as_secs() / 5;
        if last_sample != Some(tick) {
            last_sample = Some(tick);
            let mut sensors = serde_json::Map::new();
            // The same readings as the touchscreen tour on the site.
            let values = [6., 93., 460., 40.9, 22.2];
            for (key, value) in air_display::KEYS.into_iter().zip(values) {
                let mut sample = serde_json::json!({"status":"collecting","value":value,
                    "raw":value,"age_ms":100,"polls":tick+1,"failures":0});
                if key == "pm25" && !ui.app.screen.prefs.pm25.enabled {
                    sample = serde_json::json!({"status":"disabled"});
                }
                sensors.insert(key.into(), sample);
            }
            ui.app.observe(
                &serde_json::json!({"version":1,"now_ms":demo_ms(),"history_day_starts":true,
                "sensors":sensors}),
            )?;
        }
        server.sync_history(&ui.app, demo_history);
        ui.egui.reload_packages(&mut ui.app);
        let check = ui.egui.package_check();
        let nav = &mut ui.app;
        server.poll(nav, &dir, |n| n.screen.prefs.save(&dir).is_ok(), &check);
        if let Some(cmd) = nav.connectivity.wifi.take_request() {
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
        if nav.connectivity.web.pending.is_some()
            && approved.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(1)
        {
            nav.connectivity.web.approve(true);
            approved = None;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}
