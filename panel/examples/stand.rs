//! ARM virtual LCD. Only raw 720x720 BGRA frames go to stdout.
use air_display::input::geometry::point;
use air_display::{
    app::{
        history_loader::Loader,
        live::{Live, StationState, Status},
    },
    history::Window,
    nav::Page,
    screen::Mode,
    touch::Pointer,
    Preview, Result, Sensor, SIDE,
};
use serde_json::Value;
use std::{
    io::{self, BufRead, Write},
    sync::mpsc::{self, TryRecvError},
    thread,
    time::{Duration, Instant},
};

fn get(path: &str) -> Result<Value> {
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .new_agent();
    let mut response = agent.get(format!("http://127.0.0.1:8787/{path}")).call()?;
    Ok(serde_json::from_slice(
        &response
            .body_mut()
            .with_config()
            .limit(256 * 1024)
            .read_to_vec()?,
    )?)
}

fn state() -> Result<StationState> {
    let v = StationState::decode(&get("v1/state")?)?;
    if !v.simulated()
        || !Sensor::ALL
            .iter()
            .all(|&sensor| v.sensors.get(sensor).status.is_some())
    {
        return Err("expected simulated CGS1 sensors".into());
    }
    Ok(v)
}

fn apply(ui: &mut Preview, v: &StationState, now: Duration) {
    ui.app.observe_state(v);
    let charging = v.charging;
    ui.app
        .update_supply(if charging { "Charging" } else { "Discharging" });
    ui.app.screen.prefs.pm25.enabled = v.sensors.pm25.status != Some(Status::Disabled);
    ui.app
        .screen
        .tick(now, (ui.app.screen.unix % 86400) as u32, charging);
}

fn input(ui: &mut Preview, line: &str, now: Duration) -> Result<()> {
    let nav = &mut ui.app;
    let mut parts = line.split_whitespace();
    let event = match parts.next() {
        Some(action @ ("down" | "move" | "up")) => {
            let mut coord =
                || -> Result<f32> { Ok(parts.next().ok_or("missing coordinate")?.parse()?) };
            let (x, y) = (coord()?, coord()?);
            if action == "move" {
                Pointer::Move(point(x, y))
            } else {
                Pointer::button(x, y, action == "down")
            }
        }
        Some("cancel") => Pointer::Cancel,
        Some("home" | "flip") => {
            nav.input_at(Pointer::Cancel, now);
            nav.screen.wake(now);
            nav.navigation.motion.cancel();
            nav.navigation.page = Page::Sensors;
            nav.navigation.scroll = 0.;
            if line == "flip" {
                nav.screen.prefs.saver = 2;
                nav.screen.mode = Mode::Saver;
            }
            return Ok(());
        }
        _ => return Err("invalid LCD input".into()),
    };
    nav.input_at(event, now);
    Ok(())
}

fn main() -> Result<()> {
    let mut ui = Preview::new()?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let start = Instant::now();
    let mut live = Live::new(state()?, start);
    live.apply(Instant::now(), true);
    apply(&mut ui, &live.snapshot, start.elapsed());
    if std::env::args().nth(1).as_deref() == Some("--check") {
        let first = &live.snapshot;
        ui.render(&mut pixels)?;
        assert!(pixels.iter().any(|p| p[0] != 0));
        for line in ["down 620 350", "move 100 350", "up 100 350"] {
            input(&mut ui, line, start.elapsed())?;
        }
        ui.app.tick_ui(start.elapsed() + Duration::from_secs(1));
        ui.render(&mut pixels)?;
        assert_eq!(ui.app.navigation.page, Page::Quick);
        input(&mut ui, "home", start.elapsed())?;
        for window in [Window::Day, Window::Month] {
            ui.app.open_history(window);
            ui.app.set_history(&get(&ui.app.history_path(window))?)?;
            assert!(ui.app.history_request().is_none());
            ui.render(&mut pixels)?;
        }
        input(&mut ui, "flip", start.elapsed())?;
        ui.render(&mut pixels)?;
        let next = state()?;
        assert!(next.now_ms > first.now_ms);
        eprintln!(
            "PASS {} · sensors, LCD, touch, 24h/30d and flip clock",
            serde_json::json!(first.scenario)
        );
        return Ok(());
    }

    let (keys, events) = mpsc::sync_channel(128);
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(|line| line.ok()) {
            if keys.send((line, start.elapsed())).is_err() {
                break;
            }
        }
    });
    let (updates, readings) = mpsc::sync_channel(1);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(400));
        let observed = Instant::now();
        if updates
            .send((state().map_err(|e| e.to_string()), observed))
            .is_err()
        {
            break;
        }
    });
    let mut history = Loader::default();
    let mut dirty = true;
    let mut preparation = None;
    let mut out = io::stdout().lock();
    loop {
        let tick = Instant::now();
        loop {
            match events.try_recv() {
                Ok((line, timestamp)) => {
                    input(&mut ui, &line, timestamp)?;
                    dirty = true;
                }
                Err(TryRecvError::Disconnected) => return Ok(()),
                Err(TryRecvError::Empty) => break,
            }
        }
        if let Ok((packet, observed)) = readings.try_recv() {
            let packet = packet?;
            let countdown = ui.app.countdown_changed_state(&packet);
            let minute = u64::try_from(packet.now_ms).unwrap_or_default() / 60_000;
            let clock_tick = minute
                != u64::try_from(live.snapshot.now_ms).unwrap_or_default() / 60_000
                || (ui.app.screen.mode == Mode::Saver && ui.app.screen.prefs.saver == 0);
            live.receive(packet, observed, countdown || clock_tick);
        }
        let settled = !ui.app.navigation.page.is_home()
            || !(ui.app.touching() || ui.app.navigation.motion.animating());
        if live.apply(tick, settled) {
            apply(&mut ui, &live.snapshot, start.elapsed());
            dirty = true;
        }
        dirty |= preparation.is_some_and(|at| tick >= at);
        dirty |= ui.app.tick_ui(start.elapsed()) || ui.egui.saver_animating(&ui.app);
        dirty |= history.poll(&mut ui.app, tick, get);
        if dirty {
            ui.render(&mut pixels)?;
            preparation = ui
                .egui
                .preparation_interval(&ui.app)
                .map(|delay| tick + delay);
            out.write_all(pixels.as_flattened())?;
            out.flush()?;
            dirty = false;
        }
        thread::sleep(Duration::from_micros(16667).saturating_sub(tick.elapsed()));
    }
}
