//! Optional CGS1 PM2.5. Both development and autonomous sessions require
//! an independent recovery path before any power or pin change.
use super::{
    clock::Stamp,
    probe::{self, Handoff},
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
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const TTY: &str = "/dev/ttyS2";
const RDEV: u64 = 0x442;
const POWER: &str = "/sys/devices/pwm-pm25.28/enable";
const RESET: &str = "/sys/devices/pwm-sensor.27/pm25_rst";
const DIRTY: &str = "pm25.dirty";
const IO: &str = "/usr/bin/io";

pub(super) fn requested(snapshot: Option<&[u8]>) -> Option<u64> {
    #[derive(serde::Deserialize)]
    struct OptIn {
        version: u8,
        pm25_enabled: bool,
        #[serde(default)]
        pm25_run: u64,
    }
    let p: OptIn = serde_json::from_slice(snapshot?).ok()?;
    (p.version == 1 && p.pm25_enabled).then_some(p.pm25_run)
}

pub(super) fn settings() -> Option<u64> {
    requested(super::profile::read(Path::new(super::profile::DISPLAY), 0).as_deref())
}

// This exact device tree is shared with the backed-up factory 4.1.8_0287.
// GPIO1C2/3 are shared with SDMMC0. Never switch them on another layout.
fn board(dt: &Path) -> Result<()> {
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
    Appliance(u64),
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

fn appliance_owner() -> Result<Owner> {
    let cwd = std::env::current_dir()?;
    if cwd.parent() != Some(Path::new("/tmp"))
        || std::env::current_exe()? != Path::new(device_paths::STATION)
    {
        return Err("unexpected appliance location".into());
    }
    Ok(Owner::Appliance(session_inode(
        &cwd,
        Path::new("/tmp/air-appliance/session"),
        0,
    )?))
}

impl Owner {
    fn check(self) -> Result<()> {
        match self {
            Self::Development(h) => h.check(Path::new("/proc")),
            Self::Appliance(ino) => match appliance_owner()? {
                Self::Appliance(active) if active == ino => Ok(()),
                _ => Err("PM2.5 appliance session changed".into()),
            },
        }
    }

    fn handoff(self) -> Option<Handoff> {
        match self {
            Self::Development(h) => Some(h),
            Self::Appliance(_) => None,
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
    board(Path::new("/proc/device-tree"))?;
    if Path::new("/sys/devices/2005e000.i2c/i2c-3/3-0061/scd30_co2").try_exists()? {
        return Err("unsupported SCD30 board".into());
    }
    for path in [POWER, RESET, IO] {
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
        Owner::Appliance(ino) => format!("appliance {ino}\n"),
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

fn switch(h: Owner, on: bool) -> Result<()> {
    let lock = ticket(Path::new(DIRTY), h, Duration::from_millis(800))?;
    available(h)?;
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
    // PM25API::staticPowerOff, powerOn. Do not toggle the shared sensor rail.
    for node in [POWER, RESET] {
        h.check()?;
        OpenOptions::new()
            .write(true)
            .open(node)?
            .write_all(if on { b"1\n" } else { b"0\n" })?;
    }
    h.check()?;
    mux(on, &lock)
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
    preflight(h)?;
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
        polls: 0,
        failures: 0,
        error: None,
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

fn run(h: Owner, latest: Latest, stop: mpsc::Receiver<()>, origin: Instant) -> Result<()> {
    let mut failed = None;
    loop {
        if stop.try_recv() != Err(mpsc::TryRecvError::Empty) {
            return Ok(());
        }
        poll_session(settings(), &mut failed, &latest, Path::new(DIRTY), |run| {
            session(h, &latest, &stop, origin, run)
        })?;
        if stop.recv_timeout(Duration::from_secs(1)) != Err(mpsc::RecvTimeoutError::Timeout) {
            return Ok(());
        }
    }
}

fn poll_session(
    request: Option<u64>,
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
            eprintln!("PM2.5 unavailable: {e}");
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
) -> Result<()> {
    let mut sensor = acquire(h)?;
    let requested = || stop.try_recv() == Err(mpsc::TryRecvError::Empty) && settings() == Some(run);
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
                    eprintln!("PM2.5 preflight: {e}");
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
            worker.stop = Some(tx);
            worker.handle = Some(thread::Builder::new().name("pm25".into()).spawn(move || {
                if let Err(e) = run(h, latest, rx, origin) {
                    eprintln!("PM2.5 requires supervisor cleanup: {e}");
                    return false;
                }
                true
            })?);
            if matches!(h, Owner::Appliance(_)) {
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
            eprintln!("PM2.5 teardown: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::frames::PM;

    const HANDOFF: Handoff = Handoff {
        watchdog: 2,
        watchdog_start: 3,
        app: 4,
        app_start: 5,
    };

    const H: Owner = Owner::Development(HANDOFF);

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("pm25-{}-{name}", std::process::id()))
    }

    #[test]
    fn a_restart_between_worker_polls_retries_a_failed_setup_exactly_once() {
        let dirty = scratch("missed-off");
        let latest = Arc::new(Mutex::new(reading(Status::Disabled)));
        let mut failed = None;
        let mut attempts = Vec::new();
        for run in [5, 5, 6, 6] {
            poll_session(Some(run), &mut failed, &latest, &dirty, |id| {
                attempts.push(id);
                Err("occupied UART".into())
            })
            .unwrap();
            let fault = *latest.lock().unwrap();
            assert_eq!(fault.status, Status::Abnormal);
            assert_eq!(fault.pm25_run, Some(run));
            assert!(!fault.powered);
        }
        assert_eq!(attempts, [5, 6]);
    }

    #[test]
    fn late_frames_never_enter_a_disabled_or_restarted_cycle() {
        let mut worker = Worker::start(None, false, false, Instant::now()).unwrap();
        let sample = pm25::decode(&PM).unwrap();
        let frame = |run, tick| Stream::new(run).sample(Duration::from_secs(1), tick, Ok(sample));
        *worker.latest.lock().unwrap() = frame(3, 10_000);
        let stamp = |tick| Stamp::confirmed(1_797_336_000_000 + tick);
        for (request, status, tick) in [
            (None, Status::Disabled, 10_500),
            (Some(4), Status::Preparing, 12_500),
        ] {
            let (current, fresh) = worker.for_cycle(tick, stamp(tick), request).unwrap();
            assert_eq!(current.status, status);
            assert_eq!(current.pm25_run, request);
            assert_eq!(
                (current.value, current.raw, current.sampled_ms, fresh),
                (None, None, None, None)
            );
            assert_eq!(current.fresh_value(current.age_ms), None);
        }
        *worker.latest.lock().unwrap() = frame(4, 14_000);
        let (current, fresh) = worker.for_cycle(14_500, stamp(14_500), Some(4)).unwrap();
        assert_eq!(current.pm25_run, Some(4));
        assert_eq!(current.status, Status::Collecting);
        assert_eq!(current.sampled_ms, Some(stamp(14_000).ms));
        assert_eq!(fresh, Some(sample.corrected_ug_m3));
        assert_eq!(serde_json::to_value(current).unwrap()["pm25_run"], 4);

        // A read from run 4 completes after another quick off/on. Keep the
        // quarter's CO2 but only store PM2.5 from the new run.
        crate::supervisor::shutdown::fixture("pm-restart-quarter", |_, dir| {
            use crate::history::{
                archive::{Archive, STEP as QUARTER},
                Window,
            };
            let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            for (tick, run, request, co2) in [
                (QUARTER - 2_000, 4, None, 770.),
                (QUARTER, 4, Some(5), 780.),
                (2 * QUARTER, 5, Some(5), 790.),
            ] {
                *worker.latest.lock().unwrap() = frame(run, tick - 500);
                let (current, fresh) = worker.for_cycle(tick, stamp(tick), request).unwrap();
                assert_eq!(current.pm25_run, request);
                db.accept_with_pm(stamp(tick).ms, [Some(co2), None, None, None], fresh)
                    .unwrap();
            }
            let day = db.history(stamp(2 * QUARTER).ms, Window::Day).unwrap();
            assert!(day["sensors"]["pm25"][94].is_null());
            assert_eq!(day["sensors"]["co2"][94], 780.);
            assert_eq!(
                day["sensors"]["pm25"][95].as_f64(),
                Some(f64::from(sample.corrected_ug_m3))
            );
            assert_eq!(day["sensors"]["co2"][95], 790.);
        });
    }

    #[test]
    fn invalid_calibration_blocks_pm_until_disabled_and_reenabled() {
        let dir = scratch("calibration");
        fs::create_dir(&dir).unwrap();
        let config = dir.join("pm25_calibrate");
        let dirty = dir.join(DIRTY);
        assert_eq!(calibration(&config).unwrap(), pm25::Calibration::default());
        fs::create_dir(&config).unwrap();
        assert!(calibration(&config).is_err());
        fs::remove_dir(&config).unwrap();
        fs::write(&config, "2.5\n").unwrap();

        let latest = Arc::new(Mutex::new(reading(Status::Disabled)));
        let mut failed = None;
        let mut powered = Vec::new();
        {
            let mut poll = |enabled: bool| {
                poll_session(enabled.then_some(0), &mut failed, &latest, &dirty, |run| {
                    let factor = calibration(&config)?;
                    with_power(
                        &dirty,
                        H,
                        |on| {
                            powered.push(on);
                            Ok(())
                        },
                        || true,
                        || {
                            let sample = factor.decode(&PM).map_err(uart::Error::Particle);
                            *latest.lock().unwrap() =
                                Stream::new(run).sample(Duration::from_secs(1), 1000, sample);
                            Ok(())
                        },
                    )
                })
                .unwrap();
                *latest.lock().unwrap()
            };
            let fault = poll(true);
            assert_eq!(fault.status, Status::Abnormal);
            assert_eq!(fault.error, Some("pm25_unavailable"));
            assert!(!fault.powered);
            assert_eq!(
                (fault.raw, fault.value, fault.sampled_ms),
                (None, None, None)
            );
            assert!(!dirty.exists());

            fs::write(&config, "2\n").unwrap();
            assert_eq!(poll(true).status, Status::Abnormal);
            assert_eq!(poll(false).status, Status::Disabled);
            let recovered = poll(true);
            assert_eq!(recovered.status, Status::Collecting);
            assert_eq!(recovered.error, None);
            assert_eq!(recovered.raw, Some(6.0));
            assert!((recovered.value.unwrap() - 16.9752).abs() < 0.0001);
        }
        assert_eq!(powered, [false, true, false]);
        assert!(!dirty.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn appliance_recovery_requires_private_current_session_and_matching_ticket() {
        use std::os::unix::fs::{symlink, DirBuilderExt, PermissionsExt};
        let base = scratch("owner");
        let dir = base.join("air-station.D0r2k9");
        let active = base.join("session");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .unwrap();
        let uid = fs::metadata(&dir).unwrap().uid();
        fs::write(&active, format!("{}\n", dir.display())).unwrap();
        let check = || session_inode(&dir, &active, uid);
        assert!(check().is_err());
        let marker = dir.join(ARMED);
        symlink(&active, &marker).unwrap();
        assert!(check().is_err());
        fs::remove_file(&marker).unwrap();
        File::create(&marker).unwrap();
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
        let ino = check().unwrap();
        let pm = Owner::Appliance(ino);
        let path = dir.join(DIRTY);
        arm(&path, pm).unwrap();
        assert!(ticket(&path, H, Duration::ZERO).is_err());
        assert!(ticket(&path, Owner::Appliance(ino + 1), Duration::ZERO).is_err());
        ticket(&path, pm, Duration::ZERO).unwrap();
        fs::remove_file(&path).unwrap();
        let mut actions = vec![];
        with_power(
            &path,
            pm,
            |on| {
                let _lock = ticket(&path, pm, Duration::ZERO)?;
                actions.push(on);
                Ok(())
            },
            || true,
            || Ok(()),
        )
        .unwrap();
        assert_eq!(actions, [false, true, false]);
        assert!(!path.exists());
        fs::write(&active, "/tmp/air-station.other1\n").unwrap();
        assert!(check().is_err());
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn only_explicit_profile_enables_pm() {
        assert_eq!(requested(None), None);
        for json in [
            "{",
            "{}",
            r#"{"version":1,"pm25_enabled":"true"}"#,
            r#"{"version":1,"pm25_enabled":false}"#,
            r#"{"version":2,"pm25_enabled":true}"#,
            r#"{"version":1,"pm25_enabled":false,"pm25_enabled":true}"#,
        ] {
            assert_eq!(requested(Some(json.as_bytes())), None);
        }
        assert_eq!(
            requested(Some(br#"{"version":1,"manual":640,"pm25_enabled":true}"#)),
            Some(0)
        );
        assert_eq!(
            requested(Some(br#"{"version":1,"pm25_enabled":true,"pm25_run":3}"#)),
            Some(3)
        );
        assert_eq!(
            requested(Some(br#"{"version":1,"pm25_enabled":true,"pm25_run":-1}"#)),
            None
        );
        for (h, dev) in [(None, false), (None, true), (Some(HANDOFF), false)] {
            let w = Worker::start(h, dev, false, Instant::now()).unwrap();
            assert!(w.handle.is_none());
            assert_eq!(w.snapshot(1000).unwrap().status, Status::Disabled);
        }
    }

    #[test]
    fn off_on_off_and_partial_failures_keep_a_recoverable_ticket() {
        for failure in 0..=4 {
            let path = scratch("power");
            let mut steps = Vec::new();
            let result = with_power(
                &path,
                H,
                |on| {
                    let _lock = ticket(&path, H, Duration::ZERO)?;
                    steps.push(on);
                    if steps.len() == failure {
                        return Err("failed operation".into());
                    }
                    Ok(())
                },
                || true,
                || {
                    if failure == 4 {
                        Err("read error".into())
                    } else {
                        Ok(())
                    }
                },
            );
            assert_eq!(result.is_err(), failure != 0);
            if failure == 1 {
                assert_eq!(steps, [false, false]);
            } else {
                assert_eq!(steps, [false, true, false]);
            }
            assert_eq!(path.exists(), failure == 3);
            if failure == 3 {
                ticket(&path, H, Duration::ZERO).unwrap();
                fs::remove_file(path).unwrap();
            }
        }
    }

    #[test]
    fn cancelled_power_up_skips_uart_and_pins() {
        let path = scratch("cancel");
        with_power(
            &path,
            H,
            |on| {
                assert!(!on);
                Ok(())
            },
            || false,
            || panic!("cancelled"),
        )
        .unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn recovery_never_races_a_helper_or_reuses_another_handoff() {
        let path = scratch("ticket");
        arm(&path, H).unwrap();
        assert!(arm(&path, H).is_err());
        let other = Owner::Development(Handoff {
            app_start: 6,
            ..HANDOFF
        });
        assert!(ticket(&path, other, Duration::ZERO).is_err());
        let inherited = ticket(&path, H, Duration::ZERO)
            .unwrap()
            .try_clone()
            .unwrap();
        assert!(ticket(&path, H, Duration::ZERO).is_err());
        drop(inherited);
        ticket(&path, H, Duration::ZERO).unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn errors_do_not_extend_freshness_or_duplicate_history() {
        let mut w = Worker::start(None, false, false, Instant::now()).unwrap();
        let mut s = Stream::new(0);
        let bad = || Err(uart::Error::Particle(pm25::Error::Checksum));
        let t = Duration::from_secs;
        assert_eq!(s.sample(t(29), 29_000, bad()).status, Status::Preparing);
        assert_eq!(s.sample(t(30), 30_000, bad()).status, Status::Abnormal);
        let sample = pm25::decode(&PM).unwrap();
        let r = s.sample(t(31), 31_000, Ok(sample));
        assert_eq!(r.raw, Some(sample.raw_ug_m3));
        *w.latest.lock().unwrap() = r;
        let (first, value) = w
            .for_cycle(31_000, Stamp::confirmed(51_000), Some(0))
            .unwrap();
        assert_eq!(value, Some(sample.corrected_ug_m3));
        assert_eq!(first.sampled_ms, Some(51_000));
        let r = s.sample(t(32), 32_000, bad());
        assert_eq!(r.error, Some("checksum"));
        assert_eq!(r.sampled_ms, Some(31_000));
        *w.latest.lock().unwrap() = r;
        let (same, value) = w
            .for_cycle(32_000, Stamp::confirmed(52_002), Some(0))
            .unwrap();
        assert!(value.is_none());
        assert_eq!(same.sampled_ms, first.sampled_ms);
        assert_eq!(w.snapshot(30_999).unwrap().value, None);
        assert_eq!(w.snapshot(36_999).unwrap().age_ms, Some(5999));
        let stale = w.snapshot(37_000).unwrap();
        assert_eq!(
            (stale.status, stale.value, stale.raw),
            (Status::Stale, None, None)
        );
        for n in 33..=37 {
            s.sample(t(n), n * 1000, bad());
        }
        assert_eq!(s.current.status, Status::Abnormal);
        assert_eq!(
            s.sample(t(38), 38_000, Ok(sample)).status,
            Status::Collecting
        );
        *w.latest.lock().unwrap() = s.current;
        let invalid = Stamp {
            ms: 58_000,
            trusted: false,
        };
        for (tick, stamp) in [(38_000, invalid), (39_000, Stamp::confirmed(59_000))] {
            let (undated, fresh) = w.for_cycle(tick, stamp, Some(0)).unwrap();
            assert!(undated.sampled_ms.is_none() && fresh.is_none());
            assert_eq!(undated.value, Some(sample.corrected_ug_m3));
        }
        *w.latest.lock().unwrap() = s.sample(t(40), 40_000, Ok(sample));
        let (_, fresh) = w
            .for_cycle(40_000, Stamp::confirmed(60_000), Some(0))
            .unwrap();
        assert_eq!(fresh, Some(sample.corrected_ug_m3));
    }

    #[test]
    fn new_frames_require_increasing_utc_even_after_an_undated_frame() {
        let mut w = Worker::start(None, false, false, Instant::now()).unwrap();
        let mut s = Stream::new(0);
        let sample = pm25::decode(&PM).unwrap();
        let mut frame = |ms| s.sample(Duration::from_millis(ms), ms, Ok(sample));
        *w.latest.lock().unwrap() = frame(31_000);
        let (first, _) = w
            .for_cycle(31_000, Stamp::confirmed(51_000), Some(0))
            .unwrap();
        assert_eq!(first.sampled_ms, Some(51_000));

        // The station progresses, but the two new frames would be dated
        // 50_100 and 51_000. A later poll must not re-date the second frame.
        for (sampled, tick, utc) in [(32_000, 33_000, 51_100), (34_000, 35_000, 52_000)] {
            *w.latest.lock().unwrap() = frame(sampled);
            let (r, fresh) = w.for_cycle(tick, Stamp::confirmed(utc), Some(0)).unwrap();
            assert_eq!((r.sampled_ms, fresh), (None, None));
            assert_eq!(r.value, Some(sample.corrected_ug_m3));
            assert_eq!(r.age_ms, Some(1_000));
        }
        let (same, fresh) = w
            .for_cycle(37_000, Stamp::confirmed(57_000), Some(0))
            .unwrap();
        assert_eq!((same.sampled_ms, fresh), (None, None));
        *w.latest.lock().unwrap() = frame(38_000);
        let (next, fresh) = w
            .for_cycle(39_000, Stamp::confirmed(59_000), Some(0))
            .unwrap();
        assert_eq!(next.sampled_ms, Some(58_000));
        assert_eq!(fresh, Some(sample.corrected_ug_m3));
    }

    #[test]
    fn recovery_waits_for_a_frame_after_the_first_trusted_poll() {
        let mut w = Worker::start(None, false, false, Instant::now()).unwrap();
        let mut s = Stream::new(0);
        let sample = pm25::decode(&PM).unwrap();
        let mut frame = |ms| s.sample(Duration::from_millis(ms), ms, Ok(sample));
        *w.latest.lock().unwrap() = frame(31_000);
        w.for_cycle(31_000, Stamp::confirmed(51_000), Some(0))
            .unwrap();
        let bad = Stamp {
            ms: 53_000,
            trusted: false,
        };
        let (held, fresh) = w.for_cycle(33_000, bad, Some(0)).unwrap();
        assert_eq!((held.sampled_ms, fresh), (None, None));

        // This frame first becomes visible when UTC returns. It belongs
        // to the gap even if the UART and recovery have the same tick.
        for (sampled, tick) in [(34_000, 35_000), (35_000, 37_000)] {
            *w.latest.lock().unwrap() = frame(sampled);
            let (r, fresh) = w
                .for_cycle(tick, Stamp::confirmed(tick + 20_000), Some(0))
                .unwrap();
            assert_eq!((r.sampled_ms, fresh), (None, None));
            assert_eq!(r.status, Status::Collecting);
            assert_eq!(r.value, Some(sample.corrected_ug_m3));
            assert_eq!(r.age_ms, Some(tick - sampled));
        }
        *w.latest.lock().unwrap() = frame(38_000);
        let (r, fresh) = w
            .for_cycle(39_000, Stamp::confirmed(59_000), Some(0))
            .unwrap();
        assert_eq!(r.sampled_ms, Some(58_000));
        assert_eq!(fresh, Some(sample.corrected_ug_m3));
    }

    #[test]
    fn read_only_uart_releases_the_port_for_the_next_session() {
        use rustix::pty::{self, OpenptFlags};
        let master = pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        pty::grantpt(&master).unwrap();
        pty::unlockpt(&master).unwrap();
        let name = pty::ptsname(&master, Vec::new()).unwrap();
        let mut writer = File::from(master);
        for run in 1..=2 {
            let slave = open(
                name.as_c_str(),
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY,
                Mode::empty(),
            )
            .unwrap();
            let mut reader = uart::Particles::new(slave.into()).unwrap();
            let mut stream = Stream::new(run);
            let start = Instant::now();
            writer.write_all(&PM).unwrap();
            if run == 1 {
                assert!(stream
                    .read_current(&mut reader, start, start, || false)
                    .is_none());
                assert_eq!(stream.current.polls, 0);
                assert_eq!(stream.current.status, Status::Preparing);
            } else {
                let reading = stream
                    .read_current(&mut reader, start, start, || true)
                    .unwrap();
                assert_eq!(reading.pm25_run, Some(run));
                assert_eq!(reading.polls, 1);
                assert_eq!(
                    reading.value,
                    Some(pm25::decode(&PM).unwrap().corrected_ug_m3)
                );
            }
        }
    }

    #[test]
    fn stop_interrupts_an_idle_reader() {
        let mut worker = Worker::start(None, false, false, Instant::now()).unwrap();
        let (tx, rx) = mpsc::channel();
        worker.stop = Some(tx);
        worker.handle = Some(thread::spawn(move || {
            rx.recv_timeout(Duration::from_secs(10)) == Err(mpsc::RecvTimeoutError::Disconnected)
        }));
        worker.stop().unwrap();
    }
}
