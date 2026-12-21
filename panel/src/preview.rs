//! Exercise the real UI without opening the panel, writing settings or controlling power.
use super::*;
#[cfg(not(target_arch = "arm"))]
pub mod bundle;
pub mod forecast;
use air_display::{datetime::View, screen::Mode, system::Power};
use std::time::Duration;

/// Tap the settings tile of `page`, scrolling the menu to it first.
pub fn open_tile(ui: &mut Egui, page: Page) -> Result<()> {
    let Some((scroll, at)) = air_display::nav::menu_tap(page) else {
        return Err(format!("{page:?} has no settings tile").into());
    };
    if ui.nav.page != Page::Menu {
        return Err(format!("menu expected before {page:?}, got {:?}", ui.nav.page).into());
    }
    ui.nav.scroll = scroll;
    let (x, y) = (at.x as i32, at.y as i32);
    gesture(ui, x, y, x, y)?;
    if ui.nav.page != page {
        return Err(format!("tile {page:?} opened {:?}", ui.nav.page).into());
    }
    Ok(())
}

pub fn sensor_reset(mut ui: Egui, dir: &Path) -> Result<()> {
    use air_display::offset::View;
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let tap = |ui: &mut Egui, x, y| gesture(ui, x, y, x, y);
    gesture(&mut ui, 630, 360, 120, 360)?;
    tap(&mut ui, 550, 350)?;
    open_tile(&mut ui, Page::Offset(View::Reset))?;
    for (name, y, view) in [
        ("ResetTvoc", 160, View::ResetTvoc),
        ("ResetCo2", 260, View::ResetCo2),
    ] {
        tap(&mut ui, 300, y)?;
        if ui.nav.page != Page::Offset(view) {
            return Err(format!("sensor reset page {view:?} unreachable").into());
        }
        ui.render(&mut pixels)?;
        save(dir, name, &pixels)?;
        tap(&mut ui, 55, 55)?;
    }
    Ok(())
}

pub fn system(mut ui: Egui, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut shot = |ui: &mut Egui, name: &str, page: Page| -> Result<()> {
        if ui.nav.page != page {
            return Err(format!("expected {page:?} for {name} got {:?}", ui.nav.page).into());
        }
        ui.render(&mut pixels)?;
        save(dir, name, &pixels)
    };
    let tap = |ui: &mut Egui, x, y| gesture(ui, x, y, x, y);
    ui.nav.screen.unix = 1797349260;
    ui.battery = Some(83);
    ui.supply = Some(air_display::system::Supply::Charging);
    gesture(&mut ui, 630, 360, 120, 360)?;
    tap(&mut ui, 550, 350)?;
    open_tile(&mut ui, Page::DateTime(View::Main))?;
    let main = Page::DateTime(View::Main);
    shot(&mut ui, "DateTimePage-auto", main)?;
    tap(&mut ui, 600, 260)?;
    shot(&mut ui, "DateTimePage", main)?;
    for (name, y, view) in [
        ("TimeZoneSelector", 360, View::Zone),
        ("DateSelector", 460, View::Date),
        ("TimeSelector", 560, View::Time),
        ("TimeSelector-12", 560, View::Time),
    ] {
        if name.ends_with("-12") {
            tap(&mut ui, 600, 160)?;
        }
        tap(&mut ui, 240, y)?;
        shot(&mut ui, name, Page::DateTime(view))?;
        tap(&mut ui, 55, 55)?;
    }
    tap(&mut ui, 55, 55)?;
    tap(&mut ui, 55, 55)?;
    gesture(&mut ui, 100, 330, 640, 330)?;
    shot(&mut ui, "Charging", Page::Sensors)?;
    ui.nav.power_key(true, Duration::ZERO);
    ui.nav.tick_ui(Duration::from_millis(1500));
    ui.nav.power_key(false, Duration::from_secs(2));
    if ui.nav.power != Power::Menu {
        return Err("hold failed".into());
    }
    shot(&mut ui, "PowerOffPage", Page::Sensors)?;
    tap(&mut ui, 100, 200)?;
    if ui.nav.power != Power::Closed {
        return Err("cancel failed".into());
    }
    ui.nav.power = Power::Waiting;
    shot(&mut ui, "WatingShutdown", Page::Sensors)?;
    ui.nav.power = Power::Closed;
    ui.nav.screen.seconds = 18 * 3600 + 41 * 60 + 25;
    ui.nav.screen.unix = 1797349285;
    ui.nav.screen.prefs.clock.h24 = true;
    for (name, kind, mg) in [
        ("FlipClockPage-gl", 1, false),
        ("FlipClockWithReadingsPage-gl", 2, false),
        ("AnalogClockPage-gl", 0, false),
        ("FlipClockWithReadingsPage-mg-gl", 2, true),
        ("AnalogClockPage-mg-gl", 0, true),
    ] {
        ui.nav.screen.mode = Mode::Saver;
        ui.nav.screen.prefs.saver = kind;
        ui.nav.screen.prefs.units.tvoc = if mg {
            air_display::units::VocUnit::MgM3
        } else {
            air_display::units::VocUnit::Ppb
        };
        shot(&mut ui, name, Page::Sensors)?;
    }
    ui.nav.screen.mode = Mode::Active;
    for (name, page) in [
        ("Standard", Page::Units(air_display::units::View::Standard)),
        ("Units", Page::Units(air_display::units::View::Main)),
        ("PM25", Page::Pm25),
        ("Offsets", Page::Offset(air_display::offset::View::Main)),
    ] {
        ui.nav.page = page;
        shot(&mut ui, name, page)?;
    }
    let editor = Page::Offset(air_display::offset::View::Edit);
    tap(&mut ui, 240, 360)?;
    shot(&mut ui, "OffsetAdd", editor)?;
    tap(&mut ui, 300, 360)?;
    shot(
        &mut ui,
        "OffsetKeyboard",
        Page::Offset(air_display::offset::View::Keyboard),
    )?;
    tap(&mut ui, 60, 60)?;
    tap(&mut ui, 500, 160)?;
    shot(&mut ui, "OffsetSubtract", editor)?;
    tap(&mut ui, 500, 260)?;
    shot(&mut ui, "OffsetSubtractPercent", editor)?;
    tap(&mut ui, 200, 160)?;
    shot(&mut ui, "OffsetAddPercent", editor)?;
    tap(&mut ui, 60, 60)?;
    tap(&mut ui, 240, 560)?;
    shot(&mut ui, "OffsetTemperature", editor)?;
    tap(&mut ui, 60, 60)?;
    tap(&mut ui, 240, 260)?;
    shot(&mut ui, "OffsetTvoc", editor)?;
    tap(&mut ui, 300, 260)?;
    shot(
        &mut ui,
        "OffsetTvocKeyboard",
        Page::Offset(air_display::offset::View::Keyboard),
    )?;
    println!("PASS settings, manual pickers, power hold/cancel, savers, units and offsets");
    Ok(())
}

