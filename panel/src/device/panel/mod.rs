//! Physical display for the supervised CGS1 trials and installed station.
use super::boot_panel;
use super::clock::StationTime;
use crate::*;
use air_display::{
    app::{history_loader::Loader, live::Live},
    nav::Navigation,
    screen::Mode,
    wifi::{Event as WifiEvent, Failure as WifiFailure},
    wifi_driver::{Link, Observation, WifiDriver},
};
mod backlight;
mod station_poll;
mod trace;
use drm::{
    buffer::{Buffer, DrmFourcc},
    control::{
        crtc,
        dumbbuffer::{DumbBuffer, DumbMapping},
        framebuffer, Device as ControlDevice,
    },
};
use serde_json::Value;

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

struct Card(fs::File);
impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
impl drm::Device for Card {}
impl ControlDevice for Card {}

fn screen(card: &Card) -> Result<crtc::Info> {
    let res = card.resource_handles()?;
    let &[id] = res.crtcs() else {
        return Err("expected one CGS1 display".into());
    };
    Ok(card.get_crtc(id)?)
}

fn geometry() -> Result<()> {
    for (name, expected) in [
        ("virtual_size", "720,720"),
        ("bits_per_pixel", "32"),
        ("pan", "0,0"),
        ("stride", "2880"),
        ("rotate", "0"),
        ("state", "0"),
    ] {
        if fs::read_to_string(format!("/sys/class/graphics/fb0/{name}"))?.trim() != expected {
            return Err(format!("invalid framebuffer {name}").into());
        }
    }
    Ok(())
}

/// Read the live controller without opening the touchscreen or binding a buffer.
pub fn scanout() -> Result<()> {
    let c = screen(&Card(fs::File::open("/dev/dri/card0")?))?;
    println!(
        "mode={:?} framebuffer={:?}",
        c.mode().map(|m| m.size()),
        c.framebuffer()
    );
    Ok(())
}

pub fn inspect() -> Result<()> {
    let raw = touch::input()?;
    geometry()?;
    let card = Card(fs::File::open("/dev/dri/card0")?);
    let c = screen(&card)?;
    println!("connectors={:?}", card.resource_handles()?.connectors());
    println!(
        "input={:?} mode={:?} framebuffer={:?}",
        raw.name(),
        c.mode().map(|m| m.size()),
        c.framebuffer()
    );
    Ok(())
}

type Surface<'a> = (DumbMapping<'a>, framebuffer::Handle);

fn allocate<'a>(card: &Card, slot: &'a mut Option<DumbBuffer>) -> Result<Surface<'a>> {
    let db = slot.insert(card.create_dumb_buffer((720, 720), DrmFourcc::Xrgb8888, 32)?);
    if db.pitch() != 2880 {
        return Err("unexpected pitch".into());
    }
    let fb = card.add_framebuffer(db, 24, 32)?;
    let mapped = card.map_dumb_buffer(db)?;
    if mapped.len() < SIDE * SIDE * 4 {
        return Err("short scanout".into());
    }
    Ok((mapped, fb))
}

struct Panel<'a> {
    card: Card,
    fb: Option<fs::File>,
    // The storage belongs to run(), so the mapping cannot outlive the buffer.
    storage: Option<&'a mut [Option<DumbBuffer>; 2]>,
    dedicated: Option<Surface<'a>>,
    back: Option<Surface<'a>>,
    crtc: crtc::Handle,
    flips: u64,
}
impl<'a> Panel<'a> {
    fn open(storage: &'a mut [Option<DumbBuffer>; 2], drm_only: bool) -> Result<Self> {
        let fb = if drm_only {
            None
        } else {
            geometry()?;
            Some(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open("/dev/fb0")?,
            )
        };
        use std::os::unix::fs::OpenOptionsExt;
        let card = Card(
            fs::OpenOptions::new()
                .custom_flags(libc::O_NONBLOCK)
                .read(true)
                .write(true)
                .open("/dev/dri/card0")?,
        );
        let c = screen(&card)?;
        println!(
            "handoff mode={:?} fb={:?}",
            c.mode().map(|m| m.size()),
            c.framebuffer()
        );
        Ok(Self {
            card,
            fb,
            storage: Some(storage),
            crtc: c.handle(),
            back: None,
            flips: 0,
            dedicated: None,
        })
    }

