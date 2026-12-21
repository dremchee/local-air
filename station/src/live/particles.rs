//! Optional CGS1 PM2.5. Both development and autonomous sessions require
//! an independent recovery path before any power or pin change.
//!
//! The owner's night schedule only decides when a session runs. Every
//! scheduled stop is the same complete power-off with the recovery marker
//! as a user stop, so a crash or power loss in any phase leaves the rail in
//! a known state.
use super::{
    clock::Stamp,
    co2::{self, Co2},
    probe::{self, Handoff},
    station::SENSOR,
    text, Result,
};
use crate::{
    history::State,
    lifecycle::Monitor,
    sensors::{pm25, uart},
    simulation::{Reading, Status},
};
use rustix::fs::{flock, open, FlockOperation, Mode, OFlags};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const TTY: &str = "/dev/ttyS2";
const RDEV: u64 = 0x442;
const POWER: &str = "/sys/devices/pwm-pm25.28/enable";
const RESET: &str = "/sys/devices/pwm-sensor.27/pm25_rst";
const DIRTY: &str = "pm25.dirty";
const IO: &str = "/usr/bin/io";

/// What the fan does inside the screen's night window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Night {
    /// Off for the whole window.
    Paused,
    /// Short runs around a history boundary every `pm25_night_minutes`.
    Quarterly,
    /// No schedule. Unknown names from a newer panel also read as this.
    #[default]
    #[serde(other)]
    Continuous,
}

/// Allowed run intervals. Each is a multiple of the history quarter.
pub(super) const PERIODS_MIN: [u16; 3] = [15, 30, 60];
/// A quarterly run starts this long before the boundary, so the history
/// takes a value from a fan that has run for over a minute.
pub(super) const LEAD_MS: u64 = 75_000;
/// And ends this long after it.
pub(super) const TAIL_MS: u64 = 15_000;

/// One saved opt-in with its schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Request {
    pub run: u64,
    night: Night,
    /// The screen's night window in local minutes, as the panel's at_night.
    from: u16,
    to: u16,
    offset_min: i16,
    period_ms: u64,
}

impl Request {
    /// Whether the sensor runs at this UTC time. Without a trusted clock
    /// the window cannot be placed, and the sensor runs.
    pub(super) fn active(self, utc_ms: Option<u64>) -> bool {
        let Some(ms) = utc_ms else {
            return true;
        };
        if self.night == Night::Continuous {
            return true;
        }
        let local = (ms / 60_000) as i64 + i64::from(self.offset_min);
        let minute = local.rem_euclid(1440) as u16;
        let night = if self.from <= self.to {
            (self.from..self.to).contains(&minute)
        } else {
            minute >= self.from || minute < self.to
        };
        if !night {
            return true;
        }
        // Local time, so hourly runs fall on the hour in every zone. Zone
        // offsets are whole quarters, so a run always covers a boundary.
        let local_ms = ms as i64 + i64::from(self.offset_min) * 60_000;
        let into = local_ms.rem_euclid(self.period_ms as i64) as u64;
        self.night == Night::Quarterly && (into >= self.period_ms - LEAD_MS || into < TAIL_MS)
    }
}

pub(super) fn request(snapshot: Option<&[u8]>) -> Option<Request> {
    #[derive(serde::Deserialize)]
    struct Zone {
        #[serde(default)]
        offset_min: i16,
    }
    #[derive(serde::Deserialize)]
    struct OptIn {
        version: u8,
        pm25_enabled: bool,
        #[serde(default)]
        pm25_run: u64,
        #[serde(default)]
        pm25_night: Night,
        #[serde(default)]
        pm25_night_minutes: u16,
        #[serde(default)]
        from: u16,
        #[serde(default)]
        to: u16,
        /// The PM2.5 page's own window instead of the screen's night.
        #[serde(default)]
        pm25_own_night: bool,
        #[serde(default)]
        pm25_from: u16,
        #[serde(default)]
        pm25_to: u16,
        clock: Option<Zone>,
    }
    let p: OptIn = serde_json::from_slice(snapshot?).ok()?;
    let (from, to) = if p.pm25_own_night {
        (p.pm25_from, p.pm25_to)
    } else {
        (p.from, p.to)
    };
    (p.version == 1 && p.pm25_enabled).then_some(Request {
        run: p.pm25_run,
        night: p.pm25_night,
        from,
        to,
        offset_min: p.clock.map_or(0, |c| c.offset_min),
        period_ms: u64::from(
            PERIODS_MIN
                .into_iter()
                .find(|&m| m == p.pm25_night_minutes)
                .unwrap_or(PERIODS_MIN[0]),
        ) * 60_000,
    })
}