pub fn motion(mut ui: Egui, dir: Option<&Path>) -> Result<()> {
    if let Some(dir) = dir {
        fs::create_dir_all(dir)?;
    }
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.battery = Some(83);
    ui.supply = Some(air_display::system::Supply::Charging);
    ui.nav.screen.prefs.percent = true;
    ui.prepare_cards(&mut pixels)?;
    let mut times = Vec::new();
    let mut group = String::new();
    let mut n = 0;
    let mut phase = |ui: &mut Egui, ms: u64, name: &str| -> Result<()> {
        if name != group && !times.is_empty() {
            times.sort_unstable();
            println!(
                "{group} n={} render_us median={} p95={}",
                times.len(),
                times[times.len() / 2],
                times[(times.len() - 1) * 95 / 100]
            );
            times.clear();
        }
        group = name.to_owned();
        if name.is_empty() {
            return Ok(());
        }
        let now = Duration::from_millis(ms);
        let before = Instant::now();
        ui.nav.tick_ui(now);
        ui.render(&mut pixels)?;
        times.push(before.elapsed().as_micros());
        if let Some(dir) = dir {
            save(dir, &format!("f{n:03}"), &pixels)?;
        }
        n += 1;
        Ok(())
    };
    let point = |ui: &mut Egui, t, x, y, down| {
        ui.nav
            .input_at(Pointer::button(x, y, down), Duration::from_millis(t))
    };
    for t in (0..6400).step_by(40) {
        match t {
            320 => {
                point(&mut ui, t, 170., 480., true);
            }
            360 => {
                point(&mut ui, t, 170., 480., false);
            }
            960 => {
                point(&mut ui, t, 620., 350., true);
            }
            1000..=1160 => {
                ui.nav.input_at(
                    Pointer::Move(egui::pos2(620. - (t - 960) as f32 * 2., 350.)),
                    Duration::from_millis(t),
                );
            }
            1200 => {
                point(&mut ui, t, 140., 350., false);
            }
            1600 | 2360 | 2840 => {
                let (x, y) = match t {
                    1600 => (350., 350.),
                    2360 => (555., 380.),
                    _ => (360., 650.),
                };
                point(&mut ui, t - 20, x, y, true);
                point(&mut ui, t, x, y, false);
            }
            3600 => {
                point(&mut ui, t - 20, 550., 350., true);
                point(&mut ui, t, 550., 350., false);
            }
            3920 => {
                point(&mut ui, t, 145., 580., true);
            }
            3960..=4080 => {
                ui.nav.input_at(
                    Pointer::Move(egui::pos2(145., 580. - (t - 3920) as f32 * 1.35)),
                    Duration::from_millis(t),
                );
            }
            4120 => {
                point(&mut ui, t, 145., 320., false);
            }
            5040 => {
                if ui.nav.scroll <= 260. || ui.nav.page != Page::Menu {
                    return Err("missing flick".into());
                }
                ui.nav.screen.mode = Mode::Saver;
                ui.nav.screen.prefs.saver = 2;
                ui.nav.screen.seconds = 17 * 3600 + 3599;
            }
            5480 => {
                ui.nav.screen.seconds = 18 * 3600;
            }
            _ => {}
        }
        phase(
            &mut ui,
            t,
            match t {
                0..960 => "cards",
                960..1600 => "swipe",
                1600..3600 => "light",
                3600..5040 => "menu",
                _ => "flip",
            },
        )?;
    }
    phase(&mut ui, 6400, "")?;
    println!("PASS motion {n} frames");
    Ok(())
}