    fn present(&mut self, pixels: &[Pixel], first: bool) -> Result<()> {
        let bytes = pixels.as_flattened();
        if let Some((mapped, handle)) = &mut self.back {
            mapped[..bytes.len()].copy_from_slice(bytes);
            let target = *handle;
            match self
                .card
                .page_flip(self.crtc, target, drm::control::PageFlipFlags::EVENT, None)
            {
                Ok(()) => {
                    // Only one flip is in flight. Never reuse a front buffer before
                    // completion. A nonblocking fd bounds errors on older kernels.
                    let deadline = Instant::now() + Duration::from_millis(90);
                    while Instant::now() < deadline {
                        match self.card.receive_events() {
                            Ok(mut events) => {
                                if events.any(|e| matches!(e, drm::control::Event::PageFlip(_))) {
                                    std::mem::swap(&mut self.dedicated, &mut self.back);
                                    self.flips += 1;
                                    return Ok(());
                                }
                            }
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                                ) => {}
                            Err(e) => return Err(e.into()),
                        }
                        sleep(Duration::from_micros(450));
                    }
                    if self.card.get_crtc(self.crtc)?.framebuffer() != Some(target) {
                        return Err("display flip stalled".into());
                    }
                    // Some vendor kernels switch buffers but omit the event.
                    self.dedicated = self.back.take();
                    eprintln!("no completion event, keeping active buffer");
                    return Ok(());
                }
                Err(e) => {
                    eprintln!("page flip unavailable, keeping active buffer: {e}");
                    self.back = None;
                }
            }
        }
        if let Some((mapped, _)) = &mut self.dedicated {
            mapped[..bytes.len()].copy_from_slice(bytes);
            return Ok(());
        }
        if !first {
            return Ok(self
                .fb
                .as_ref()
                .ok_or("no dedicated framebuffer")?
                .write_all_at(bytes, 0)?);
        }
        // Reading fb0 back does not prove that the controller scans it out.
        // Prefer a dedicated KMS buffer and verify its ID on the active CRTC.
        if let Err(e) = self.bind_scanout(bytes) {
            let Some(fb) = &self.fb else {
                return Err(format!("panel requires dedicated DRM scanout: {e}").into());
            };
            eprintln!("KMS unavailable: {e}");
            let c = screen(&self.card)?;
            if c.mode().map(|m| m.size()) != Some((720, 720)) || c.framebuffer().is_none() {
                return Err("no active screen".into());
            }
            let mut check = vec![0; bytes.len()];
            fb.write_all_at(bytes, 0)?;
            fb.read_exact_at(&mut check, 0)?;
            if check != bytes {
                return Err("fb0 readback failed".into());
            }
            println!(
                "verified fb0 readback fb={:?}, visibility unknown",
                c.framebuffer()
            );
        }
        Ok(())
    }
    // A running render loop alone does not prove that the display controller
    // is still scanning our buffer. Check the binding on each dev heartbeat.
    fn verify_scanout(&self) -> Result<u32> {
        let (_, fb) = self.dedicated.as_ref().ok_or("no dedicated framebuffer")?;
        let active = screen(&self.card)?;
        if active.framebuffer() != Some(*fb) || active.mode().map(|m| m.size()) != Some((720, 720))
        {
            return Err("LCD lost the active framebuffer".into());
        }
        Ok((*fb).into())
    }

    // Reading uncached DRM memory is much slower than writing it. Check a
    // few lines per idle iteration and restart if a new frame is presented.
    fn verify_rows(&self, pixels: &[Pixel], row: usize) -> Result<usize> {
        let (mapped, _) = self.dedicated.as_ref().ok_or("no dedicated framebuffer")?;
        let end = (row + 8).min(SIDE);
        let range = row * SIDE * 4..end * SIDE * 4;
        if mapped[range.clone()] != pixels.as_flattened()[range] {
            return Err("displayed pixels differ from the rendered frame".into());
        }
        Ok(end)
    }

    fn bind_scanout(&mut self, bytes: &[u8]) -> Result<()> {
        let c = screen(&self.card)?;
        let res = self.card.resource_handles()?;
        let &[id] = res.connectors() else {
            return Err("unexpected connector count".into());
        };
        let mode = if let Some(mode) = c.mode().filter(|m| m.size() == (720, 720)) {
            mode
        } else {
            *self
                .card
                .get_connector(id, true)?
                .modes()
                .iter()
                .find(|m| m.size() == (720, 720))
                .ok_or("missing panel mode")?
        };
        let [front, back] = self.storage.take().ok_or("already bound")?;
        let (mut mapped, fb) = allocate(&self.card, front)?;
        mapped[..bytes.len()].copy_from_slice(bytes);
        if mapped[..bytes.len()] != *bytes {
            return Err("DRM readback failed".into());
        }
        self.card
            .set_crtc(c.handle(), Some(fb), (0, 0), &[id], Some(mode))?;
        if screen(&self.card)?.framebuffer() != Some(fb) {
            return Err("scanout failed".into());
        }
        self.dedicated = Some((mapped, fb));
        match allocate(&self.card, back) {
            Ok(surface) => self.back = Some(surface),
            Err(e) => eprintln!("second buffer unavailable: {e}"),
        }
        println!("verified DRM readback fb={fb:?}");
        Ok(())
    }
}

