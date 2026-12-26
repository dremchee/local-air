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
mod frame;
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
mod system;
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
    air_display::services::reclaim_interrupted_updates();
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
    let (mut app, ui) = configured_ui()?;
    let mut ui = display::gpu::attach(&output, ui)?;
    let mut lcd = air_display::ui::gpu::Lcd::default();
    let outdoor = station
        .map(|_| air_display::outdoor::Service::load(Path::new(device_paths::CONFIG), &mut app));
    let link_status = WifiStatus::new(&mut app);
    if station.is_some() {
        app.maintenance.update = air_display::update::Checker::device();
        app.maintenance.installation.detect();
    }
    let generation = if DEV_TOOLS {
        std::env::var("AIR_DISPLAY_GENERATION")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0)
    } else {
        0
    };
    let mut system = if full {
        Some(system::System::open(&mut app, station.is_some())?)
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
    let mut frame_clock = frame::FrameClock::new();
    let report_dir = station.and_then(|_| std::env::current_dir().ok());
    let mut trace = report_dir
        .as_deref()
        .filter(|_| DEV_TOOLS)
        .and_then(trace::Trace::trial);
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
    app.connectivity.wifi.read_only = wifi.driver.as_ref().is_some_and(WifiDriver::read_only);
    let mut addon = station.map(|_| {
        air_display::services::addon::Installed::new(Path::new(device_paths::CONFIG).join("addons"))
    });
    let mut addon_history = air_display::services::addon::History::default();
    while full || begin.elapsed() < limit {
        let frames = lcd.frames();
        let now = match supervisor.poll(&app, &wifi, system.as_mut(), &mut samples)? {
            ControlFlow::Continue(now) => now,
            ControlFlow::Break(reason) => {
                boot_reason = reason;
                break;
            }
        };
        if let Some(elapsed) = samples.receive(&app, station.is_some())? {
            trial.poll_time(elapsed);
        }
        let touch = input.poll(&mut app, lcd.held(), start, full)?;
        let mut redraw = touch.redraw;
        let sample = samples.apply(&mut app, frames == 0 || touch.idle, station.is_some());
        redraw |= sample.clock_changed;
        redraw |= background.maintenance(
            &mut app,
            system.as_mut(),
            full,
            start,
            now,
            report_dir.as_deref(),
        );
        let update = DEV_TOOLS.then(Instant::now);
        if let Some(system) = &mut system {
            redraw |= system.update(&mut app, &mut ui, start, &samples.time)?;
        }
        if app.maintenance.reset_recovery_required
            || air_display::services::backup::restore_requires_restart()
        {
            return Err("settings recovery required".into());
        }
        if sample.changed {
            // Compare the rendered clock and sensor colors after controls have
            // picked display time. Never skip a trial frame.
            redraw |= station.is_none() || frames == 0 || ui.sample_needs_frame(&app);
        }
        let (environment_changed, link_frame, now) = background.environment(
            &mut app,
            &mut wifi,
            system.as_mut(),
            station.is_some(),
            start,
        )?;
        redraw |= environment_changed;
        if let Some(addon) = &mut addon {
            addon_history.poll(&mut app, get);
            redraw |= addon.pump(&mut app);
        }
        redraw |= frame_clock.preparation_due();
        if let Some(update) = update {
            trial.controls_time(update.elapsed());
        }
        let due = station.is_some() && system.as_ref().is_some_and(|s| s.due(start.elapsed()));
        let animate = frame_clock.animate(&mut app, &ui, &lcd, start, due, redraw);
        if !lcd.held() && (redraw || animate) {
            let Some(frame) = frame_clock.draw(&mut lcd, &mut app, &mut ui, &mut pixels)? else {
                supervisor.retry_heartbeat();
                continue;
            };
            if let Some(reason) = supervisor.first_draw_stop(frames)? {
                boot_reason = reason;
                break;
            }
            if DEV_TOOLS {
                if let Some(trace) = &mut trace {
                    trace.record(&app, start);
                }
            }
            frame_clock.pace(&app, frame.started);
            if DEV_TOOLS {
                trial.frame(
                    &app,
                    lcd.frames(),
                    frame.started,
                    frame.elapsed,
                    animate,
                    touch.new_touch,
                );
            }
            if let Some(reason) =
                supervisor.first_frame(&output, &app, &ui, &mut lcd, &samples, &mut wifi)?
            {
                boot_reason = reason;
                break;
            }
            if DEV_TOOLS {
                trial.capture(&output, &app, &mut pixels, lcd.frames(), samples.snapshot())?;
            }
        }
        if let Some(reason) =
            supervisor.heartbeat(now, &output, &app, &ui, &mut lcd, &samples, &mut wifi)?
        {
            boot_reason = reason;
            break;
        }
        if supervisor.restart_display(&app, &wifi, &lcd, start) {
            boot_reason = "display-restart";
            break;
        }
        if DEV_TOOLS {
            trial.settle(&app, lcd.frames(), redraw, animate);
            trial.report(
                &output,
                &app,
                &mut lcd,
                system.as_ref(),
                &mut samples,
                &input,
            )?;
            if dev && !lcd.held() && touch.idle && !redraw && !animate && !app.touching() {
                trial.check_scanout(&output, &app, &mut pixels)?;
            }
        }
        if frame_clock.wait_while_active(&app, &ui, &lcd, station.is_some(), redraw, animate) {
            continue;
        }
        if let Some(s) = system.as_ref().filter(|_| station.is_some()) {
            // Evdev wakes the same thread for either input. Check panel.stop
            // and the collector at least once per existing 400 ms interval.
            let deadline = frame_clock.idle_deadline(
                addon
                    .as_ref()
                    .and_then(|addon| addon.deadline())
                    .map_or(supervisor.deadline(), |at| at.min(supervisor.deadline())),
                &app,
                start,
                [
                    samples.deadline(),
                    link_frame,
                    input.settle_deadline(samples.pending(), app.touching()),
                    background.mqtt_deadline(),
                ],
                samples.busy() || background.work_pending(&app, &wifi),
            );
            s.wait_input(&input.raw, background.wake(), start, deadline)?;
        } else {
            sleep(Duration::from_millis(if app.touching() { 2 } else { 8 }));
        }
    }
    let frames = lcd.frames();
    background.join_link();
    drop(samples);
    wifi.stop()?;
    if session.is_some() {
        // Restore the startup scanout while its DRM buffers are still alive.
        output.clear();
        drop(ui);
        drop(output);
        let actions = input.releases;
        drop(input);
        boot::end(boot_reason, frames, actions, begin);
        return Ok(());
    }
    if DEV_TOOLS {
        trial.end(frames, input.releases)?;
    }
    Ok(())
}