pub(super) fn requested(snapshot: Option<&[u8]>) -> Option<u64> {
    request(snapshot).map(|r| r.run)
}

fn current() -> Option<Request> {
    request(super::profile::read(Path::new(super::profile::DISPLAY), 0).as_deref())
}

pub(super) fn settings() -> Option<u64> {
    current().map(|r| r.run)
}

/// UTC milliseconds once the station has dated a cycle with a trusted clock.
fn utc(trusted: &AtomicBool) -> Option<u64> {
    if !trusted.load(Ordering::Relaxed) {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(now.as_millis()).ok()
}

/// The run that should be powered now, after the schedule.
fn wanted(trusted: &AtomicBool) -> Option<u64> {
    current().filter(|r| r.active(utc(trusted))).map(|r| r.run)
}

// This exact device tree is shared with the backed-up factory 4.1.8_0287.
// GPIO1C2/3 are shared with SDMMC0. Never switch them on another layout.
fn board(dt: &Path, kind: Co2) -> Result<()> {
    for (node, expected) in [
        ("pm25/rockchip,serial-id", &[2u32][..]),
        ("pm25/pinctrl-0", &[0x5a, 0xc7, 0xc8]),
        ("pinctrl@20008000/gpio1_uart2/uart2-xfer/phandle", &[0x5a]),
        (
            "pinctrl@20008000/gpio1_uart2/uart2-xfer/rockchip,pins",
            &[0x1c32, 0x1c22],
        ),
        ("pwm-sensor/pm25_rst_power_gpio", &[0x78, 0x14, 0]),
        ("pwm-sensor/pm25_tx_power_gpio", &[0x78, 0x12, 0]),
        ("pwm-sensor/pm25_rx_power_gpio", &[0x78, 0x13, 0]),
        ("pwm-pm25/PM25_power_gpio", &[0x7b, 0x11, 1]),
    ] {
        if fs::read(dt.join(node))?
            != expected
                .iter()
                .flat_map(|x| x.to_be_bytes())
                .collect::<Vec<_>>()
        {
            return Err("unsupported PM2.5 wiring".into());
        }
    }
    if kind == Co2::Scd30 {
        // SnowApp's legacy enable is GPIO1_C5 on this firmware. Never write
        // the additional line on the strength of the CO₂ model alone.
        let legacy = fs::read(dt.join("pwm-sensor/sensor_power_gpio"))?;
        if legacy != [0x78u32, 0x15, 0].map(u32::to_be_bytes).concat() {
            return Err("unsupported legacy PM2.5 enable pin".into());
        }
    }
    if !fs::read(dt.join("compatible"))?
        .split(|&x| x == 0)
        .any(|s| s == b"rockchip,rk3128")
        || fs::read(dt.join("rksdmmc@10214000/status"))? != b"disabled\0"
    {
        return Err("unexpected SoC or shared PM2.5 pins".into());
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Owner {
    Development(Handoff),
    // A fresh private session directory on tmpfs, also known to the outer guard.
    Appliance(u64, Co2),
}

const ARMED: &str = "pm25.armed";
const READY: &str = "pm25.ready";

fn session_inode(dir: &Path, active: &Path, uid: u32) -> Result<u64> {
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let meta = fs::symlink_metadata(dir)?;
    let marker = fs::symlink_metadata(dir.join(ARMED))?;
    if !name
        .strip_prefix("air-station.")
        .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
        || !meta.is_dir()
        || meta.uid() != uid
        || meta.mode() & 0o7777 != 0o700
        || !marker.is_file()
        || marker.uid() != uid
        || marker.nlink() != 1
        || marker.len() != 0
        || marker.mode() & 0o7777 != 0o600
        || fs::read_to_string(active)? != format!("{}\n", dir.display())
    {
        return Err("PM2.5 session is not armed".into());
    }
    Ok(meta.ino())
}

fn appliance_session() -> Result<u64> {
    let cwd = std::env::current_dir()?;
    if cwd.parent() != Some(Path::new("/tmp"))
        || std::env::current_exe()? != device_paths::Programs::running().service_path()
    {
        return Err("unexpected appliance location".into());
    }
    session_inode(&cwd, Path::new("/tmp/air-appliance/session"), 0)
}

fn appliance_owner() -> Result<Owner> {
    Ok(Owner::Appliance(appliance_session()?, co2::configured()?))
}

impl Owner {
    fn kind(self) -> Co2 {
        match self {
            // The development handoff script requires the stock S8 UART.
            Self::Development(_) => Co2::S8,
            Self::Appliance(_, kind) => kind,
        }
    }

    fn check(self) -> Result<()> {
        match self {
            Self::Development(h) => h.check(Path::new("/proc")),
            Self::Appliance(ino, _) if appliance_session()? == ino => Ok(()),
            Self::Appliance(..) => Err("PM2.5 appliance session changed".into()),
        }
    }

    fn handoff(self) -> Option<Handoff> {
        match self {
            Self::Development(h) => Some(h),
            Self::Appliance(..) => None,
        }
    }
}

fn available(h: Owner) -> Result<()> {
    let tty = fs::symlink_metadata(TTY)?;
    if !tty.file_type().is_char_device()
        || tty.rdev() != RDEV
        || text("/sys/class/tty/ttyS2/dev")? != "4:66"
    {
        return Err("unexpected ttyS2 device".into());
    }
    h.check()?;
    probe::owner_check(Path::new("/proc"), RDEV, h.handoff())
}

fn preflight(h: Owner) -> Result<()> {
    available(h)?;
    let kind = h.kind();
    if co2::configured()? != kind {
        return Err("PM2.5 board profile changed".into());
    }
    co2::check(kind, &co2::driver())?;
    board(Path::new("/proc/device-tree"), kind)?;
    for path in [POWER, RESET, IO]
        .into_iter()
        .chain((kind == Co2::Scd30).then_some(SENSOR))
    {
        let m = fs::symlink_metadata(path)?;
        if !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            return Err("unexpected PM2.5 control".into());
        }
    }
    Ok(())
}

fn calibration(path: &Path) -> Result<pm25::Calibration> {
    match fs::read_to_string(path) {
        Ok(v) => pm25::Calibration::parse(&v).ok_or_else(|| "invalid PM2.5 calibration".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(pm25::Calibration::default()),
        Err(e) => Err(e.into()),
    }
}

fn acquire(h: Owner) -> Result<uart::Particles> {
    preflight(h)?;
    for lock in ["/tmp/LCK..ttyS2", "/var/lock/LCK..ttyS2"] {
        match fs::symlink_metadata(lock) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            _ => return Err("ttyS2 lock present, refusing to start PM2.5".into()),
        }
    }
    let calibration = calibration(Path::new("/data/etc/pm25_calibrate"))?;
    let file = File::from(open(
        TTY,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY,
        Mode::empty(),
    )?);
    if file.metadata()?.rdev() != RDEV {
        return Err("ttyS2 replaced".into());
    }
    available(h)?;
    let sensor = uart::Particles::with_calibration(file, calibration)?;
    available(h)?;
    Ok(sensor)
}

fn identity(h: Owner) -> String {
    match h {
        Owner::Development(h) => format!(
            "{} {} {} {}\n",
            h.watchdog, h.watchdog_start, h.app, h.app_start
        ),
        // Preserve the existing S8 ticket. Recovery must use the same
        // wiring as the worker even if the factory settings change.
        Owner::Appliance(ino, Co2::S8) => format!("appliance {ino}\n"),
        Owner::Appliance(ino, Co2::Scd30) => format!("appliance {ino} scd30\n"),
    }
}

fn arm(path: &Path, h: Owner) -> Result<()> {
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(identity(h).as_bytes())?;
    // tmpfs in the supervisor's private working directory.
    f.sync_all()?;
    Ok(())
}

fn ticket(path: &Path, h: Owner, timeout: Duration) -> Result<File> {
    let mut file = File::from(open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )?);
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > 128 || meta.nlink() != 1 || meta.mode() & 0o077 != 0 {
        return Err("unsafe PM2.5 ticket".into());
    }
    let end = Instant::now() + timeout;
    while let Err(e) = flock(&file, FlockOperation::NonBlockingLockExclusive) {
        if e != rustix::io::Errno::AGAIN || Instant::now() >= end {
            return Err(e.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    let mut buf = String::new();
    file.read_to_string(&mut buf)?;
    if buf != identity(h) || fs::symlink_metadata(path)?.ino() != meta.ino() {
        return Err("PM2.5 ticket from another session".into());
    }
    Ok(file)
}

// Only the factory masks for RK3128 GRF_GPIO1C_IOMUX[7:4] (UART2 / GPIO).
// The helper inherits the flock on stdin: if the parent is killed mid-command,
// a separate cleanup cannot race an outstanding mux write.
fn mux(on: bool, lock: &File) -> Result<()> {
    let mut child = Command::new(IO)
        .args([
            "-4",
            "-w",
            "0x200080c0",
            if on { "0x00f000a0" } else { "0x00f00000" },
        ])
        .stdin(Stdio::from(lock.try_clone()?))
        .stdout(Stdio::null())
        .spawn()?;
    let end = Instant::now() + Duration::from_millis(700);
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err("PM2.5 mux failed".into())
            };
        }
        if Instant::now() >= end {
            let _ = child.kill();
            let _ = child.try_wait();
            return Err("PM2.5 mux timed out".into());
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    Write(&'static str),
    Mux,
}

// SnowApp 4.1.8_0287, PM25API::powerOn and staticPowerOff. The SCD30
// branch brackets the normal power/reset/UART sequence with the old pin.
fn sequence(kind: Co2, on: bool) -> &'static [Step] {
    use Step::{Mux, Write};
    match (kind, on) {
        (Co2::S8, _) => &[Write(POWER), Write(RESET), Mux],
        (Co2::Scd30, true) => &[Write(SENSOR), Write(POWER), Write(RESET), Mux],
        (Co2::Scd30, false) => &[Write(POWER), Write(RESET), Mux, Write(SENSOR)],
    }
}

fn switch(h: Owner, on: bool) -> Result<()> {
    let lock = ticket(Path::new(DIRTY), h, Duration::from_millis(800))?;
    preflight(h)?;
    if on
        && matches!(h, Owner::Development(_))
        && (!Path::new("armed").is_file()
            || !matches!(
                text("/sys/class/power_supply/battery/status")?.as_str(),
                "Full" | "Charging"
            ))
    {
        return Err("PM2.5 requires external power and armed recovery".into());
    }
    for step in sequence(h.kind(), on) {
        h.check()?;
        match step {
            Step::Write(node) => OpenOptions::new()
                .write(true)
                .custom_flags(OFlags::NOFOLLOW.bits() as i32)
                .open(node)?
                .write_all(if on { b"1\n" } else { b"0\n" })?,
            Step::Mux => mux(on, &lock)?,
        }
    }
    Ok(())
}

/// Invoked from the same private directory, after worker death and before
/// releasing SnowApp. Never trust a stale ticket for another handoff.
pub fn pm25_cleanup([wd, t, app, s]: [&str; 4]) -> Result<()> {
    if !Path::new(DIRTY).try_exists()? {
        return Ok(());
    }
    cleanup(Owner::Development(probe::handoff(wd, t, app, s)?))
}

/// Only power down after the last station owner has released its lock.
/// A stale development ticket cannot be used for appliance recovery.
pub fn appliance_pm25_off() -> Result<()> {
    cleanup(appliance_owner()?)
}

fn cleanup(h: Owner) -> Result<()> {
    let station = File::open(device_paths::ROOT)?;
    flock(&station, FlockOperation::NonBlockingLockExclusive)?;
    switch(h, false)?;
    Ok(fs::remove_file(DIRTY)?)
}

// Keep the marker until a complete off, including on partial startup. Any
// error left with the marker present forces independent supervisor recovery.
fn with_power(
    path: &Path,
    h: Owner,
    mut set: impl FnMut(bool) -> Result<()>,
    still_requested: impl FnOnce() -> bool,
    read: impl FnOnce() -> Result<()>,
) -> Result<()> {
    arm(path, h)?;
    let result = set(false).and_then(|_| {
        if still_requested() {
            set(true)?;
            read()?;
        }
        Ok(())
    });
    set(false)?;
    fs::remove_file(path)?;
    result
}

fn reading(status: Status) -> Reading {
    Reading {
        status,
        powered: false,
        unit: "μg/m³",
        raw: None,
        value: None,
        sampled_ms: None,
        age_ms: None,
        period_ms: 1000,
        stale_after_ms: 6000,
        remaining_ms: 0,
        startup_ms: None,
        pm25_run: None,
        pm25_paused: false,
        polls: 0,
        failures: 0,
        error: None,
    }
}

fn paused(run: u64) -> Reading {
    Reading {
        pm25_run: Some(run),
        pm25_paused: true,
        ..reading(Status::Disabled)
    }
}

/// A saved switch can supersede an in-flight UART read or a published cycle.
pub(super) fn for_request(r: Reading, request: Option<u64>) -> Reading {
    if r.pm25_run == request {
        return r;
    }
    match request {
        Some(run) => Reading {
            pm25_run: Some(run),
            ..reading(Status::Preparing)
        },
        None => reading(Status::Disabled),
    }
}

struct Stream {
    monitor: Monitor,
    current: Reading,
}

impl Stream {
    fn new(run: u64) -> Self {
        let mut current = reading(Status::Preparing);
        current.powered = true;
        current.pm25_run = Some(run);
        Self {
            monitor: Monitor::new(Duration::ZERO),
            current,
        }
    }

    fn read_current(
        &mut self,
        sensor: &mut uart::Particles,
        origin: Instant,
        start: Instant,
        requested: impl FnOnce() -> bool,
    ) -> Option<Reading> {
        // A switch can change during the two-second UART wait. Preserve
        // the acquisition time but discard a frame from a cancelled run.
        let result = sensor.sample();
        let at = Instant::now();
        requested().then(|| self.sample(at - start, (at - origin).as_millis() as u64, result))
    }

    fn sample(
        &mut self,
        elapsed: Duration,
        at: u64,
        result: std::result::Result<pm25::Reading, uart::Error>,
    ) -> Reading {
        let r = &mut self.current;
        r.polls += 1;
        r.error = match result {
            Ok(_) => None,
            Err(uart::Error::Particle(pm25::Error::Checksum)) => Some("checksum"),
            Err(uart::Error::Particle(_)) => Some("invalid_pm25"),
            Err(_) => Some("sensor_read"),
        };
        let value = result.ok().map(|sample| {
            r.sampled_ms = Some(at);
            r.raw = Some(sample.raw_ug_m3);
            r.failures = 0;
            sample.corrected_ug_m3
        });
        if value.is_none() {
            r.failures += 1;
        }
        let state = self.monitor.sample(elapsed, value);
        r.value = self
            .monitor
            .current(elapsed, Duration::from_millis(r.stale_after_ms));
        if r.value.is_none() {
            r.raw = None;
        }
        r.status = match state {
            State::Preparing => Status::Preparing,
            State::Collecting(_) if r.value.is_some() => Status::Collecting,
            State::Collecting(_) => Status::Stale,
            _ => Status::Abnormal,
        };
        *r
    }
}

type Latest = Arc<Mutex<Reading>>;

fn run(
    h: Owner,
    latest: Latest,
    stop: mpsc::Receiver<()>,
    origin: Instant,
    clock: Arc<AtomicBool>,
) -> Result<()> {
    let mut failed = None;
    loop {
        if stop.try_recv() != Err(mpsc::TryRecvError::Empty) {
            return Ok(());
        }
        let request = current();
        let active = request.is_some_and(|r| r.active(utc(&clock)));
        let run = request.map(|r| r.run);
        poll_session(run, active, &mut failed, &latest, Path::new(DIRTY), |run| {
            session(h, &latest, &stop, origin, run, &clock)
        })?;
        if stop.recv_timeout(Duration::from_secs(1)) != Err(mpsc::RecvTimeoutError::Timeout) {
            return Ok(());
        }
    }
}

fn poll_session(
    request: Option<u64>,
    active: bool,
    failed: &mut Option<u64>,
    latest: &Latest,
    dirty: &Path,
    run_session: impl FnOnce(u64) -> Result<()>,
) -> Result<()> {
    // Latch setup failures until the next off → on transition. In particular
    // a dead or occupied UART must never cause a power cycling loop.
    let Some(run) = request else {
        *failed = None;
        *latest.lock().unwrap() = reading(Status::Disabled);
        return Ok(());
    };
    // The schedule never clears a latched failure: only the owner's next
    // start does. A pause keeps the fault on screen.
    if !active {
        if *failed != Some(run) {
            *latest.lock().unwrap() = paused(run);
        }
        return Ok(());
    }
    if *failed != Some(run) {
        *failed = None;
        *latest.lock().unwrap() = Reading {
            pm25_run: Some(run),
            ..reading(Status::Preparing)
        };
        if let Err(e) = run_session(run) {
            if dirty.try_exists()? {
                // A failed off is a supervision failure, not a sensor fault.
                return Err(e);
            }
            air_journal::report!("PM2.5 unavailable: {e}");
            let mut fault = reading(Status::Abnormal);
            fault.pm25_run = Some(run);
            fault.error = Some("pm25_unavailable");
            *latest.lock().unwrap() = fault;
            *failed = Some(run);
        }
    }
    Ok(())
}

fn session(
    h: Owner,
    latest: &Latest,
    stop: &mpsc::Receiver<()>,
    origin: Instant,
    run: u64,
    clock: &AtomicBool,
) -> Result<()> {
    let mut sensor = acquire(h)?;
    let requested =
        || stop.try_recv() == Err(mpsc::TryRecvError::Empty) && wanted(clock) == Some(run);
    let result = with_power(
        Path::new(DIRTY),
        h,
        |on| switch(h, on),
        requested,
        || {
            let mut stream = Stream::new(run);
            let start = Instant::now();
            *latest.lock().unwrap() = stream.current;
            while requested() {
                h.check()?;
                let Some(r) = stream.read_current(&mut sensor, origin, start, requested) else {
                    break;
                };
                *latest.lock().unwrap() = r;
                if r.error.is_some()
                    && stop.recv_timeout(Duration::from_millis(100))
                        != Err(mpsc::RecvTimeoutError::Timeout)
                {
                    break;
                }
            }
            Ok(())
        },
    );
    drop(sensor);
    *latest.lock().unwrap() = reading(Status::Disabled);
    result
}

pub(super) struct Worker {
    latest: Latest,
    stop: Option<mpsc::Sender<()>>,
    handle: Option<thread::JoinHandle<bool>>,
    last_frame: Option<(u64, Option<u64>)>,
    last_utc: Option<u64>,
    trusted_since: Option<u64>,
    /// Set by each cycle: the night schedule needs a trusted date.
    clock: Arc<AtomicBool>,
}

impl Worker {
    pub(super) fn start(
        owner: Option<Handoff>,
        dev: bool,
        appliance: bool,
        origin: Instant,
    ) -> Result<Self> {
        let mut worker = Self {
            latest: Arc::new(Mutex::new(reading(Status::Disabled))),
            stop: None,
            handle: None,
            last_frame: None,
            last_utc: None,
            trusted_since: Some(0),
            clock: Arc::new(AtomicBool::new(false)),
        };
        let source = if appliance && owner.is_none() && !dev && Path::new(ARMED).is_file() {
            // Do not open the UART or touch the rails until the user opts in.
            // Failure of optional hardware must not stop the other four channels.
            match appliance_owner().and_then(|h| {
                preflight(h)?;
                Ok(h)
            }) {
                Ok(h) => Some(h),
                Err(e) => {
                    air_journal::report!("PM2.5 preflight: {e}");
                    None
                }
            }
        } else {
            owner
                .filter(|_| dev && std::env::var("LOCAL_AIR_PM25_GUARD").as_deref() == Ok("1"))
                .map(Owner::Development)
        };
        if let Some(h) = source {
            h.check()?;
            if (matches!(h, Owner::Development(_)) && !Path::new("armed").is_file())
                || Path::new(DIRTY).try_exists()?
            {
                return Err("PM2.5 recovery not ready".into());
            }
            let (tx, rx) = mpsc::channel();
            let latest = Arc::clone(&worker.latest);
            let clock = Arc::clone(&worker.clock);
            worker.stop = Some(tx);
            worker.handle = Some(thread::Builder::new().name("pm25".into()).spawn(move || {
                if let Err(e) = run(h, latest, rx, origin, clock) {
                    air_journal::report!("PM2.5 requires supervisor cleanup: {e}");
                    return false;
                }
                true
            })?);
            if matches!(h, Owner::Appliance(..)) {
                OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .open(READY)?;
            }
        }
        Ok(worker)
    }

    // sampled_ms remains relative to the station origin until the reading
    // is handed to the feed. Wall-clock changes cannot revive stale frames.
    pub(super) fn snapshot(&self, at: u64) -> Result<Reading> {
        if self.handle.as_ref().is_some_and(|t| t.is_finished()) {
            return Err("PM2.5 worker stopped unexpectedly".into());
        }
        let mut r = *self.latest.lock().unwrap();
        r.age_ms = r.sampled_ms.and_then(|t| at.checked_sub(t));
        if r.status == Status::Collecting && r.age_ms.is_none_or(|age| age >= r.stale_after_ms) {
            r.status = Status::Stale;
            r.raw = None;
            r.value = None;
            r.error = Some("poll_stalled");
        }
        Ok(r)
    }

    pub(super) fn for_cycle(
        &mut self,
        tick: u64,
        stamp: Stamp,
        request: Option<u64>,
    ) -> Result<(Reading, Option<f32>)> {
        self.clock
            .store(stamp.persisted().is_some(), Ordering::Relaxed);
        let mut r = self.snapshot(tick)?;
        // Freeze the same display profile as the other channels. The UART
        // can still be blocked on a read from the previous run.
        if self.handle.is_some() || r.pm25_run.is_some() {
            r = for_request(r, request);
        }
        // The UART can receive frames between the last bad poll and the
        // first good one. Only date frames acquired after that good poll.
        let Some(at) = stamp.persisted() else {
            self.trusted_since = None;
            r.sampled_ms = None;
            return Ok((r, None));
        };
        let since = *self.trusted_since.get_or_insert(tick);
        let mut fresh = None;
        // A UART frame may survive several polls, including a failed read.
        // Assign its UTC time only once. Never promote an undated frame on
        // recovery or give a duplicate a new timestamp because of clock drift.
        r.sampled_ms = match (r.sampled_ms, r.age_ms) {
            (Some(t), Some(age)) if t > since => match self.last_frame {
                Some((prev, wall)) if prev == t => wall,
                _ => {
                    // A small correction can move the frame's UTC backwards
                    // even when the station's own timestamp increased.
                    let wall = at
                        .checked_sub(age)
                        .filter(|&ms| self.last_utc.is_none_or(|last| ms > last));
                    self.last_frame = Some((t, wall));
                    if wall.is_some() {
                        self.last_utc = wall;
                        fresh = r.value;
                    }
                    wall
                }
            },
            _ => None,
        };
        Ok((r, fresh))
    }

    pub(super) fn stop(&mut self) -> Result<()> {
        self.stop.take(); // disconnect, including during an idle wait
        if let Some(t) = self.handle.take() {
            let end = Instant::now() + Duration::from_secs(5);
            while !t.is_finished() {
                if Instant::now() >= end {
                    return Err("PM2.5 stop timed out".into());
                }
                thread::sleep(Duration::from_millis(20));
            }
            if !matches!(t.join(), Ok(true)) {
                return Err("PM2.5 stop failed".into());
            }
        }
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Early returns from station also release the port before its lock.
        if let Err(e) = self.stop() {
            air_journal::report!("PM2.5 teardown: {e}");
        }
    }
}

#[cfg(test)]
mod tests;
