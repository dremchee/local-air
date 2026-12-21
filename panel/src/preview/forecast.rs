//! Replay an offline sequence with the normal touch, navigation and renderer.
use super::*;

pub fn run(source: &Path, dir: &Path) -> Result<()> {
    let mut ui = Preview::new()?;
    let read = |ui: &mut Preview, name: &str| -> Result<()> {
        let file = fs::File::open(source.join(format!("{name}.json")))?;
        ui.app.observe(&serde_json::from_reader(file)?)?;
        Ok(())
    };
    read(&mut ui, "ready")?;
    fs::create_dir(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    gesture(&mut ui, 100, 450, 640, 450)?;
    for (state, name) in [
        ("ready", "home"),
        ("offline", "home-offline"),
        ("ready", "home-12h"),
    ] {
        read(&mut ui, state)?;
        ui.app.screen.prefs.clock.h24 = name != "home-12h";
        if ui.app.navigation.page != Page::Summary {
            return Err("home summary missing".into());
        }
        ui.render(&mut pixels)?;
        save(dir, name, &pixels)?;
    }
    ui.app.screen.prefs.clock.h24 = true;
    for (x, y) in [(360, 430), (155, 580)] {
        gesture(&mut ui, x, y, x, y)?;
        if ui.app.navigation.page != Page::Forecast {
            return Err("forecast not reached from home".into());
        }
        gesture(&mut ui, 60, 60, 60, 60)?;
        if ui.app.navigation.page != Page::Summary {
            return Err("lost summary after closing chart".into());
        }
    }
    gesture(&mut ui, 630, 360, 120, 360)?;
    if ui.app.navigation.page != Page::Sensors {
        return Err("failed to return to readings".into());
    }
    let mut shot = |ui: &mut Preview, name: &str| -> Result<()> {
        if ui.app.navigation.page != Page::Forecast {
            return Err(format!("forecast unavailable at {name}").into());
        }
        ui.render(&mut pixels)?;
        save(dir, name, &pixels)
    };
    let tap = |ui: &mut Preview, x, y| gesture(ui, x, y, x, y);
    gesture(&mut ui, 100, 450, 640, 450)?;
    for (name, x, y) in [("weather", 360, 430), ("aqi", 155, 580)] {
        tap(&mut ui, x, y)?;
        let mut positions = Vec::new();
        for (window, times) in [("24h", 6), ("15d", 3)] {
            if window == "15d" {
                tap(&mut ui, 520, 660)?;
            }
            let key = format!("{name}-{window}");
            shot(&mut ui, &key)?;
            for _ in 0..times {
                gesture(&mut ui, 610, 350, 110, 350)?;
            }
            if ui.app.navigation.scroll <= 0. {
                return Err(format!("failed to scroll {key}").into());
            }
            shot(&mut ui, &format!("{key}-end"))?;
            positions.push(ui.app.navigation.scroll);
        }
        for (x, expected) in [180, 520].into_iter().zip(positions) {
            tap(&mut ui, x, 660)?;
            if ui.app.navigation.scroll != expected {
                return Err(format!("lost {name} position after switching periods").into());
            }
        }
        if name == "aqi" {
            tap(&mut ui, 660, 60)?;
            shot(&mut ui, "aqi-about")?;
            tap(&mut ui, 60, 60)?;
            for state in ["offline", "error", "stale", "unsupported", "recovered"] {
                read(&mut ui, state)?;
                shot(&mut ui, state)?;
            }
        }
        tap(&mut ui, 60, 60)?;
        if ui.app.navigation.page != Page::Summary {
            return Err(format!("lost summary after closing {name}").into());
        }
    }
    ui.render(&mut pixels)?;
    save(dir, "home-recovered", &pixels)?;
    println!("PASS forecast preview, hourly, daily, AQI, errors and recovery");
    Ok(())
}

/// Exercise the same opt-in HTTP feed, navigation and software renderer as the station.
pub fn outdoor(city: &str, endpoint: &Path, dir: &Path) -> Result<()> {
    use air_display::outdoor::Service;
    use std::time::{SystemTime, UNIX_EPOCH};
    let mut ui = Preview::new()?;
    let mut feed = if endpoint.is_dir() {
        Service::load(endpoint, &mut ui.app)
    } else {
        Service::legacy(endpoint, &mut ui.app).ok_or("invalid LAN endpoint")?
    };
    ui.app.screen.prefs.location =
        serde_json::from_value(serde_json::Value::String(city.to_owned()))?;
    if ui.app.screen.prefs.location.key().is_none() {
        return Err("unknown city".into());
    }
    let start = Instant::now();
    loop {
        ui.app.sync_display_time(Some(
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64,
        ));
        feed.update(&mut ui.app, Instant::now());
        if ui.app.outdoor_ready() {
            break;
        }
        if start.elapsed() >= Duration::from_secs(22) {
            return Err("no current forecast for selected city".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    fs::create_dir(dir)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let current_only = ui.app.editors.weather.current().kind.current_only();
    gesture(&mut ui, 100, 450, 640, 450)?;
    if ui.app.navigation.page != Page::Summary {
        return Err("home summary missing".into());
    }
    ui.render(&mut pixels)?;
    save(dir, "home", &pixels)?;
    for (name, x, y) in [
        ("weather", 360, 430),
        ("weather-days", 490, 660),
        ("back", 60, 60),
        ("aqi", 156, 580),
        ("aqi-days", 490, 660),
        ("aqi-about", 665, 60),
    ] {
        if current_only && matches!(name, "weather-days" | "aqi-days" | "aqi-about") {
            continue;
        }
        gesture(&mut ui, x, y, x, y)?;
        let page = if name == "back" {
            Page::Summary
        } else {
            Page::Forecast
        };
        if ui.app.navigation.page != page {
            return Err(format!("cannot reach {name}").into());
        }
        if name != "back" {
            ui.render(&mut pixels)?;
            save(dir, name, &pixels)?;
        }
    }
    ui.app.screen.mode = Mode::Saver;
    ui.app.screen.seconds = ui
        .app
        .screen
        .prefs
        .clock
        .seconds_since_midnight(ui.app.screen.unix);
    for kind in 0..=2 {
        ui.app.screen.prefs.saver = kind;
        ui.render(&mut pixels)?;
        save(dir, &format!("saver-{kind}"), &pixels)?;
    }
    if current_only {
        ui.app.screen.mode = Mode::Active;
        ui.app.navigation.page = Page::Menu;
        ui.app.navigation.scroll = air_display::nav::MAX_SCROLL;
        ui.render(&mut pixels)?;
        save(dir, "menu", &pixels)?;
        gesture(&mut ui, 190, 296, 190, 296)?;
        if ui.app.navigation.page != Page::Location(air_display::location::View::Main) {
            return Err("location settings not reached".into());
        }
        ui.render(&mut pixels)?;
        save(dir, "location", &pixels)?;
        gesture(&mut ui, 360, 260, 360, 260)?;
        if ui.app.navigation.page != Page::Weather(air_display::settings::weather::View::Kind) {
            return Err("weather provider list not reached".into());
        }
        ui.render(&mut pixels)?;
        save(dir, "providers", &pixels)?;
        gesture(&mut ui, 360, 460, 360, 460)?;
        ui.render(&mut pixels)?;
        save(dir, "provider-city", &pixels)?;
        gesture(&mut ui, 60, 60, 60, 60)?;
        gesture(&mut ui, 360, 670, 360, 150)?;
        for step in 1..=60 {
            ui.app.tick_ui(Duration::from_millis(500 + step * 17));
        }
        ui.render(&mut pixels)?;
        save(dir, "providers-end", &pixels)?;
        gesture(&mut ui, 60, 60, 60, 60)?;
        gesture(&mut ui, 360, 160, 360, 160)?;
        ui.render(&mut pixels)?;
        save(dir, "cities", &pixels)?;
        gesture(&mut ui, 360, 160, 360, 160)?;
        if ui.app.navigation.page != Page::Location(air_display::location::View::Search) {
            return Err("shared city search not reached".into());
        }
        ui.render(&mut pixels)?;
        save(dir, "search", &pixels)?;
        // Type Рязань and keep the request local to the preview. The real network
        // worker is never polled between submitting and completing this lookup.
        for (x, y) in [
            (360, 490),
            (120, 578),
            (562, 402),
            (234, 490),
            (331, 402),
            (478, 578),
            (640, 666),
        ] {
            gesture(&mut ui, x, y, x, y)?;
        }
        let (ticket, _, _) = ui
            .app
            .editors
            .location
            .take_query()
            .ok_or("city search not pending")?;
        for (name, ms) in [("search-loading", 2000), ("search-turn", 2300)] {
            if !ui.app.tick_ui(Duration::from_millis(ms)) {
                return Err("city search indicator stopped".into());
            }
            ui.render(&mut pixels)?;
            save(dir, name, &pixels)?;
        }
        ui.app
            .editors
            .location
            .finish_query(ticket, Some(&serde_json::json!({"places":[]})));
        ui.render(&mut pixels)?;
        save(dir, "search-empty", &pixels)?;
    }
    let mut frames = if current_only { 17 } else { 10 };
    if ui.app.editors.weather.current().kind == air_display::weather_provider::Kind::OpenMeteoDirect
    {
        ui.app.screen.mode = Mode::Active;
        ui.app.open_weather();
        ui.render(&mut pixels)?;
        save(dir, "providers", &pixels)?;
        // Exercise the list feedback without a second request to a public provider.
        gesture(&mut ui, 360, 360, 360, 360)?;
        if ui.app.navigation.page != Page::Weather(air_display::settings::weather::View::Kind) {
            return Err("unexpected setup screen for a keyless provider".into());
        }
        let (ticket, _) = ui
            .app
            .editors
            .weather
            .take_check()
            .ok_or("no provider check")?;
        ui.render(&mut pixels)?;
        save(dir, "checking", &pixels)?;
        ui.app.editors.weather.checked(ticket, false);
        ui.render(&mut pixels)?;
        save(dir, "failed", &pixels)?;
        frames += 3;
    }
    println!("PASS outdoor forecast, {city}, {frames} frames");
    Ok(())
}