fn get(path: &str) -> Result<Value> {
    let timeout = Duration::from_millis(150);
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], 18787).into(), timeout)?;
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    write!(s, "GET /{path} HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n")?;
    let mut reply = String::new();
    s.take(65536).read_to_string(&mut reply)?;
    let (header, body) = reply.split_once("\r\n\r\n").ok_or("no HTTP header")?;
    if !header.starts_with("HTTP/1.1 200 ") {
        return Err("no live state".into());
    }
    Ok(serde_json::from_str(body)?)
}

// The local service reports its own broker status. Never use Wi-Fi
// association as proof of publication, or touch the Wi-Fi profile here.
fn mqtt_status() -> Value {
    get("health")
        .ok()
        .filter(|v| v["simulated"] == false)
        .unwrap_or_default()
}

fn state() -> Result<Value> {
    let v = get("v1/state")?;
    if v["simulated"] != false || v["source"] != "direct" || !v["sensors"]["co2"]["polls"].is_u64()
    {
        return Err("expected live CGS1".into());
    }
    Ok(v)
}

fn configured_ui() -> Result<Egui> {
    let mut ui = Egui::new()?;
    ui.nav.about = air_display::about::About::device();
    ui.nav.screen.prefs = air_display::screen::Preferences::from_vendor(&fs::read_to_string(
        "/data/etc/setting.ini",
    )?);
    Ok(ui)
}

// Exercise the real loopback API and software renderer without opening DRM/input.
pub fn check_display(dir: &Path) -> Result<()> {
    let mut ui = configured_ui()?;
    ui.update(&state()?)?;
    let day = get(&ui.history_path(air_display::history::Window::Day))?;
    let month = get(&ui.history_path(air_display::history::Window::Month))?;
    crate::preview_history(ui, dir, &day, &month)
}

fn process(pid: &str, start: &str, name: &str, parent: Option<&str>) -> Result<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let fields: Vec<_> = stat.split_whitespace().collect();
    if fields.get(21) != Some(&start) || fields[1] != name || parent.is_some_and(|p| fields[3] != p)
    {
        return Err("process identity changed".into());
    }
    Ok(fields[2].into())
}