/// Walk the real touchscreen route and render offline fixtures. No network driver.
pub fn languages(mut ui: Egui, dir: &Path) -> Result<()> {
    use air_display::{
        locale::Locale,
        wifi::{Event, Network, Security},
    };
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.nav.screen.seconds = 18 * 3600 + 41 * 60 + 25;
    ui.nav.screen.unix = 1797349285;
    gesture(&mut ui, 630, 360, 120, 360)?;
    gesture(&mut ui, 550, 350, 550, 350)?;
    for (i, locale) in Locale::ALL.into_iter().enumerate() {
        if locale.chinese() && !ui.nav.cjk {
            return Err("Source Han Sans unavailable".into());
        }
        open_tile(&mut ui, Page::Language)?;
        let x = 190 + (i % 2) as i32 * 340;
        let y = 160 + (i / 2) as i32 * 100;
        gesture(&mut ui, x, y, x, y)?;
        if ui.nav.screen.prefs.locale != locale {
            return Err("language selection failed".into());
        }
        let mut shot = |ui: &mut Egui, name: &str| -> Result<()> {
            ui.render(&mut pixels)?;
            save(dir, &format!("{name}-{i}"), &pixels)
        };
        shot(&mut ui, "languages")?;
        gesture(&mut ui, 55, 55, 55, 55)?;
        ui.nav.scroll = 0.;
        shot(&mut ui, "menu")?;
        ui.nav.scroll = air_display::nav::MAX_SCROLL;
        shot(&mut ui, "bottom")?;
        open_tile(&mut ui, Page::About)?;
        let scroll = ui.nav.scroll;
        shot(&mut ui, "about")?;
        let prefs = ui.nav.screen.prefs;
        gesture(&mut ui, 330, 660, 330, 660)?;
        use air_display::about::Diagnostic;
        if ui.nav.page != Page::Diagnostics(Diagnostic::Overview) {
            return Err("diagnostics unreachable".into());
        }
        shot(&mut ui, "diagnostics")?;
        for row in 0..6 {
            let y = 160 + row * 100;
            gesture(&mut ui, 300, y, 300, y)?;
            match ui.nav.page {
                Page::Diagnostics(Diagnostic::Sensor(sensor)) => {
                    shot(&mut ui, &format!("diagnostics-{}", KEYS[sensor]))?;
                }
                Page::Diagnostics(Diagnostic::Screen) => {
                    shot(&mut ui, "diagnostics-screen")?;
                    gesture(&mut ui, 140, 540, 493, 351)?;
                    shot(&mut ui, "diagnostics-touch")?;
                }
                _ => return Err("invalid diagnostics navigation".into()),
            }
            gesture(&mut ui, 55, 55, 55, 55)?;
        }
        // The debug log rows below the sensors and the screen test.
        gesture(&mut ui, 300, 600, 300, 200)?;
        shot(&mut ui, "diagnostics-bottom")?;
        gesture(&mut ui, 55, 55, 55, 55)?;
        if ui.nav.page != Page::About || ui.nav.screen.prefs != prefs || ui.nav.scroll != scroll {
            return Err("diagnostics changed settings or menu position".into());
        }
        gesture(&mut ui, 55, 55, 55, 55)?;
        open_tile(&mut ui, Page::Reset(air_display::reset::View::Main))?;
        shot(&mut ui, "reset")?;
        gesture(&mut ui, 525, 660, 525, 660)?;
        if ui.nav.page != Page::Reset(air_display::reset::View::Confirm) {
            return Err("reset confirmation unreachable".into());
        }
        shot(&mut ui, "confirm")?;
        gesture(&mut ui, 195, 660, 195, 660)?;
        if ui.nav.page != Page::Reset(air_display::reset::View::Main)
            || ui.nav.reset_pending
            || ui.nav.screen.prefs.locale != locale
        {
            return Err("reset cancellation failed".into());
        }
        for (page, name) in [
            (Page::Sensors, "main"),
            (Page::DateTime(View::Main), "time"),
            (Page::Saver, "saver"),
            (Page::Legend, "legend"),
        ] {
            ui.nav.page = page;
            shot(&mut ui, name)?;
        }
        ui.nav.open_wifi();
        ui.nav.wifi.take_request();
        ui.nav.wifi_reply(Event::Networks(vec![
            Network {
                ssid: "Home Wi-Fi".into(),
                signal: 4,
                security: Security::Wpa2,
                ..Default::default()
            },
            Network {
                ssid: "Dacha".into(),
                signal: 1,
                saved: true,
                away: true,
                ..Default::default()
            },
        ]));
        shot(&mut ui, "wifi")?;
        use air_display::wifi_driver::{Association, Link, Observation};
        gesture(&mut ui, 320, 180, 320, 360)?;
        if !matches!(
            ui.nav.wifi.take_request(),
            Some(air_display::wifi::Command::Scan)
        ) {
            return Err("pull did not start a scan".into());
        }
        let ms = Duration::from_millis;
        ui.nav.tick_ui(ms(200));
        shot(&mut ui, "wifi-refresh")?;
        ui.nav.wifi_reply(Event::Networks(vec![Network {
            ssid: "Home Wi-Fi".into(),
            signal: 4,
            security: Security::Wpa2,
            saved: true,
            connected: true,
            no_address: true,
            level: Some(-51),
            ..Default::default()
        }]));
        ui.nav.tick_ui(ms(390));
        shot(&mut ui, "wifi-return")?;
        ui.nav.tick_ui(ms(500));
        shot(&mut ui, "wifi-no-ip")?;
        gesture(&mut ui, 300, 160, 300, 160)?;
        if ui.nav.page != Page::Wifi(air_display::wifi::View::Details) {
            return Err("network details unreachable".into());
        }
        shot(&mut ui, "wifi-no-ip-details")?;
        if !ui.nav.update_wifi_status(&Observation {
            link: Link::Online(Some(4)),
            association: Association::Connected("Home Wi-Fi".into()),
            address: Some([192, 168, 1, 20].into()),
        }) {
            return Err("lease not reflected in the dialog".into());
        }
        shot(&mut ui, "wifi-restored")?;
        ui.nav.update_wifi_status(&Observation {
            link: Link::Offline,
            association: Association::Disconnected,
            address: None,
        });
        shot(&mut ui, "wifi-lost")?;
        gesture(&mut ui, 55, 55, 55, 55)?;
        if ui.nav.wifi.take_request().is_some() {
            return Err("unexpected command during passive Wi-Fi updates".into());
        }
        gesture(&mut ui, 300, 260, 300, 260)?;
        if ui.nav.page != Page::Wifi(air_display::wifi::View::Name) {
            return Err("hidden network keyboard unreachable".into());
        }
        shot(&mut ui, "keyboard")?;
        if i == 0 {
            gesture(&mut ui, 160, 666, 160, 666)?;
            shot(&mut ui, "switched")?;
        } else if air_display::keyboard::Layout::for_locale(locale).has_accents() {
            gesture(&mut ui, 510, 666, 510, 666)?;
            shot(&mut ui, "accents")?;
        } else if locale == Locale::En {
            gesture(&mut ui, 60, 666, 60, 666)?;
            shot(&mut ui, "symbols")?;
        }
        ui.nav.close_wifi();
        ui.nav.screen.mode = Mode::Saver;
        ui.nav.screen.prefs.saver = 2;
        shot(&mut ui, "flip")?;
        ui.nav.screen.mode = Mode::Active;
        ui.nav.page = Page::Menu;
    }
    Ok(())
}

