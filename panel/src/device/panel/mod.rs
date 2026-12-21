//! Physical display for the supervised CGS1 trials and installed station.
use super::clock::StationTime;
use super::station_panel;
use crate::*;
use air_display::{
    app::live::{station_cycle, Live},
    app::App,
    screen::Mode,
    ui::{BootLogo, BOOT_DURATION},
    wifi::{Event as WifiEvent, Failure as WifiFailure},
    wifi_driver::{Link, Observation, WifiDriver},
};
mod background;
mod backlight;
mod display;
mod input;
mod samples;
mod trial;
use display::*;
pub use display::{inspect, scanout};
mod station_api;
pub use station_api::check_display;
use station_api::*;
mod station_poll;
mod trace;
mod wifi;
use drm::{
    buffer::{Buffer, DrmFourcc},
    control::{
        crtc,
        dumbbuffer::{DumbBuffer, DumbMapping},
        framebuffer, Device as ControlDevice,
    },
};
use serde_json::Value;
use wifi::*;

use std::{
    io::{Read, Write},
    net::TcpStream,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::fs::FileExt,
    },
    thread::sleep,
    time::Duration,
};

pub fn run(ids: &[String], dev: bool) -> Result<()> {
    if ids.len() != 6 || ids.iter().any(|s| s.parse::<u64>().is_err()) {
        return Err("invalid trial".into());
    }
    run_panel(ids, dev, None)
}

pub fn run_station(ids: &[String]) -> Result<()> {
    let session = station_panel::Session::station(ids)?;
    air_display::services::backup::recover_backup()?;
    air_display::wifi_driver::recover_session_settings()?;
    #[cfg(all(feature = "gpu-lcd", target_env = "gnu", target_arch = "arm"))]
    display::gpu::lcd::trial(&session);
    run_panel(&[], false, Some(&session))
}

fn boot_end(reason: &str, frames: u64, releases: u64, begin: Instant) {
    println!(
        "end reason={reason} frames={frames} releases={releases} elapsed_ms={}",
        begin.elapsed().as_millis()
    );
}

