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
    for (index, (key, (base, span))) in air_display::KEYS
        .into_iter()
        .zip([
            (4., 13.),
            (60., 205.),
            (530., 610.),
            (38., 16.),
            (20.8, 4.6),
        ])
        .enumerate()
    {
        let column: Vec<_> = (0..window.count())
            .map(|i| {
                let x = i as f64 * (0.8 + index as f64 * 0.09) + index as f64 * 8.;
                if i == 12 {
                    return Value::Null;
                }
                if window == Window::Month {
                    let low = base + span * (0.1 + 0.12 * (x * 0.75).sin());
                    let high =
                        base + span * (0.9 + 0.3 * (x * 0.47).sin() + 0.12 * (x * 1.37).cos());
                    json!({"min":low,"max":high})
                } else {
                    let wave = 0.43
                        + 0.31 * (x * 0.15).sin()
                        + 0.14 * (x * 0.34).cos()
                        + 0.035 * (x * 1.03).sin();
                    let peak = 0.6 * (-((x - 46.) / 4.).powi(2)).exp();
                    json!(base + span * (wave + peak))
                }
            })
            .collect();
        data["sensors"][key] = json!(column);
    }
    Ok(data)
}

// Exercise the panel's weather parser without contacting a weather provider.
fn demo_weather(now: i64) -> Value {
    let hourly: Vec<_> = (0..24)
        .map(|i| {
            let at = (now / 3600 + i) * 3600;
            let hour = (at / 3600 + 3) % 24;
            let temp = [
                -6, -6, -6, -6, -7, -8, -9, -10, -11, -10, -9, -8, -7, -6, -5, -4, -4, -5, -6, -7,
                -7, -8, -8, -7,
            ][hour as usize];
            let sky = match hour {
                9..=12 => "partly_cloudy",
                13..=16 => "sun",
                17..=19 => "cloud",
                20..=23 => "snow",
                _ => "partly_cloudy_night",
            };
            json!({"at_s":at,"temp":temp,"sky":sky,"aqi":43+i%9})
        })
        .collect();
    let noon = (now + 10800).div_euclid(86400) * 86400 + 9 * 3600;
    let daily = [
        (-11,-4,"partly_cloudy"),(-11,-3,"snow"),(-7,-1,"cloud"),(-6,0,"snow"),
        (-10,-4,"partly_cloudy"),(-13,-6,"sun"),(-11,-5,"sun")
    ].into_iter().enumerate().map(|(i,(low,high,day))| {
        json!({"at_s":noon + i as i64*86400,"low":low,"high":high,"day":day,"night":"moon","aqi_min":31+i,"aqi_max":56+i})
    }).collect::<Vec<_>>();
    json!({"city":"Europe/Moscow", "source":"open_meteo_v1", "status":"ready",
        "issued_s":now,"hourly":hourly,"uv":1,
        "daily":daily})
}

fn main() -> air_display::Result<()> {
    let dir = std::env::temp_dir().join(format!("cgs1-preview-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let mut ui = Preview::new()?;
    let nav = &mut ui.app;
    nav.screen.prefs.web_enabled = true;
    nav.editors.cjk = true;
    nav.sensors.can_pm25 = true;
    nav.screen.prefs.location = air_display::location::Selection::from_key("Europe/Moscow");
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
        ui.app.sync_display_time(Some(demo_ms() / 1000));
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
            let now = demo_ms() / 1000;

            ui.app.outdoor_update(Some(Ok(&demo_weather(now))));
            ui.app.observe(
                &serde_json::json!({"version":1,"now_ms":demo_ms(),"history_day_starts":true,
                "co2_service":{"phase":"idle","abc_hours":180}, "tvoc_reset_run":0,
                "sensors":sensors}),
            )?;
        }
        server.sync_history(&ui.app, demo_history);
        let nav = &mut ui.app;
        server.poll(nav, &dir, |n| n.screen.prefs.save(&dir).is_ok());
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