/// Walk both MQTT pages without accessing hardware, credentials or a broker.
pub fn mqtt(health: &serde_json::Value, dir: &Path) -> Result<()> {
    use air_display::{
        mqtt_panel::Status,
        mqtt_settings::{Field, View as Broker},
    };
    let mut ui = Egui::new()?;
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut shot = |ui: &mut Egui, page, name: &str| -> Result<()> {
        if ui.nav.page != page {
            return Err(format!("wrong MQTT page for {name}").into());
        }
        ui.render(&mut pixels)?;
        save(dir, name, &pixels)
    };
    let tap = |ui: &mut Egui, x, y| gesture(ui, x, y, x, y);
    gesture(&mut ui, 630, 360, 120, 360)?;
    tap(&mut ui, 555, 360)?;
    gesture(&mut ui, 300, 684, 300, 150)?;
    shot(&mut ui, Page::Menu, "menu")?;
    open_tile(&mut ui, Page::Web)?;
    shot(&mut ui, Page::Web, "web-off")?;
    tap(&mut ui, 600, 160)?;
    if !ui.nav.screen.prefs.web_enabled {
        return Err("web switch not reachable".into());
    }
    ui.nav.web.address = "http://192.168.1.20".into();
    ui.nav.web.initial = true;
    shot(&mut ui, Page::Web, "web-on")?;
    let (reply, rx) = std::sync::mpsc::channel();
    tap(&mut ui, 55, 55)?;
    ui.nav.open_web_approval(air_display::web::Approval {
        purpose: air_display::web::Purpose::Login,
        peer: "192.168.1.42".into(),
        until: Instant::now() + Duration::from_secs(45),
        reply,
    });
    shot(&mut ui, Page::Web, "web-approve")?;
    tap(&mut ui, 515, 660)?;
    if rx.try_recv() != Ok(true) {
        return Err("web approval not reachable".into());
    }
    tap(&mut ui, 600, 160)?;
    tap(&mut ui, 55, 55)?;
    open_tile(&mut ui, Page::PrivateCloud)?;
    if health["simulated"] == true {
        ui.nav.mqtt = Status::parse(health, true);
    } else {
        ui.nav.update_mqtt(health);
    }
    ui.nav.mqtt_refresh = false;
    shot(&mut ui, Page::PrivateCloud, "status")?;
    if matches!(
        ui.nav.mqtt,
        Status::Configured {
            connected: false,
            ..
        }
    ) {
        ui.nav
            .wifi_reconnect
            .observe(air_display::wifi_driver::Link::Offline);
        shot(&mut ui, Page::PrivateCloud, "wifi-offline")?;
        tap(&mut ui, 300, 260)?;
        if !ui.nav.wifi_reconnect.take_request() {
            return Err("Missing Wi-Fi recovery action".into());
        }
        shot(&mut ui, Page::PrivateCloud, "wifi-joining")?;
        ui.nav.wifi_reconnect.finish(
            Some(air_display::wifi::Event::Connected),
            std::time::Instant::now(),
        );
        shot(&mut ui, Page::PrivateCloud, "wifi-connected")?;
    }
    tap(&mut ui, 300, 470)?;
    ui.nav.load_broker_profile(Default::default());
    ui.nav.mqtt_refresh = false;
    shot(&mut ui, Page::Broker(Broker::Main), "settings")?;
    tap(&mut ui, 340, 260)?;
    shot(&mut ui, Page::Broker(Broker::Input(Field::Host)), "host")?;
    tap(&mut ui, 55, 55)?;
    tap(&mut ui, 340, 560)?;
    shot(&mut ui, Page::Broker(Broker::Auth), "auth")?;
    tap(&mut ui, 250, 260)?;
    shot(
        &mut ui,
        Page::Broker(Broker::Input(Field::Password)),
        "password",
    )?;
    tap(&mut ui, 55, 55)?;
    tap(&mut ui, 55, 55)?;
    tap(&mut ui, 600, 160)?;
    tap(&mut ui, 600, 660)?;
    tap(&mut ui, 600, 360)?;
    shot(&mut ui, Page::Broker(Broker::Format), "format")?;
    tap(&mut ui, 300, 260)?;
    shot(&mut ui, Page::Broker(Broker::Format), "qingping")?;
    tap(&mut ui, 55, 55)?;
    shot(&mut ui, Page::Broker(Broker::Main), "edited")?;
    tap(&mut ui, 660, 60)?;
    shot(&mut ui, Page::Broker(Broker::Confirm), "confirm")?;
    tap(&mut ui, 120, 660)?;
    tap(&mut ui, 55, 55)?;
    if ui.nav.page != Page::PrivateCloud {
        return Err("MQTT editor did not return to Private Cloud".into());
    }
    tap(&mut ui, 300, 570)?;
    ui.nav.mqtt_refresh = false;
    shot(&mut ui, Page::MqttInfo, "details")?;
    tap(&mut ui, 55, 55)?;
    tap(&mut ui, 55, 55)?;
    if ui.nav.page != Page::Menu {
        return Err("MQTT back failed".into());
    }
    println!("PASS MQTT touch navigation, cancel and status");
    Ok(())
}