fn guard(ids: &[String]) -> Result<()> {
    let [wd, wt, app, at, worker, start] = ids else {
        return Err("expected trial process identities".into());
    };
    if process(wd, wt, "(watchdog.sh)", Some("1"))? != "T"
        || process(app, at, "(SnowApp)", Some(wd))? != "Z"
        || process(worker, start, "(local-air)", None)? == "Z"
        || fs::read_link(format!("/proc/{worker}/exe"))?
            != std::env::current_dir()?.join("local-air")
    {
        return Err("no exclusive handoff".into());
    }
    Ok(())
}

// Never run a network operation on the input/render thread. A preview or
// short panel trial has no driver and cannot change the device's network.
struct PanelWifi<'a> {
    ids: &'a [String],
    station: Option<&'a boot_panel::Session>,
    driver: Option<WifiDriver>,
    visible: bool,
    submitted: Option<Instant>,
    reconnecting: bool,
    expired: bool,
}

impl PanelWifi<'_> {
    fn resume(&mut self) {
        let driver = self.driver.take().unwrap_or_default();
        // Station startup has its own bounded wait for wlan0 before joining.
        if driver.resume() && self.station.is_none() {
            self.submitted = Some(Instant::now());
        }
        self.driver = Some(driver);
    }

    fn busy(&self) -> bool {
        self.driver.as_ref().is_some_and(WifiDriver::busy)
    }

    fn stop(&mut self) -> Result<()> {
        if let Some(driver) = self.driver.take() {
            if self.station.is_some() {
                let _ = driver.stop();
                return Ok(());
            }
            let ids = self.ids;
            // The sensor worker may have exited before panel.stop was delivered.
            // Only restore while the original watchdog is still suspended.
            driver.cancel();
            if process(&ids[0], &ids[1], "(watchdog.sh)", Some("1"))
                .as_deref()
                .ok()
                == Some("T")
                && process(&ids[2], &ids[3], "(SnowApp)", Some(&ids[0]))
                    .as_deref()
                    .ok()
                    == Some("Z")
                && !driver.stop()
            {
                return Err("could not restore the wireless session".into());
            }
        }
        Ok(())
    }

    fn cloud_visible(&self, nav: &Navigation) -> bool {
        self.station.is_some()
            && nav.page == Page::PrivateCloud
            && nav.screen.mode == Mode::Active
            && nav.power == air_display::system::Power::Closed
            && !nav.wifi.read_only
    }

    fn update(&mut self, nav: &mut Navigation) -> Result<bool> {
        let on_wifi = matches!(nav.page, Page::Wifi(_));
        let visible = on_wifi && nav.screen.mode == Mode::Active;
        let cloud = self.cloud_visible(nav);
        let mut redraw = on_wifi && !visible;
        if !cloud {
            nav.wifi_reconnect = Default::default();
        }
        if !visible && (self.visible || on_wifi) {
            nav.close_wifi();
        }
        if let Some(driver) = &self.driver {
            // Cancel a pending join on exit, or a startup retry when the
            // user opens the list to choose a different network.
            if self.visible != visible
                && driver.busy()
                && (self.submitted.is_some() || !driver.recovering())
            {
                driver.cancel();
            }
            // The editor, startup recovery and Private Cloud share a worker.
            // Drain a cancelled retry before accepting an editor request.
            if self.reconnecting && !nav.wifi_reconnect.waiting() {
                driver.cancel();
            }
            let event = driver.poll();
            if self.reconnecting {
                if !driver.busy() {
                    self.reconnecting = false;
                    if nav.wifi_reconnect.waiting() {
                        nav.wifi_reconnect.finish(event, Instant::now());
                        nav.mqtt_refresh = true;
                        redraw = true;
                    }
                }
            } else if let Some(event) = event {
                if self.submitted.take().is_some() {
                    redraw |= nav.wifi_reply(event);
                }
            }
            if !driver.busy() {
                self.expired = false;
                self.submitted = None;
            }
            // One final bound above the driver's association and DHCP timers.
            // Drain late replies without delivering them to a new request.
            if self
                .submitted
                .is_some_and(|t| t.elapsed() > Duration::from_secs(55))
            {
                driver.cancel();
                self.submitted = None;
                self.expired = true;
                redraw |= nav.wifi_reply(WifiEvent::Error(WifiFailure::Timeout));
            }
        }
        if let (Some(station), Some(driver)) = (self.station.filter(|_| cloud), &self.driver) {
            redraw |= nav.wifi_reconnect.expire(Instant::now());
            if nav.wifi_reconnect.take_request() {
                if station.stop_reason()?.is_none() && driver.reconnect_saved() {
                    self.reconnecting = true;
                } else {
                    nav.wifi_reconnect.finish(None, Instant::now());
                }
                redraw = true;
            }
        }
        self.visible = visible;
        if (visible || nav.wifi.web_scan_pending()) && (!self.busy() || self.expired) {
            if let Some(command) = nav.wifi.take_request() {
                let accepted = if let Some(driver) = &self.driver {
                    let running = if let Some(station) = self.station {
                        station.stop_reason()?.is_none()
                    } else {
                        guard(self.ids)?;
                        !Path::new("dev.stop").exists() && !Path::new("panel.stop").exists()
                    };
                    running && !self.expired && driver.send(command)
                } else {
                    false
                };
                if accepted {
                    self.submitted = Some(Instant::now());
                } else {
                    redraw |= nav.wifi_reply(WifiEvent::Error(WifiFailure::Unavailable));
                }
            }
        }
        Ok(redraw)
    }
}

