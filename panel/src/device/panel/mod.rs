//! Physical display for the supervised CGS1 trials and installed station.
use super::clock::StationTime;
use super::station_panel;
use crate::*;
use air_display::{
    app::App,
    screen::Mode,
    ui::BootLogo,
    wifi::{Event as WifiEvent, Failure as WifiFailure},
    wifi_driver::{Link, Observation, WifiDriver},
};
mod background;
mod backlight;
mod boot;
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
mod supervisor;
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
    ops::ControlFlow,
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

fn run_panel(ids: &[String], dev: bool, session: Option<&station_panel::Session>) -> Result<()> {
    let station = session;
    let full = dev || station.is_some();
    let begin = Instant::now();
    let live = match boot::wait_for_station(ids, session, begin)? {
        ControlFlow::Continue(live) => live,
        ControlFlow::Break(reason) => {
            boot::end(reason, 0, 0, begin);
            return Ok(());
        }
    };
    let station_time = StationTime::from_state(&live.snapshot, Instant::now());
    if let Some(session) = session {
        if let Some(reason) = session.stop_reason()? {
            boot::end(reason, 0, 0, begin);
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
    if let Some(session) = session {
        if let Some(reason) =
            boot::animate(session, &mut output, &mut logo, &mut pixels, boot_start)?
        {
            boot::end(reason, 0, 0, begin);
            return Ok(());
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
    let mut supervisor = supervisor::Supervisor::new(ids, session, dev, generation, start);
    let mut samples = samples::Samples::new(live, station_time, start)?;
    let mut trial = trial::Trial::new(station.is_some(), full, generation, begin, start);
    let mut boot_reason = "deadline";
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
        let now = match supervisor.poll(&ui, &wifi, controls.as_mut(), &mut samples)? {
            ControlFlow::Continue(now) => now,
            ControlFlow::Break(reason) => {
                boot_reason = reason;
                break;
            }
        };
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
                supervisor.retry_heartbeat();
                preparation_frame = None;
                continue;
            }
            preparation_frame = ui.preparation_interval().map(|delay| before + delay);
            let render = before.elapsed();
            if let Some(reason) = supervisor.first_draw_stop(frames)? {
                boot_reason = reason;
                break;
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
            if let Some(reason) =
                supervisor.first_frame(&output, &ui, &mut lcd, &samples, &mut wifi)?
            {
                boot_reason = reason;
                break;
            }
            trial.capture(&output, &ui, &mut pixels, frames, samples.snapshot())?;
        }
        if let Some(reason) =
            supervisor.heartbeat(now, &output, &ui, &mut lcd, &samples, &mut wifi)?
        {
            boot_reason = reason;
            break;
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
            let mut deadline = supervisor.deadline();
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
        boot::end(boot_reason, frames, actions, begin);
        return Ok(());
    }
    trial.end(frames, input.releases)
}