fn run_panel(ids: &[String], dev: bool, session: Option<&station_panel::Session>) -> Result<()> {
    let station = session;
    let full = dev || station.is_some();
    let begin = Instant::now();
    let wait = Duration::from_secs(if session.is_some() { 45 } else { 9 });
    let live = loop {
        let valid = if let Some(session) = session {
            if let Some(reason) = session.stop_reason()? {
                boot_end(reason, 0, 0, begin);
                return Ok(());
            }
            true
        } else {
            if Path::new("panel.stop").exists() {
                return Err("handoff timed out".into());
            }
            guard(ids).is_ok()
        };
        if begin.elapsed() > wait {
            return Err("handoff timed out".into());
        }
        if valid {
            let observed = Instant::now();
            if let Ok(s) = state() {
                if station_cycle(&s).is_some_and(|n| n != 0) {
                    break Live::new(s, observed);
                }
            }
        }
        sleep(Duration::from_millis(80));
    };
    let station_time = StationTime::from_state(&live.snapshot, Instant::now());
    if let Some(session) = session {
        if let Some(reason) = session.stop_reason()? {
            boot_end(reason, 0, 0, begin);
            return Ok(());
        }
    } else {
        guard(ids)?;
    }
    let mut storage = [None, None];
    let mut output = Panel::open(&mut storage, true)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut logo = BootLogo::new(&mut pixels)?;
    output.present(&pixels)?;
    output.present(&pixels)?;
    let boot_start = Instant::now();
    let mut ui = display::gpu::attach(&output, configured_ui()?)?;
    let mut lcd = air_display::ui::gpu::Lcd::default();
    let outdoor = station
        .map(|_| air_display::outdoor::Service::load(Path::new(device_paths::CONFIG), &mut ui.app));
    let link_status = WifiStatus::new(&mut ui);
    if station.is_some() {
        ui.app.maintenance.update = air_display::update::Checker::device();
        ui.app.maintenance.installation.detect();
        let config = Path::new(device_paths::CONFIG);
        ui.install_packages(
            &config.join(air_display::app::packages::ROOT),
            &config.join(air_display::app::packages::VALUES),
        );
    }
    let generation = std::env::var("AIR_DISPLAY_GENERATION")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let mut controls = if full {
        Some(backlight::Controls::open(&mut ui.app, station.is_some())?)
    } else {
        None
    };
    if let Some(session) = station {
        // Count initialization towards the first hold, but never skip the motion.
        let start = boot_start + boot_start.elapsed().saturating_sub(logo.next_frame());
        let mut check = Duration::ZERO;
        while start.elapsed() < BOOT_DURATION {
            // Keep the existing supervisor polling interval independent of frame rate.
            if start.elapsed() >= check {
                if let Some(reason) = session.stop_reason()? {
                    boot_end(reason, 0, 0, begin);
                    return Ok(());
                }
                check = start.elapsed() + Duration::from_millis(100);
            }
            if logo.advance(&mut pixels, start.elapsed())? {
                output.present(&pixels)?;
                if logo.next_frame() == BOOT_DURATION {
                    // GPU shutdown can restore either of the two DRM buffers.
                    output.present(&pixels)?;
                }
            }
            sleep(logo.next_frame().min(check).saturating_sub(start.elapsed()));
        }
    }
    drop(logo);
    // Touches on the logo must not activate controls on the next screen.
    let mut input = input::TouchInput::open()?;
    let mut next_frame = Instant::now();
    let mut preparation_frame = None;
    let report_dir = station.and_then(|_| std::env::current_dir().ok());
    let mut trace = report_dir.as_deref().and_then(trace::Trace::trial);
    let mut background = background::Background::new(outdoor, link_status);
    let start = Instant::now();
    let mut next = start + Duration::from_millis(400);
    let mut samples = samples::Samples::new(live, station_time, start)?;
    let mut trial = trial::Trial::new(station.is_some(), full, generation, begin, start);
    let mut boot_reason = "deadline";
    let mut next_heartbeat = start;
    let limit = Duration::from_secs(128);
    let mut wifi = PanelWifi {
        ids,
        station,
        driver: station.map(|_| WifiDriver::station()),
        visible: false,
        submitted: None,
        reconnecting: false,
        expired: false,
    };
    ui.app.connectivity.wifi.read_only = wifi.driver.as_ref().is_some_and(WifiDriver::read_only);
    while full || begin.elapsed() < limit {
        let frames = lcd.frames();
        if Path::new("panel.stop").exists() {
            boot_reason = "panel.stop";
            break;
        }
        let now = Instant::now();
        if now >= next {
            if let Some(session) = session {
                if let Some(reason) = session.stop_reason()? {
                    boot_reason = reason;
                    break;
                }
            } else if guard(ids).is_err() {
                break;
            }
            if let Some(c) = controls.as_mut().filter(|_| dev) {
                if Path::new("screen.check").is_file() && fs::remove_file("screen.check").is_ok() {
                    let report = if ui.app.touching()
                        || ui.app.screen.mode != air_display::screen::Mode::Active
                    {
                        "BUSY wake the screen and release your finger".to_owned()
                    } else {
                        c.verify().unwrap_or_else(|e| format!("FAILED {e}"))
                    };
                    fs::write("screen.result.tmp", report)?;
                    fs::rename("screen.result.tmp", "screen.result")?;
                }
            }
            // exec keeps the PID and start time checked by the independent monitor.
            // The host publishes a verified binary with an atomic rename.
            if dev
                && !ui.app.touching()
                && !wifi.busy()
                && ui.app.power == air_display::system::Power::Closed
                && Path::new("panel.reload").is_file()
                && !Path::new("dev.stop").exists()
            {
                use std::os::unix::process::CommandExt;
                if fs::rename("panel.reload", "air-display").is_ok() {
                    let err = std::process::Command::new("./air-display")
                        .arg("--dev-panel")
                        .args(ids)
                        .env(
                            "AIR_INITIAL_LIGHT",
                            controls.as_ref().unwrap().initial().to_string(),
                        )
                        .env("AIR_DISPLAY_GENERATION", (generation + 1).to_string())
                        .exec();
                    air_journal::report!("display reload failed: {err}");
                }
            }
            next = now + Duration::from_millis(400);
            samples.request();
        }
        if let Some(elapsed) = samples.receive(&ui, station.is_some())? {
            trial.poll_time(elapsed);
        }
        let touch = input.poll(&mut ui, lcd.held(), start, full)?;
        let mut redraw = touch.redraw;
        let sample = samples.apply(&mut ui, frames == 0 || touch.idle, station.is_some())?;
        redraw |= sample.clock_changed;
        redraw |= background.maintenance(
            &mut ui,
            controls.as_mut(),
            full,
            start,
            now,
            report_dir.as_deref(),
        );
        let update = Instant::now();
        if let Some(c) = &mut controls {
            redraw |= c.update(&mut ui, start, &samples.time)?;
        }
        if ui.app.maintenance.reset_recovery_required
            || air_display::services::backup::restore_requires_restart()
        {
            return Err("settings recovery required".into());
        }
        if sample.changed {
            // Compare the rendered clock and sensor colors after controls have
            // picked display time. Never skip a trial frame.
            redraw |= station.is_none() || frames == 0 || ui.sample_needs_frame();
        }
        let (environment_changed, link_frame, now) = background.environment(
            &mut ui,
            &mut wifi,
            controls.as_mut(),
            station.is_some(),
            start,
        )?;
        redraw |= environment_changed;
        redraw |= preparation_frame.is_some_and(|at| Instant::now() >= at);
        trial.controls_time(update.elapsed());
        let due = station.is_some() && controls.as_ref().is_some_and(|c| c.due(start.elapsed()));
        let animate = if !lcd.held() && (redraw || due || Instant::now() >= next_frame) {
            ui.app.tick_ui(start.elapsed()) || ui.saver_animating()
        } else {
            false
        };
        if !lcd.held() && (redraw || animate) {
            let before = Instant::now();
            if !lcd.draw(&mut ui, &mut pixels)? {
                next_heartbeat = Instant::now();
                preparation_frame = None;
                continue;
            }
            preparation_frame = ui.preparation_interval().map(|delay| before + delay);
            let render = before.elapsed();
            if let Some(session) = session {
                if frames == 0 {
                    if let Some(reason) = session.stop_reason()? {
                        boot_reason = reason;
                        break;
                    }
                }
            }
            if let Some(trace) = &mut trace {
                trace.record(&ui.app, start);
            }
            // Cap the continuous saver at 30 Hz. Short transitions are paced by DRM.
            next_frame = if ui.app.screen.mode == Mode::Saver && ui.app.screen.prefs.eyes {
                before + Duration::from_micros(33_333)
            } else {
                Instant::now()
            };
            let frames = lcd.frames();
            trial.frame(&ui, frames, before, render, animate, touch.new_touch);
            if frames == 1 {
                if let Some(station) = station {
                    if let Some(reason) = station.stop_reason()? {
                        boot_reason = reason;
                        break;
                    }
                    station_heartbeat(
                        &output,
                        &ui,
                        samples.cycle()?,
                        &mut lcd,
                        samples.display_polls,
                    )?;
                    next_heartbeat = Instant::now() + STATION_HEARTBEAT;
                    wifi.resume();
                }
                if dev {
                    guard(ids)?;
                    wifi.resume();
                }
            }
            trial.capture(&output, &ui, &mut pixels, frames, samples.snapshot())?;
        }
        if let Some(station) = station {
            if now >= next_heartbeat {
                if let Some(reason) = station.stop_reason()? {
                    boot_reason = reason;
                    break;
                }
                station_heartbeat(
                    &output,
                    &ui,
                    samples.cycle()?,
                    &mut lcd,
                    samples.display_polls,
                )?;
                next_heartbeat = Instant::now() + STATION_HEARTBEAT;
                // The supervisor clears the local receipt only on a fresh
                // supplicant. Also retry interrupted or late startup jobs
                // when the user has left the Wi-Fi page, even with LCD off.
                if !matches!(ui.app.navigation.page, Page::Wifi(_))
                    && wifi.driver.as_ref().is_some_and(WifiDriver::needs_resume)
                {
                    wifi.resume();
                }
            }
        }
        trial.settle(&ui, lcd.frames(), redraw, animate);
        trial.report(
            &output,
            &ui,
            &mut lcd,
            controls.as_ref(),
            &mut samples,
            &input,
        )?;
        if dev && !lcd.held() && touch.idle && !redraw && !animate && !ui.app.touching() {
            trial.check_scanout(&output, &ui, &mut pixels)?;
        }
        // Do not schedule animations or retry presentation. Keep the collector,
        // maintenance API and explicit stop requests live.
        if lcd.held() {
            sleep(Duration::from_millis(50));
            continue;
        }
        // A saver transition can begin inside render(). Never sleep through
        // its first frame, even when tick_ui had no previous motion.
        let moving =
            station.is_some() && (ui.saver_animating() || ui.app.navigation.motion.animating());
        if moving || (animate || ui.app.touching()) && (redraw || animate) {
            let remaining = next_frame.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                sleep(remaining);
            }
        } else if let Some(c) = controls.as_ref().filter(|_| station.is_some()) {
            // Evdev wakes the same thread for either input. Check panel.stop
            // and the collector at least once per existing 400 ms interval.
            let mut deadline = next.min(next_heartbeat);
            if ui.app.installation_visible() {
                deadline = deadline.min(Instant::now() + Duration::from_millis(100));
            }
            if let Some(blink) = ui.app.next_caret_blink() {
                deadline = deadline.min(start + blink);
            }
            if let Some(expiry) = samples.deadline() {
                deadline = deadline.min(expiry);
            }
            if let Some(frame) = preparation_frame {
                deadline = deadline.min(frame);
            }
            if let Some(frame) = link_frame {
                deadline = deadline.min(frame);
            }
            if let Some(t) = input.settle_deadline(samples.pending(), ui.app.touching()) {
                deadline = deadline.min(t);
            }
            if let Some(mqtt) = background.mqtt_deadline() {
                deadline = deadline.min(mqtt);
            }
            if ui.history_loading && !ui.app.touching() {
                deadline = deadline.min(Instant::now() + Duration::from_millis(16));
            }
            if background.mqtt_busy()
                || samples.busy()
                || ui.app.connectivity.mqtt.report.busy()
                || (matches!(ui.app.navigation.page, Page::Wifi(_)) && wifi.busy())
                || (ui.app.navigation.page == Page::Update
                    && ui.app.maintenance.update.state() == air_display::update::State::Checking)
            {
                deadline = deadline.min(Instant::now() + Duration::from_millis(30));
            }
            c.wait_input(&input.raw, background.wake(), start, deadline)?;
        } else {
            sleep(Duration::from_millis(if ui.app.touching() { 2 } else { 8 }));
        }
    }
    let frames = lcd.frames();
    background.join_link();
    drop(samples);
    wifi.stop()?;
    if session.is_some() {
        // Restore the startup scanout while its DRM buffers are still alive.
        drop(ui);
        drop(output);
        let actions = input.releases;
        drop(input);
        boot_end(boot_reason, frames, actions, begin);
        return Ok(());
    }
    trial.end(frames, input.releases)
}

const STATION_HEARTBEAT: Duration = Duration::from_secs(5);

// Count the last fresh worker poll accepted by the event loop. This sequence
// survives a panel restart and still advances during continuous swipes. The
// on-screen sample may briefly lag until the gesture settles.
fn station_heartbeat(
    output: &Panel<'_>,
    ui: &Egui,
    cycle: u64,
    lcd: &mut air_display::ui::gpu::Lcd,
    sample: u64,
) -> Result<()> {
    let nav = &ui.app;
    let frames = lcd.frames();
    let fb = lcd.framebuffer(|| output.verify_scanout())?;
    let held = u8::from(lcd.held());
    let light = ui
        .eyes_light_status()
        .map_or_else(String::new, |(base, focus, winks)| {
            format!(" eyes_base={base} eyes_focus={focus} eyes_winks={winks}")
        });
    let health = format!(
        "cycle={cycle} sample={sample} frames={frames} page={:?} mode={:?} fb={fb} renderer=mali held={held}{light}\n",
        nav.navigation.page, nav.screen.mode
    );
    fs::write("panel.next", health)?;
    fs::rename("panel.next", "panel.health")?;
    writeln!(io::stdout().lock(), "panel_heartbeat {cycle}")?;
    Ok(())
}