/// Only fixture data, including the example MQTT identifier. No network or USB.
pub fn services(mut ui: Egui, dir: &Path) -> Result<()> {
    use air_display::{
        locale::Locale,
        location::{Selection, View},
        mqtt_panel::Status,
    };
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut count = 0;
    let mut shot = |ui: &mut Egui, title: &str, page: Page| -> Result<()> {
        let locale = ui.nav.screen.prefs.locale;
        ui.nav.page = page;
        ui.render(&mut pixels)?;
        count += 1;
        save(dir, &format!("{locale:?}-{title}"), &pixels)
    };
    for locale in Locale::ALL {
        if locale.chinese() && !ui.nav.cjk {
            continue;
        }
        ui.nav.screen.prefs.locale = locale;
        ui.nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
        ui.nav.mqtt = Status::Configured {
            id: "local_air_kitchen".into(),
            port: 1883,
            connected: true,
            format: mqtt_profile::Format::LocalAir,
            discovery: false,
        };
        shot(&mut ui, "Update", Page::Update)?;
        shot(&mut ui, "Location", Page::Location(View::Main))?;
        gesture(&mut ui, 330, 160, 330, 160)?;
        if ui.nav.page != Page::Location(View::List) {
            return Err("location picker missing".into());
        }
        shot(&mut ui, "Places", Page::Location(View::List))?;
        gesture(&mut ui, 330, 160, 330, 160)?;
        if ui.nav.page != Page::Location(View::Search) {
            return Err("location search missing".into());
        }
        shot(&mut ui, "Search", Page::Location(View::Search))?;
        gesture(&mut ui, 105, 315, 105, 315)?;
        gesture(&mut ui, 640, 660, 640, 660)?;
        if ui.nav.page != Page::Location(View::Search) {
            return Err("unexpected location for numeric query".into());
        }
        shot(&mut ui, "NoCities", Page::Location(View::Search))?;
        gesture(&mut ui, 665, 578, 665, 578)?;
        let (x, y) = match locale {
            Locale::Ru => (234, 490), // а
            Locale::Fr => (45, 402),  // a on AZERTY
            _ => (80, 490),
        };
        gesture(&mut ui, x, y, x, y)?;
        gesture(&mut ui, 640, 660, 640, 660)?;
        if ui.nav.page != Page::Location(View::Results) {
            return Err(format!("missing results for {locale:?}").into());
        }
        shot(&mut ui, "Results", Page::Location(View::Results))?;
        gesture(&mut ui, 60, 60, 60, 60)?;
        gesture(&mut ui, 60, 60, 60, 60)?;
        gesture(&mut ui, 60, 60, 60, 60)?;
        if ui.nav.page != Page::Location(View::Main)
            || ui.nav.screen.prefs.location.key() != Some("Europe/Moscow")
        {
            return Err("location search changed selection on back".into());
        }
    }
    // Keep the glyph atlas for existing reference frames independent of new error strings.
    for locale in Locale::ALL {
        if locale.chinese() && !ui.nav.cjk {
            continue;
        }
        ui.nav.screen.prefs.locale = locale;
        let mut health = serde_json::json!({"simulated":false,"mqtt_source":"profile",
            "mqtt_revision":0,"mqtt_profile_pending":true,"mqtt_profile_error":false,"mqtt":null});
        ui.nav.mqtt_refresh = false;
        ui.nav.update_mqtt(&health);
        shot(&mut ui, "MqttPending", Page::PrivateCloud)?;
        shot(&mut ui, "MqttPendingDetails", Page::MqttInfo)?;
        health["mqtt_profile_pending"] = false.into();
        health["mqtt_profile_error"] = true.into();
        ui.nav.update_mqtt(&health);
        shot(&mut ui, "MqttError", Page::PrivateCloud)?;
        shot(&mut ui, "MqttErrorDetails", Page::MqttInfo)?;
        health["mqtt_profile_error"] = false.into();
        ui.nav.update_mqtt(&health);
        if ui.nav.mqtt != Status::Disabled {
            return Err("MQTT did not recover to the disabled profile".into());
        }
    }
    println!("PASS settings previews {count} frames");
    Ok(())
}

