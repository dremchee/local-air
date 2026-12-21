//! Physical display for the supervised CGS1 trials and installed station.
use super::clock::StationTime;
use super::station_panel;
use crate::*;
use air_display::{
    app::{
        history_loader::Loader,
        live::{station_cycle, Live},
    },
    nav::Navigation,
    screen::Mode,
    ui::{BootLogo, BOOT_DURATION},
    wifi::{Event as WifiEvent, Failure as WifiFailure},
    wifi_driver::{Link, Observation, WifiDriver},
};
mod backlight;
mod display;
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

fn metrics() -> Result<String> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    let fields: Vec<_> = stat.split_whitespace().collect();
    let ticks = fields[13].parse::<u64>()? + fields[14].parse::<u64>()?;
    let status = fs::read_to_string("/proc/self/status")?;
    let peak = status
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("?");
    Ok(format!("ticks={ticks} peak_kib={peak}"))
}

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
    let mut live = loop {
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
    let mut station_time = StationTime::from_state(&live.snapshot, Instant::now());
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
    let mut outdoor = station
        .map(|_| air_display::outdoor::Service::load(Path::new(device_paths::CONFIG), &mut ui.nav));
    let mut link = Link::from_kernel();
    ui.set_link(link, Duration::ZERO);
    let mut link_job: Option<std::thread::JoinHandle<Observation>> = None;
    let mut sampled_for_list = false;
    let mut link_next = Instant::now();
    let mut link_since = link_next;
    if station.is_some() {
        ui.nav.update = air_display::update::Checker::device();
        ui.nav.installation.detect();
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
        Some(backlight::Controls::open(&mut ui.nav, station.is_some())?)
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
    let mut raw = touch::input()?;
    let mut touch = touch::Touch::default();
    let mut readbacks = 0;
    let mut checked_view = None;
    let mut last_check = begin;
    let mut last_interaction = None;
    let mut previous_continuous = false;
    let mut max_state_us = 0;
    let mut max_render_us = 0;
    let mut max_update_us = 0;
    let mut actions = 0;
    let mut ready = false;
    let mut dirty = true;
    let mut next_frame = Instant::now();
    let mut preparation_frame = None;
    let mut motion_frames = 0u32;
    let mut motion_us = 0u128;
    let mut render_us = 0u128;
    let mut last_motion: Option<Instant> = None;
    let mut intervals = Vec::<u128>::with_capacity(128);
    let report_dir = station.and_then(|_| std::env::current_dir().ok());
    let mut trace = report_dir.as_deref().and_then(trace::Trace::trial);
    let mut history = Loader::default();
    let mut web = air_display::web::Service::default();
    let mut channel = air_display::services::online::Channel::default();
    let mut mqtt_query: Option<std::thread::JoinHandle<Value>> = None;
    let mut mqtt_next = Instant::now();
    let mut last_input = Duration::ZERO;
    let start = Instant::now();
    let mut next = start + Duration::from_millis(400);
    // The input/render thread only schedules requests and applies replies.
    let mut station_poll =
        station_poll::StationPoll::new(|| state().map_err(|e| e.to_string()), start)?;
    let mut boot_reason = "deadline";
    let mut display_polls = 0;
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
    ui.nav.wifi.read_only = wifi.driver.as_ref().is_some_and(WifiDriver::read_only);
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
                    let report = if ui.nav.touching()
                        || ui.nav.screen.mode != air_display::screen::Mode::Active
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
                && !ui.nav.touching()
                && !wifi.busy()
                && ui.nav.power == air_display::system::Power::Closed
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
            station_poll.start();
        }
        if let Some(reply) = station_poll.take() {
            max_state_us = max_state_us.max(reply.elapsed.as_micros());
            match reply.state {
                Ok(s) => {
                    let received = reply.started + reply.elapsed;
                    station_time = StationTime::from_state(&s, received);
                    let countdown = station.is_some() && ui.countdown_changed(&s);
                    dirty |= live.receive(s, reply.started, countdown);
                }
                // The installed panel keeps its last sample, which expires on
                // screen, and keeps asking. Its heartbeat cycle stops advancing,
                // so the supervisor still replaces a panel that never recovers.
                Err(_) if station.is_some() || !station_poll.outage(Instant::now()) => (),
                // Boot and USB trials fail closed for their guards.
                Err(e) => {
                    if let Some(session) = session {
                        if let Some(reason) = session.stop_reason()? {
                            boot_reason = reason;
                            break;
                        }
                    }
                    return Err(e.into());
                }
            }
        }
        let mut redraw = false;
        let mut new_touch = false;
        match raw.fetch_events() {
            Ok(events) => {
                for e in events {
                    if lcd.held() {
                        continue;
                    }
                    if let Some(event) = touch.frame(e.event_type().0, e.code(), e.value()) {
                        new_touch |= matches!(event.primary, Some(Pointer::Down(_)));
                        // An entire flick can arrive in one read. Keep kernel inter-event
                        // intervals while scheduling animations on the monotonic timeline.
                        let timing = e.timestamp().elapsed().unwrap_or_default();
                        let age = if timing <= Duration::from_millis(500) {
                            timing
                        } else {
                            Duration::ZERO
                        };
                        last_input = last_input.max(start.elapsed().saturating_sub(age));
                        redraw |= ui.nav.touch_at(event, last_input);
                        if matches!(event.primary, Some(Pointer::Up(_))) {
                            actions += 1;
                            if !full {
                                println!(
                                    "touch={actions} selected={} page={:?}",
                                    KEYS[ui.nav.selected], ui.nav.page
                                );
                            }
                        }
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
            Err(e) => return Err(e.into()),
        }
        // A sample may arrive during a swipe. Keep polling and publishing
        // health, but coalesce raster updates until the page has settled.
        if !lcd.held() && (ui.nav.touching() || ui.nav.motion.animating() || new_touch) {
            last_interaction = Some(Instant::now());
        }
        let idle = last_interaction.is_none_or(|t| t.elapsed() >= SETTLE);
        // Expiration and loss/recovery of a channel bypass gesture settling,
        // without incrementing the worker's poll sequence or extending last_ok.
        let sample_updated = live.apply(
            Instant::now(),
            frames == 0 || idle || !ui.nav.page.is_home(),
        );
        let snapshot = &live.snapshot;
        if sample_updated {
            let clock_unavailable = ui.nav.screen.clock_unavailable;
            ui.update(snapshot)?;
            redraw |= clock_unavailable != ui.nav.screen.clock_unavailable;
            display_polls = station_cycle(snapshot).unwrap_or(0);
            ui.battery = fs::read_to_string("/sys/class/power_supply/battery/capacity")
                .ok()
                .and_then(|raw| crate::device::battery::capacity(&raw));
            if session.is_none() {
                ui.set_link(Link::from_kernel(), Duration::ZERO);
            }
        }
        if full {
            let dir = Path::new(mqtt_profile::DIR);
            redraw |= ui.nav.broker_io(dir);
            channel.poll(dir, now);
            redraw |= ui.nav.poll_firmware(dir, now);
            redraw |= ui.nav.poll_installation(start.elapsed(), get);
            if let Some(c) = &mut controls {
                redraw |= web.poll(&mut ui, dir, mqtt_status, get, |nav| {
                    c.web_save(nav, start.elapsed())
                });
            }
            redraw |= ui.reload_packages();
            if ui.nav.page == Page::Update {
                redraw |= ui.nav.update.poll();
            }
        }
        let mqtt_visible = matches!(
            ui.nav.page,
            Page::PrivateCloud | Page::MqttInfo | Page::Broker(_)
        ) && ui.nav.screen.mode == Mode::Active;
        if let Some(dir) = &report_dir {
            redraw |= ui.nav.mqtt_report.poll(dir, now);
        }
        if mqtt_query.as_ref().is_some_and(|job| job.is_finished()) {
            let status = mqtt_query.take().unwrap().join().unwrap_or_default();
            if mqtt_visible {
                redraw |= ui.nav.update_mqtt(&status);
                ui.nav.mqtt_refresh = false;
            }
        }
        if mqtt_visible && mqtt_query.is_none() && (ui.nav.mqtt_refresh || now >= mqtt_next) {
            mqtt_query = std::thread::Builder::new()
                .name("mqtt-health".into())
                .spawn(mqtt_status)
                .ok();
            mqtt_next = now + Duration::from_secs(2);
            if mqtt_query.is_none() {
                ui.nav.update_mqtt(&Value::Null);
                ui.nav.mqtt_refresh = false;
                redraw = true;
            }
        }
        let update = Instant::now();
        if let Some(c) = &mut controls {
            redraw |= c.update(&mut ui, start, &station_time)?;
        }
        if ui.nav.reset_recovery_required
            || air_display::services::backup::restore_requires_restart()
        {
            return Err("settings recovery required".into());
        }
        if sample_updated {
            // Compare the rendered clock and sensor colors after controls have
            // picked display time. Never skip a trial frame.
            redraw |= station.is_none() || frames == 0 || ui.sample_needs_frame();
        }
        if let Some(feed) = &mut outdoor {
            redraw |= feed.update(&mut ui.nav, Instant::now());
        }
        redraw |= wifi.update(&mut ui.nav)?;
        // A successful Wi-Fi reply can finish setup. Commit it before the
        // first home frame, including when there are no further touches.
        if let Some(c) = &mut controls {
            redraw |= c.persist(&mut ui.nav, start.elapsed());
        }
        let header_visible = station.is_some()
            && ui.nav.page.is_home()
            && ui.nav.screen.mode == Mode::Active
            && ui.nav.power == air_display::system::Power::Closed;
        let list_visible = station.is_some()
            && ui.nav.wifi_status_visible()
            && ui.nav.screen.mode == Mode::Active
            && ui.nav.power == air_display::system::Power::Closed;
        let cloud_visible = mqtt_visible && wifi.cloud_visible(&ui.nav);
        let now = Instant::now();
        // Ignore observations started in another screen or before a
        // scan replaced the list with a more recent STATUS snapshot.
        sampled_for_list &= list_visible && !wifi.busy();
        if link_job.as_ref().is_some_and(|job| job.is_finished()) {
            let observation = link_job.take().unwrap().join().unwrap_or_default();
            if sampled_for_list {
                redraw |= ui.nav.update_wifi_status(&observation);
            }
            let sample = observation.link;
            if cloud_visible && !wifi.busy() {
                redraw |= ui.nav.wifi_reconnect.observe(sample);
            }
            if sample != link {
                if !matches!(link, Link::Online(_)) && matches!(sample, Link::Online(_)) {
                    if let Some(feed) = &mut outdoor {
                        feed.network_restored();
                    }
                }
                link = sample;
                link_since = now;
            }
        }
        let mut link_frame = None;
        if header_visible || cloud_visible || list_visible {
            if now >= link_next && link_job.is_none() && !wifi.busy() {
                sampled_for_list = list_visible;
                link_job = std::thread::Builder::new()
                    .name("wifi-status".into())
                    .spawn(Observation::observe_station)
                    .ok();
                link_next = now + Duration::from_secs(if link == Link::Joining { 2 } else { 5 });
            }
        } else {
            link_next = now;
        }
        if header_visible {
            let elapsed = now.duration_since(link_since);
            redraw |= ui.set_link(link, elapsed);
            if link == Link::Joining {
                link_frame =
                    Some(now + Duration::from_millis(500 - (elapsed.as_millis() % 500) as u64));
            }
        }
        redraw |= history.poll(&mut ui, Instant::now(), get);
        redraw |= preparation_frame.is_some_and(|at| Instant::now() >= at);
        max_update_us = max_update_us.max(update.elapsed().as_micros());
        let due = station.is_some() && controls.as_ref().is_some_and(|c| c.due(start.elapsed()));
        let animate = if !lcd.held() && (redraw || due || Instant::now() >= next_frame) {
            ui.nav.tick_ui(start.elapsed()) || ui.saver_animating()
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
                trace.record(&ui.nav, start);
            }
            // Cap the continuous saver at 30 Hz. Short transitions are paced by DRM.
            next_frame = if ui.nav.screen.mode == Mode::Saver && ui.nav.screen.prefs.eyes {
                before + Duration::from_micros(33_333)
            } else {
                Instant::now()
            };
            if station.is_none() && (animate || ui.nav.touching()) {
                let t = Instant::now();
                // Exclude a stationary finger or a pause between gestures.
                if let Some(prev) = last_motion
                    .replace(t)
                    .filter(|_| previous_continuous && !new_touch)
                {
                    intervals.push(t.duration_since(prev).as_micros());
                }
                max_render_us = max_render_us.max(render.as_micros());
                render_us += render.as_micros();
                motion_frames += 1;
                motion_us += before.elapsed().as_micros();
            }
            let frames = lcd.frames();
            if !full {
                println!(
                    "frame={frames} render_us={} total_us={}",
                    render.as_micros(),
                    before.elapsed().as_micros()
                );
            }
            if frames == 1 {
                if let Some(station) = station {
                    if let Some(reason) = station.stop_reason()? {
                        boot_reason = reason;
                        break;
                    }
                    station_heartbeat(
                        &output,
                        &ui,
                        station_cycle(snapshot).ok_or("missing station poll")?,
                        &mut lcd,
                        display_polls,
                    )?;
                    next_heartbeat = Instant::now() + STATION_HEARTBEAT;
                    wifi.resume();
                }
                if dev {
                    guard(ids)?;
                    wifi.resume();
                }
                if session.is_none() && generation == 0 && ui.nav.page == Page::Sensors {
                    output.read_front(&mut pixels)?;
                    save(Path::new("."), "first", &pixels)?;
                }
            }
            if !ready
                && snapshot["sensors"]["temperature"]["status"] == "collecting"
                && ui.nav.page == Page::Sensors
            {
                if session.is_none() && generation == 0 {
                    output.read_front(&mut pixels)?;
                    save(Path::new("."), "ready", &pixels)?;
                }
                ready = true;
            }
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
                    station_cycle(snapshot).ok_or("missing station poll")?,
                    &mut lcd,
                    display_polls,
                )?;
                next_heartbeat = Instant::now() + STATION_HEARTBEAT;
                // The supervisor clears the local receipt only on a fresh
                // supplicant. Also retry interrupted or late startup jobs
                // when the user has left the Wi-Fi page, even with LCD off.
                if !matches!(ui.nav.page, Page::Wifi(_))
                    && wifi.driver.as_ref().is_some_and(WifiDriver::needs_resume)
                {
                    wifi.resume();
                }
            }
        }
        let frames = lcd.frames();
        previous_continuous = animate || (redraw && ui.nav.touching());
        if last_motion.is_some_and(|t| t.elapsed() > Duration::from_millis(120))
            || intervals.len() >= 120
        {
            if intervals.len() >= 3 {
                intervals.sort_unstable();
                let n = intervals.len();
                println!(
                    "timing page={:?} n={n} median_us={} p95_us={} longest_us={} flips={} render_max_us={max_render_us} poll_max_us={max_state_us} controls_max_us={max_update_us}",
                    ui.nav.page,
                    intervals[n / 2],
                    intervals[(n - 1) * 95 / 100],
                    intervals[n - 1],
                    frames.saturating_sub(1)
                );
            }
            intervals.clear();
            last_motion = None;
            max_render_us = 0;
            max_state_us = 0;
            max_update_us = 0;
        }
        if dirty && station.is_none() {
            let s = &snapshot["sensors"];
            let sample = format!(
                "sample={} at={} co2={} temperature={} humidity={} tvoc={} elapsed_ms={} {}",
                snapshot["cycle"],
                s["co2"]["sampled_ms"],
                s["co2"]["value"],
                s["temperature"]["value"],
                s["humidity"]["value"],
                s["tvoc"]["value"],
                start.elapsed().as_millis(),
                metrics()?
            );
            if let Some(c) = &controls {
                let fb = lcd.framebuffer(|| output.verify_scanout())?;
                let held = u8::from(lcd.held());
                let health = format!(
                    "{sample} frames={frames} touches={actions} page={:?} selected={} window={} slot={} fb={fb} renderer=mali held={held} readbacks={readbacks} mode={:?} light={} auto={} lux={:?} key={} save_error={} power={:?} charge={} percent={} clock={} motion_frames={motion_frames} motion_us={motion_us} render_us={render_us} flips={} generation={generation}\n",
                    ui.nav.page, KEYS[ui.nav.selected], ui.nav.window.name(), ui.nav.cursor,
                    ui.nav.screen.mode,c.actual,ui.nav.screen.prefs.automatic,c.lux,c.short_presses,ui.nav.screen.save_error,ui.nav.power,ui.supply == Some(air_display::system::Supply::Charging),ui.nav.screen.prefs.percent,ui.nav.screen.unix,frames.saturating_sub(1)
                );
                fs::write("panel.next", health)?;
                fs::rename("panel.next", "panel.health")?;
            } else {
                println!("{sample}");
            }
        }
        dirty = false;
        if dev && !lcd.held() && idle && !redraw && !animate && !ui.nav.touching() {
            let view = (
                ui.nav.page,
                ui.nav.selected,
                ui.nav.window,
                ui.nav.screen.mode,
            );
            if checked_view != Some(view) || last_check.elapsed() >= Duration::from_secs(15) {
                output.read_front(&mut pixels)?;
                readbacks += 1;
                checked_view = Some(view);
                last_check = Instant::now();
            }
        }
        // Do not schedule animations or retry presentation. Keep the collector,
        // maintenance API and explicit stop requests live.
        if lcd.held() {
            sleep(Duration::from_millis(50));
            continue;
        }
        // A saver transition can begin inside render(). Never sleep through
        // its first frame, even when tick_ui had no previous motion.
        let moving = station.is_some() && (ui.saver_animating() || ui.nav.motion.animating());
        if moving || (animate || ui.nav.touching()) && (redraw || animate) {
            let remaining = next_frame.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                sleep(remaining);
            }
        } else if let Some(c) = controls.as_ref().filter(|_| station.is_some()) {
            // Evdev wakes the same thread for either input. Check panel.stop
            // and the collector at least once per existing 400 ms interval.
            let mut deadline = next.min(next_heartbeat);
            if ui.nav.installation_visible() {
                deadline = deadline.min(Instant::now() + Duration::from_millis(100));
            }
            if let Some(blink) = ui.nav.next_caret_blink() {
                deadline = deadline.min(start + blink);
            }
            if let Some(expiry) = live.deadline {
                deadline = deadline.min(expiry);
            }
            if let Some(frame) = preparation_frame {
                deadline = deadline.min(frame);
            }
            if let Some(frame) = link_frame {
                deadline = deadline.min(frame);
            }
            if let Some(t) = last_interaction.filter(|_| live.pending && !ui.nav.touching()) {
                deadline = deadline.min(t + SETTLE);
            }
            if mqtt_visible && mqtt_query.is_none() {
                deadline = deadline.min(mqtt_next);
            }
            if ui.history_loading && !ui.nav.touching() {
                deadline = deadline.min(Instant::now() + Duration::from_millis(16));
            }
            if mqtt_query.is_some()
                || station_poll.busy()
                || ui.nav.mqtt_report.busy()
                || (matches!(ui.nav.page, Page::Wifi(_)) && wifi.busy())
                || (ui.nav.page == Page::Update
                    && ui.nav.update.state() == air_display::update::State::Checking)
            {
                deadline = deadline.min(Instant::now() + Duration::from_millis(30));
            }
            c.wait_input(&raw, web.wake(), start, deadline)?;
        } else {
            sleep(Duration::from_millis(if ui.nav.touching() { 2 } else { 8 }));
        }
    }
    let frames = lcd.frames();
    if let Some(job) = link_job {
        let _ = job.join();
    }
    drop(station_poll);
    wifi.stop()?;
    if session.is_some() {
        // Restore the startup scanout while its DRM buffers are still alive.
        drop(ui);
        drop(output);
        drop(raw);
        boot_end(boot_reason, frames, actions, begin);
        return Ok(());
    }
    println!(
        "end frames={frames} releases={actions} elapsed_ms={} {}",
        start.elapsed().as_millis(),
        metrics()?
    );
    Ok(())
}

const SETTLE: Duration = Duration::from_millis(90);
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
    let nav = &ui.nav;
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
        nav.page, nav.screen.mode
    );
    fs::write("panel.next", health)?;
    fs::rename("panel.next", "panel.health")?;
    writeln!(io::stdout().lock(), "panel_heartbeat {cycle}")?;
    Ok(())
}