impl Drop for PanelWifi<'_> {
    fn drop(&mut self) {
        // A failed render or lost HTTP connection can unwind the loop before
        // panel.stop. A successful exec deliberately bypasses this cleanup.
        if self.stop().is_err() {
            eprintln!("wireless cleanup failed");
        }
    }
}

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

pub fn run_boot(ids: &[String]) -> Result<()> {
    let session = boot_panel::Session::new(ids)?;
    run_panel(&[], false, Some(&session))
}

pub fn run_station(ids: &[String]) -> Result<()> {
    let session = boot_panel::Session::station(ids)?;
    run_panel(&[], false, Some(&session))
}

fn boot_end(reason: &str, frames: u64, releases: u64, begin: Instant) {
    println!(
        "end reason={reason} frames={frames} releases={releases} elapsed_ms={}",
        begin.elapsed().as_millis()
    );
}

fn run_panel(ids: &[String], dev: bool, session: Option<&boot_panel::Session>) -> Result<()> {
    let station = session.filter(|s| s.is_station());
    let boot = session.filter(|s| !s.is_station());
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
                if s["sensors"]["co2"]["polls"] != 0 {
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
    let mut raw = touch::input()?;
    let mut storage = [None, None];
    let mut output = Panel::open(&mut storage, session.is_some())?;
    let mut ui = configured_ui()?;
    let mut outdoor = station
        .map(|_| air_display::outdoor::Service::load(Path::new(device_paths::CONFIG), &mut ui.nav));
    let mut link = if boot.is_some() {
        Link::Offline
    } else {
        Link::from_kernel()
    };
    ui.set_link(link, Duration::ZERO);
    let mut link_job: Option<std::thread::JoinHandle<Observation>> = None;
    let mut sampled_for_list = false;
    let mut link_next = Instant::now();
    let mut link_since = link_next;
    if station.is_some() {
        ui.nav.update = air_display::update::Checker::device();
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
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut touch = touch::Touch::default();
    let mut frames = 0;
    let mut readbacks = 0;
    let mut checked_view = None;
    let mut last_check = begin;
    let mut check_row = 0;
    let mut check_us = 0;
    let mut max_chunk_us = 0;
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
    let mut heartbeat = 0;
    let mut next_heartbeat = start;
    let mut last_confirmed = start;
    let limit = if boot.is_some() {
        boot_panel::LIMIT
    } else {
        Duration::from_secs(128)
    };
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
                    eprintln!("display reload failed: {err}");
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
                    if let Some(event) = touch.event(e.event_type().0, e.code(), e.value()) {
                        new_touch |= matches!(event, Pointer::Down(_));
                        // An entire flick can arrive in one read. Keep kernel inter-event
                        // intervals while scheduling animations on the monotonic timeline.
                        let timing = e.timestamp().elapsed().unwrap_or_default();
                        let age = if timing <= Duration::from_millis(500) {
                            timing
                        } else {
                            Duration::ZERO
                        };
                        last_input = last_input.max(start.elapsed().saturating_sub(age));
                        redraw |= ui.nav.input_at(event, last_input);
                        if matches!(event, Pointer::Up(_)) {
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
        if ui.nav.touching() || ui.nav.motion.animating() || new_touch {
            last_interaction = Some(Instant::now());
        }
        let idle = last_interaction.is_none_or(|t| t.elapsed() >= SETTLE);
        // During the boot trial a new sample also acknowledges the display
        // to the guard. Batch it across a swipe, but bound the delay even if
        // the user never releases the touchscreen (guard timeout: 10 s).
        let refresh_due = boot.is_some() && last_confirmed.elapsed() >= Duration::from_secs(5);
        // Expiration and loss/recovery of a channel bypass gesture settling,
        // without incrementing the worker's poll sequence or extending last_ok.
        let sample_updated = live.apply(
            Instant::now(),
            refresh_due || frames == 0 || idle || !ui.nav.page.is_home(),
        );
        let snapshot = &live.snapshot;
        if sample_updated {
            let clock_unavailable = ui.nav.screen.clock_unavailable;
            ui.update(snapshot)?;
            redraw |= clock_unavailable != ui.nav.screen.clock_unavailable;
            display_polls = snapshot["sensors"]["co2"]["polls"].as_u64().unwrap_or(0);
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
            if let Some(c) = &mut controls {
                redraw |= web.poll(&mut ui.nav, dir, mqtt_status, |nav| {
                    c.web_save(nav, start.elapsed())
                });
            }
            if ui.nav.page == Page::Update {
                redraw |= ui.nav.update.poll();
            }
        }
        let mqtt_visible = boot.is_none()
            && matches!(
                ui.nav.page,
                Page::Iot
                    | Page::Automation
                    | Page::PrivateCloud
                    | Page::MqttInfo
                    | Page::Broker(_)
            )
            && ui.nav.screen.mode == Mode::Active;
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
        if sample_updated {
            // Compare the rendered clock and sensor colors after controls have
            // picked display time. Never skip a boot-trial frame.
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
        let animate = if redraw || due || Instant::now() >= next_frame {
            ui.nav.tick_ui(start.elapsed()) || ui.saver_animating()
        } else {
            false
        };
        if redraw || animate {
            // Budget includes rendering and presentation, not an extra delay after them.
            next_frame = Instant::now() + Duration::from_micros(16_667);
            let before = Instant::now();
            ui.render(&mut pixels)?;
            preparation_frame = ui.preparation_interval().map(|delay| before + delay);
            let render = before.elapsed();
            if let Some(session) = session {
                if frames == 0 || (boot.is_some() && display_polls > heartbeat) {
                    if let Some(reason) = session.stop_reason()? {
                        boot_reason = reason;
                        break;
                    }
                    if boot.is_some() && begin.elapsed() >= limit {
                        break;
                    }
                }
            }
            output.present(&pixels, frames == 0)?;
            if let Some(trace) = &mut trace {
                trace.record(&ui.nav, start);
            }
            check_row = 0;
            check_us = 0;
            max_chunk_us = 0;
            if dev && output.dedicated.is_none() {
                return Err("development session requires verified DRM scanout".into());
            }
            if output.back.is_some() && output.flips > 0 {
                // A completed flip already paced the frame.
                next_frame = Instant::now();
            }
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
            frames += 1;
            if let Some(boot) = boot {
                if display_polls > heartbeat {
                    output.verify_scanout()?;
                    if let Some(reason) = boot.stop_reason()? {
                        boot_reason = reason;
                        break;
                    }
                    if begin.elapsed() >= limit {
                        break;
                    }
                    heartbeat = display_polls;
                    last_confirmed = Instant::now();
                    println!("panel_heartbeat {heartbeat}");
                }
            }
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
                        &ui.nav,
                        snapshot["sensors"]["co2"]["polls"]
                            .as_u64()
                            .ok_or("missing station poll")?,
                        frames,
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
                    save(Path::new("."), "first", &pixels)?;
                }
                let t = Instant::now();
                ui.prepare_cards(&mut pixels)?;
                if station.is_none() {
                    println!("prepare_us={}", t.elapsed().as_micros());
                }
            }
            if !ready
                && snapshot["sensors"]["temperature"]["status"] == "collecting"
                && ui.nav.page == Page::Sensors
            {
                if session.is_none() && generation == 0 {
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
                    &ui.nav,
                    snapshot["sensors"]["co2"]["polls"]
                        .as_u64()
                        .ok_or("missing station poll")?,
                    frames,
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
                    output.flips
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
                s["co2"]["polls"],
                s["co2"]["sampled_ms"],
                s["co2"]["value"],
                s["temperature"]["value"],
                s["humidity"]["value"],
                s["tvoc"]["value"],
                start.elapsed().as_millis(),
                metrics()?
            );
            if let Some(c) = &controls {
                let fb = output.verify_scanout()?;
                let health = format!(
                    "{sample} frames={frames} touches={actions} page={:?} selected={} window={} slot={} fb={fb} readbacks={readbacks} mode={:?} light={} auto={} lux={:?} key={} save_error={} power={:?} charge={} percent={} clock={} motion_frames={motion_frames} motion_us={motion_us} render_us={render_us} flips={} generation={generation}\n",
                    ui.nav.page, KEYS[ui.nav.selected], ui.nav.window.name(), ui.nav.cursor,
                    ui.nav.screen.mode,c.actual,ui.nav.screen.prefs.automatic,c.lux,c.short_presses,ui.nav.screen.save_error,ui.nav.power,ui.supply == Some(air_display::system::Supply::Charging),ui.nav.screen.prefs.percent,ui.nav.screen.unix,output.flips
                );
                fs::write("panel.next", health)?;
                fs::rename("panel.next", "panel.health")?;
            } else {
                println!("{sample}");
            }
        }
        dirty = false;
        if dev && idle && !redraw && !animate && !ui.nav.touching() {
            let view = (
                ui.nav.page,
                ui.nav.selected,
                ui.nav.window,
                ui.nav.screen.mode,
            );
            if checked_view != Some(view) || last_check.elapsed() >= Duration::from_secs(15) {
                let t = Instant::now();
                check_row = output.verify_rows(&pixels, check_row)?;
                let chunk = t.elapsed().as_micros();
                check_us += chunk;
                max_chunk_us = max_chunk_us.max(chunk);
                if check_row == SIDE {
                    output.verify_scanout()?;
                    readbacks += 1;
                    checked_view = Some(view);
                    last_check = Instant::now();
                    if readbacks == 1 {
                        println!("readback_us={check_us} max_chunk_us={max_chunk_us}");
                    }
                    check_row = 0;
                    check_us = 0;
                    max_chunk_us = 0;
                }
            }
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
    if let Some(job) = link_job {
        let _ = job.join();
    }
    drop(station_poll);
    wifi.stop()?;
    if session.is_some() {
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
    nav: &Navigation,
    cycle: u64,
    frames: u64,
    sample: u64,
) -> Result<()> {
    let fb = output.verify_scanout()?;
    let health = format!(
        "cycle={cycle} sample={sample} frames={frames} page={:?} mode={:?} fb={fb}\n",
        nav.page, nav.screen.mode
    );
    fs::write("panel.next", health)?;
    fs::rename("panel.next", "panel.health")?;
    writeln!(io::stdout().lock(), "panel_heartbeat {cycle}")?;
    Ok(())
}