/// Replay the first-run path with a simulated scan. Never start a Wi-Fi driver.
pub fn guide(mut ui: Egui, dir: &Path) -> Result<()> {
    use air_display::{
        locale::Locale,
        wifi::{Command, Event, Failure, Network, View},
    };
    fs::create_dir_all(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let tap = |ui: &mut Egui, x, y| gesture(ui, x, y, x, y);
    let mut shot = |ui: &mut Egui, name: &str| -> Result<()> {
        ui.render(&mut pixels)?;
        save(dir, name, &pixels)
    };
    for (i, locale) in Locale::ALL.into_iter().enumerate() {
        if locale.chinese() && !ui.nav.cjk {
            return Err("Source Han Sans unavailable".into());
        }
        ui.nav.begin_guide();
        tap(
            &mut ui,
            190 + (i % 2) as i32 * 340,
            160 + (i / 2) as i32 * 100,
        )?;
        if ui.nav.page != Page::Language || ui.nav.screen.prefs.locale != locale {
            return Err("first-run language not applied".into());
        }
        shot(&mut ui, &format!("language-{i}"))?;
        tap(&mut ui, 360, 660)?;
        if !matches!(ui.nav.wifi.take_request(), Some(Command::Scan)) {
            return Err("expected Wi-Fi scan".into());
        }
        if i == 0 {
            ui.nav.wifi_reply(Event::Error(Failure::Timeout));
            ui.nav.tick_ui(ui.nav.motion.now + Duration::from_secs(1));
            if !matches!(ui.nav.wifi.take_request(), Some(Command::Scan)) {
                return Err("expected Wi-Fi retry after timeout".into());
            }
            ui.nav.wifi_reply(Event::Error(Failure::Timeout));
            shot(&mut ui, "offline")?;
            tap(&mut ui, 60, 60)?;
            if ui.nav.page != Page::Language {
                return Err("cannot return to language".into());
            }
            tap(&mut ui, 360, 660)?;
            if !matches!(ui.nav.wifi.take_request(), Some(Command::Scan)) {
                return Err("expected new Wi-Fi scan".into());
            }
        }
        ui.nav.wifi_reply(Event::Networks(vec![Network {
            ssid: "Home Wi-Fi".into(),
            signal: 4,
            ..Default::default()
        }]));
        if ui.nav.page != Page::Wifi(View::List) {
            return Err("expected first-run Wi-Fi list".into());
        }
        shot(&mut ui, &format!("wifi-{i}"))?;
        tap(&mut ui, 360, 660)?;
        if ui.nav.page != Page::Location(air_display::location::View::Main) {
            return Err("expected first-run location".into());
        }
        shot(&mut ui, &format!("location-{i}"))?;
        tap(&mut ui, 360, 660)?;
        if ui.nav.page != Page::Sensors
            || ui.nav.wifi.take_request().is_some()
            || ui.nav.screen.prefs.locale != locale
        {
            return Err("offline first-run path failed".into());
        }
    }
    ui.nav.screen.prefs.locale = Locale::En;
    ui.nav.begin_guide();
    ui.nav.prefill_guide_city(
        "[location]\nis_auto=false\ncity_name_us=Moscow\ntimezone=Europe/Moscow",
    );
    tap(&mut ui, 360, 660)?;
    if !matches!(ui.nav.wifi.take_request(), Some(Command::Scan)) {
        return Err("expected Wi-Fi scan with saved settings".into());
    }
    ui.nav.wifi_reply(Event::Networks(vec![
        Network {
            ssid: "Guest".into(),
            signal: 2,
            ..Default::default()
        },
        Network {
            ssid: "Home Wi-Fi".into(),
            saved: true,
            connected: true,
            signal: 4,
            ..Default::default()
        },
    ]));
    shot(&mut ui, "wifi-saved")?;
    tap(&mut ui, 360, 660)?;
    shot(&mut ui, "location-saved")?;
    tap(&mut ui, 360, 660)?;
    if ui.nav.page != Page::Sensors || ui.nav.screen.prefs.location.key() != Some("Europe/Moscow") {
        return Err("first-run saved settings lost".into());
    }
    println!(
        "PASS first run in {} languages, offline skip, back and saved settings",
        Locale::ALL.len()
    );
    Ok(())
}

/// Check the package in `dir`, then open it as a user would: the Add-ons
/// tile, the list of packages and the package's settings with its first
/// switch flipped, in English and Russian. Problems are printed as JSON, so
/// an author or an agent can fix the package without reading the panel's
/// code.
pub fn package(dir: &Path, out: &Path) -> Result<()> {
    use air_display::{app::packages::Registry, locale::Locale};
    let mut ui = Egui::new()?;
    ui.set_packages(Registry::load([dir.to_owned()]));
    if let Some(failed) = ui.nav.packages.failed.first() {
        let errors: Vec<_> = failed
            .problems
            .iter()
            .map(|p| {
                serde_json::json!({
                    "code": p.code, "file": p.file, "path": p.path, "message": p.message
                })
            })
            .collect();
        println!("{}", serde_json::json!({ "ok": false, "errors": errors }));
        return Err(format!("{} problems in the package", errors.len()).into());
    }
    let defaults = ui.nav.packages.installed[0].values.clone();
    fs::create_dir_all(out)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut shot = |ui: &mut Egui, page, name: String| -> Result<()> {
        if ui.nav.page != page {
            return Err(format!("expected {page:?} for {name}, got {:?}", ui.nav.page).into());
        }
        // Let slides and the switch knob finish.
        ui.nav.tick_ui(ui.nav.motion.now + Duration::from_secs(1));
        ui.render(&mut pixels)?;
        save(out, &name, &pixels)
    };
    let tap = |ui: &mut Egui, at: egui::Pos2| {
        let (x, y) = (at.x as i32, at.y as i32);
        gesture(ui, x, y, x, y)
    };
    for (locale, suffix) in [(Locale::En, "en"), (Locale::Ru, "ru")] {
        ui.nav.screen.prefs.locale = locale;
        ui.nav.packages.installed[0].values = defaults.clone();
        // The quick panel with the package's buttons, then its first
        // switch pressed.
        ui.nav.page = Page::Quick;
        shot(&mut ui, Page::Quick, format!("quick-{suffix}"))?;
        let buttons = ui.nav.packages.quick_buttons();
        let switch = buttons
            .iter()
            .position(|&button| ui.nav.packages.quick_switch(button));
        if let (Some(centers), Some(switch)) = (ui.nav.quick_centers(), switch) {
            tap(&mut ui, centers[3 + switch])?;
            shot(&mut ui, Page::Quick, format!("quick-on-{suffix}"))?;
        }
        ui.nav.packages.installed[0].values = defaults.clone();
        // Each package screen in the home carousel, after the quick panel.
        for place in 0..ui.nav.packages.carousel_len() {
            ui.nav.page = Page::Carousel(place);
            shot(
                &mut ui,
                Page::Carousel(place),
                format!("carousel-{place}-{suffix}"),
            )?;
        }
        // Halfway from the quick panel to the first screen.
        if ui.nav.packages.carousel_len() > 0 {
            ui.nav.page = Page::Quick;
            ui.nav.motion.drag = Some(1.5);
            shot(&mut ui, Page::Quick, format!("carousel-swipe-{suffix}"))?;
            ui.nav.motion.drag = None;
        }
        ui.nav.page = Page::Menu;
        let (scroll, _) = air_display::nav::menu_tap(Page::Addons).ok_or("no Add-ons tile")?;
        ui.nav.scroll = scroll;
        shot(&mut ui, Page::Menu, format!("menu-{suffix}"))?;
        open_tile(&mut ui, Page::Addons)?;
        shot(&mut ui, Page::Addons, format!("addons-{suffix}"))?;
        // The home screens row comes first while the package has screens.
        let screens = ui.nav.packages.installed[0].package.screens.len();
        if screens > 0 {
            tap(&mut ui, air_display::settings::row(0).center())?;
            shot(&mut ui, Page::HomeScreens, format!("home-screens-{suffix}"))?;
            tap(&mut ui, egui::pos2(60., 60.))?;
        }
        let package_row = usize::from(screens > 0);
        tap(&mut ui, air_display::settings::row(package_row).center())?;
        shot(
            &mut ui,
            Page::PackageSettings(0),
            format!("settings-{suffix}"),
        )?;
        // Each screen, from its row above the settings.
        for screen in 0..screens.min(6) {
            tap(&mut ui, air_display::settings::row(screen).center())?;
            shot(
                &mut ui,
                Page::PackageScreen(0, screen as u8),
                format!("screen-{screen}-{suffix}"),
            )?;
            tap(&mut ui, egui::pos2(60., 60.))?;
        }
        // The settings rows follow the screens.
        let row = |index: usize| air_display::settings::row(screens + index);
        let fits = |index: &usize| screens + index < 6;
        // The switch of the first setting, if it is a toggle.
        let row0 = row(0);
        tap(&mut ui, egui::pos2(row0.right() - 60., row0.center().y))?;
        shot(
            &mut ui,
            Page::PackageSettings(0),
            format!("switched-{suffix}"),
        )?;
        // The first choice setting, if there is one: its options, then the
        // page with the second option picked.
        let choice = ui.nav.packages.installed[0]
            .package
            .settings
            .items
            .iter()
            .position(|s| matches!(s.kind, air_package::Kind::Choice { .. }));
        if let Some(index) = choice.filter(fits) {
            tap(&mut ui, row(index).center())?;
            shot(
                &mut ui,
                Page::PackageChoice(0, index as u8),
                format!("choice-{suffix}"),
            )?;
            tap(&mut ui, air_display::settings::row(1).center())?;
            shot(
                &mut ui,
                Page::PackageSettings(0),
                format!("chosen-{suffix}"),
            )?;
        }
        // The first number setting, if there is one, one step up.
        let number = ui.nav.packages.installed[0]
            .package
            .settings
            .items
            .iter()
            .position(|s| matches!(s.kind, air_package::Kind::Number { .. }));
        if let Some(index) = number.filter(fits) {
            tap(&mut ui, row(index).center())?;
            tap(&mut ui, egui::pos2(570., 330.))?;
            shot(
                &mut ui,
                Page::PackageNumber(0, index as u8),
                format!("number-{suffix}"),
            )?;
            tap(&mut ui, egui::pos2(60., 60.))?;
        }
        // The first text setting, if there is one, on the keyboard.
        let text = ui.nav.packages.installed[0]
            .package
            .settings
            .items
            .iter()
            .position(|s| matches!(s.kind, air_package::Kind::Text { .. }));
        if let Some(index) = text.filter(fits) {
            tap(&mut ui, row(index).center())?;
            shot(
                &mut ui,
                Page::PackageText(0, index as u8),
                format!("text-{suffix}"),
            )?;
            tap(&mut ui, egui::pos2(60., 60.))?;
        }
        // The first time setting, if there is one, on the time wheels.
        let time = ui.nav.packages.installed[0]
            .package
            .settings
            .items
            .iter()
            .position(|s| matches!(s.kind, air_package::Kind::Time { .. }));
        if let Some(index) = time.filter(fits) {
            tap(&mut ui, row(index).center())?;
            shot(
                &mut ui,
                Page::PackageTime(0, index as u8),
                format!("time-{suffix}"),
            )?;
            tap(&mut ui, egui::pos2(60., 60.))?;
        }
    }
    let manifest = &ui.nav.packages.installed[0].package.manifest;
    println!(
        "{}",
        serde_json::json!({ "ok": true, "id": manifest.id, "version": manifest.version.to_string() })
    );
    Ok(())
}
