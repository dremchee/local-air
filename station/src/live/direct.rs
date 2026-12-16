//! One transaction per physical sampling cycle. No polling of SnowApp or its database.
use super::clock::{Boot, Recovery, Stamp};
use super::voc::Progress;
use super::{battery, create, device, heat, insert, particles, probe, text, Point, Result};
use crate::{
    history::archive::{Archive, Values, CHANNELS},
    sensors::{s8, trh, tvoc, uart},
    supervisor::shutdown::Session,
};
use rusqlite::{params, Connection};

mod runner;
use std::{
    env, fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(super) const BUS: &str = "/sys/devices/2005e000.i2c/i2c-3";
const PERIOD: Duration = Duration::from_secs(2);

pub(super) fn now_ms() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

fn prepare(db: &Connection, start: u64, seconds: u64) -> Result<()> {
    db.execute_batch("CREATE TABLE capture (
        source TEXT NOT NULL CHECK(source='direct'), started_ms INTEGER NOT NULL,
        duration_s INTEGER NOT NULL, period_ms INTEGER NOT NULL, finished_ms INTEGER
    ) STRICT;
    CREATE TABLE faults (at_ms INTEGER NOT NULL, sensor TEXT NOT NULL, reason TEXT NOT NULL) STRICT;")?;
    db.execute(
        "INSERT INTO capture VALUES ('direct',?,?,?,NULL)",
        params![start, seconds, PERIOD.as_millis() as u64],
    )?;
    Ok(())
}

struct Cycle {
    at: u64,
    climate: io::Result<(trh::Sample, trh::DeviceState)>,
    voc: io::Result<tvoc::Reading>,
    co2: std::result::Result<s8::Reading, uart::Error>,
}

struct Recorder {
    offsets: air_offsets::Offsets,
    filter: trh::Filter,
    heat_restored_after_s: Option<u64>,
    checkpoint_due: bool,
    climate_run: u32,
    previous: Option<u64>,
    failures: [u8; 3],
    raw: Values,
}

impl Recorder {
    fn new(seed: trh::Heat) -> Self {
        Self {
            offsets: air_offsets::Offsets::default(),
            filter: trh::Filter::new(seed),
            heat_restored_after_s: None,
            checkpoint_due: false,
            climate_run: 0,
            previous: None,
            failures: [0; 3],
            raw: [None; 4],
        }
    }

    // Pin one committed profile before the clock and the slower I/O. A
    // settings edit during this cycle belongs to the next observation.
    fn begin_observation(
        &mut self,
        profile: Option<(&Path, u32)>,
        time: impl FnOnce(Option<&[u8]>) -> Stamp,
    ) -> Stamp {
        let bytes = profile.and_then(|(path, uid)| super::profile::read(path, uid));
        let stamp = time(bytes.as_deref());
        self.offsets = if stamp.trusted && crate::archive::quarter_candidate(stamp.ms) {
            super::profile::offsets(bytes.as_deref())
        } else {
            air_offsets::Offsets::default()
        };
        stamp
    }

    fn archive_cycle(
        &mut self,
        archive: &mut Archive,
        at: u64,
        values: Values,
        pm: Option<f32>,
    ) -> Result<bool> {
        archive.accept_station(at, values, pm, self.offsets, self.heat())
    }

    fn store_station(
        &mut self,
        archive: &mut Archive,
        stamp: Stamp,
        values: Values,
        pm: Option<f32>,
    ) -> Result<bool> {
        if stamp.trusted {
            return self.archive_cycle(archive, stamp.ms, values, pm);
        }
        // Only the last confirmed sample can be saved here. Clearing the
        // pending slot also prevents bridging a gap on clock recovery.
        archive.interrupt()?;
        Ok(false)
    }

    // Both triggers are one-shot. Keep the request until a trusted sample
    // can be saved, using the freshest measurement available on retry.
    fn checkpoint_cycle(
        &mut self,
        archive: &mut Archive,
        trusted: bool,
        requested: bool,
    ) -> Result<()> {
        self.checkpoint_due |= requested;
        if trusted && self.checkpoint_due {
            self.checkpoint_due = soft_busy(archive.checkpoint(), "checkpoint")?.is_none();
        }
        Ok(())
    }

    fn commit(&mut self, db: &mut Connection, c: Cycle) -> Result<Values> {
        self.process(Some(db), c, true)
    }

    #[cfg(test)]
    fn station_cycle(
        &mut self,
        seed: &mut super::station::HeatSeed,
        stamp: Stamp,
        cycle: Cycle,
        progress: Progress,
    ) -> Result<Values> {
        self.restore_heat(seed, stamp.persisted(), &cycle.climate);
        self.process(None, cycle, progress == Progress::Ready)
    }

    /// The saved heat estimate is primed once, on the first climate sample.
    fn restore_heat(
        &mut self,
        seed: &mut super::station::HeatSeed,
        now_ms: Option<u64>,
        climate: &io::Result<(trh::Sample, trh::DeviceState)>,
    ) {
        if let Ok((sample, state)) = climate {
            if let Some((filter, age)) = seed.take_filter(now_ms, *sample, *state) {
                self.filter = filter;
                self.heat_restored_after_s = Some(age);
            }
        }
    }

    /// TRHRunner processing: heat filter and the 20-sample warm-up.
    fn climate(
        &mut self,
        r: io::Result<(trh::Sample, trh::DeviceState)>,
    ) -> std::result::Result<[Point; 2], String> {
        match r {
            Ok((sample, state)) => {
                let r = self.filter.update(sample, state);
                self.climate_run += 1;
                let ready = self.climate_run >= 20;
                Ok([
                    Point {
                        sensor: "temperature",
                        raw: sample.milli_celsius as f32 / 1000.0,
                        value: r.celsius,
                        unit: "°C",
                        ready,
                    },
                    Point {
                        sensor: "humidity",
                        raw: sample.milli_percent as f32 / 1000.0,
                        value: r.relative_percent,
                        unit: "%",
                        ready,
                    },
                ])
            }
            Err(e) => {
                self.climate_run = 0;
                Err(e.to_string())
            }
        }
    }

    fn heat(&self) -> Option<trh::Heat> {
        (self.climate_run > 0).then(|| self.filter.heat())
    }

    fn process(
        &mut self,
        db: Option<&mut Connection>,
        c: Cycle,
        voc_ready: bool,
    ) -> Result<Values> {
        let at = c.at;
        if let Some(last) = self.previous {
            if at <= last {
                return Err("device clock moved backwards".into());
            }
            if at - last > 3000 {
                self.climate_run = 0;
            }
        }
        let diagnostic = db.is_some();
        let tx = db.map(Connection::transaction).transpose()?;
        let mut points = Vec::with_capacity(4);
        let mut errors = [None, None, None];
        match self.climate(c.climate) {
            Ok(pair) => points.extend(pair),
            Err(e) => errors[0] = Some(e),
        }
        match voc_point(c.voc, voc_ready) {
            Ok(p) => points.push(p),
            Err(e) => errors[1] = Some(e),
        }
        match co2_point(c.co2) {
            Ok(p) => points.push(p),
            Err(e) => errors[2] = Some(e),
        }
        for (i, error) in errors.into_iter().enumerate() {
            if let Some(message) = error {
                let name = ["climate", "tvoc", "co2"][i];
                if let Some(tx) = &tx {
                    tx.execute(
                        "INSERT INTO faults VALUES (?,?,?)",
                        params![at, name, message],
                    )?;
                } else {
                    eprintln!("{name} error: {message}");
                }
                self.failures[i] = self.failures[i].saturating_add(1);
            } else {
                self.failures[i] = 0;
            }
        }
        if let Some(tx) = tx {
            insert(&tx, at, &points)?;
            tx.commit()?;
        }
        self.previous = Some(at);
        if diagnostic && self.failures.iter().any(|&n| n >= 6) {
            return Err("six consecutive sensor errors, returning control".into());
        }
        self.raw = CHANNELS.map(|sensor| points.iter().find(|p| p.sensor == sensor).map(|p| p.raw));
        Ok(CHANNELS.map(|sensor| {
            points
                .iter()
                .find(|p| p.sensor == sensor && p.ready)
                .map(|p| p.value)
        }))
    }
}

/// TVOCRunner processing. The value is usable only after warm-up.
fn voc_point(r: io::Result<tvoc::Reading>, ready: bool) -> std::result::Result<Point, String> {
    r.map(|r| Point {
        sensor: "tvoc",
        raw: r.raw_ppb,
        value: r.ppb,
        unit: "ppb",
        ready,
    })
    .map_err(|e| e.to_string())
}

/// CO2Runner processing.
fn co2_point(
    r: std::result::Result<s8::Reading, uart::Error>,
) -> std::result::Result<Point, String> {
    r.map(|r| Point {
        sensor: "co2",
        raw: r.raw_ppm.into(),
        value: r.ppm,
        unit: "ppm",
        ready: true,
    })
    .map_err(|e| format!("{e:?}"))
}

pub fn record(
    wd: &str,
    wd_start: &str,
    app: &str,
    app_start: &str,
    seconds: u64,
    feed: &super::Feed,
) -> Result<()> {
    if !(60..=3600).contains(&seconds) {
        return Err("expected 60..3600 seconds".into());
    }
    let handoff = probe::handoff(wd, wd_start, app, app_start)?;
    let root = Path::new("/proc");
    handoff.check(root)?;
    let start = now_ms()?;
    let mut recorder = Recorder::new(heat(&text("/data/etc/temp_fix.ini")?, start / 1000)?.1);
    let mut db = create(Path::new("samples.sqlite3"))?;
    prepare(&db, start, seconds)?;
    let bus = Path::new(BUS);
    let mut archive = super::station::if_installed()?;
    let mut sensor = probe::acquire(Some(handoff))?;
    let begin = Instant::now();
    let end = begin + Duration::from_secs(seconds);
    let mut next = begin;
    let mut count = 0;
    while next < end {
        thread::sleep(next.saturating_duration_since(Instant::now()));
        if Instant::now() >= end {
            break;
        }
        handoff.check(root)?;
        if !matches!(
            text("/sys/class/power_supply/battery/status")?.as_str(),
            "Full" | "Charging"
        ) {
            return Err("external power lost".into());
        }
        let at = now_ms()?;
        let climate = trh::read(bus).and_then(|s| {
            device()
                .map(|d| (s, d))
                .map_err(|e| io::Error::other(e.to_string()))
        });
        let voc = tvoc::Correction::default().read(bus);
        handoff.check(root)?;
        let co2 = sensor.sample_with_timeout(Duration::from_millis(1200));
        let values = recorder.commit(
            &mut db,
            Cycle {
                at,
                climate,
                voc,
                co2,
            },
        )?;
        feed.push(
            Stamp::confirmed(at),
            values,
            recorder.raw,
            recorder.failures,
            recorder.climate_run,
            Progress::Ready,
        );
        if let Some(db) = &mut archive {
            if !db.boot_clock_valid(at) {
                return Err("diagnostic clock outside history window".into());
            }
            db.accept(at, values)?;
        }
        if archive.as_ref().is_none_or(|db| !db.quarter_pending()) {
            feed.history_processed(at);
        }
        count += 1;
        writeln!(
            io::stdout().lock(),
            "committed={count} at_ms={at} consecutive_errors={:?}",
            recorder.failures
        )?;
        next += PERIOD;
        while next < Instant::now() {
            next += PERIOD;
        }
    }
    thread::sleep(end.saturating_duration_since(Instant::now()));
    drop(sensor);
    if let Some(a) = &mut archive {
        a.checkpoint()?;
    }
    db.execute("UPDATE capture SET finished_ms=?", [now_ms()?])?;
    Ok(())
}

const APPLIANCE_EXE: &str = device_paths::STATION;

fn parent_pid(proc_root: &Path) -> io::Result<u32> {
    fs::read_to_string(proc_root.join("self/status"))?
        .lines()
        .find_map(|line| line.strip_prefix("PPid:"))
        .and_then(|pid| pid.trim().parse().ok())
        .ok_or_else(|| io::Error::other("missing parent PID"))
}

struct Appliance {
    cwd: PathBuf,
    parent: Option<u32>,
}

impl Appliance {
    fn new(cwd: PathBuf, proc_root: &Path) -> io::Result<Self> {
        let pid = parent_pid(proc_root)?;
        let parent = proc_root.join(pid.to_string());
        let identity = fs::read_link(parent.join("exe"))
            .and_then(|exe| fs::read(parent.join("cmdline")).map(|cmdline| (exe, cmdline)));
        let parent = match identity {
            // The original parent can vanish between reading PPid and opening its files.
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
            Ok((exe, cmdline)) => {
                if cmdline.is_empty() || parent_pid(proc_root)? != pid {
                    None
                } else if exe == Path::new(APPLIANCE_EXE)
                    && cmdline.split(|&b| b == 0).nth(1) == Some(b"--appliance")
                {
                    Some(pid)
                } else if pid == 1 {
                    None
                } else {
                    return Err(io::Error::other("unexpected appliance parent"));
                }
            }
        };
        Ok(Self { cwd, parent })
    }

    fn stopped(&self, proc_root: &Path) -> io::Result<bool> {
        if self.cwd.join("station.stop").try_exists()? {
            return Ok(true);
        }
        let Some(pid) = self.parent else {
            return Ok(true);
        };
        // A reused PID cannot restore the kernel's original parent relationship.
        Ok(parent_pid(proc_root)? != pid)
    }
}

fn pipe_closed(written: io::Result<()>, appliance: bool) -> io::Result<bool> {
    match written {
        Ok(()) => Ok(false),
        Err(e) if appliance && e.kind() == io::ErrorKind::BrokenPipe => Ok(true),
        Err(e) => Err(e),
    }
}

fn station_log(message: fmt::Arguments<'_>, appliance: bool) -> io::Result<bool> {
    if appliance {
        pipe_closed(writeln!(io::stdout().lock(), "{message}"), true)
    } else {
        println!("{message}");
        Ok(false)
    }
}

pub fn station(parent: Option<[&str; 4]>, duration: Option<u64>, feed: &super::Feed) -> Result<()> {
    use super::station as board;
    use rustix::fs::{flock, FlockOperation};
    let owner = parent
        .map(|[wd, t, a, s]| probe::handoff(wd, t, a, s))
        .transpose()?;
    let dev = owner.is_some() && duration.is_none();
    if dev && !Path::new("armed").is_file() {
        return Err("development supervisor is not armed".into());
    }
    if owner.is_some() && duration.is_some_and(|s| !(60..=3600).contains(&s)) {
        return Err("invalid station trial duration".into());
    }
    let mut trial = battery::Trial::configure(dev)?;
    let mut archive = board::if_installed()?.ok_or("run --setup-station first")?;
    let lock = std::fs::File::open(device_paths::ROOT)?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
    let supervised = env::var_os("LOCAL_AIR_SUPERVISED");
    let appliance_child = owner.is_none()
        && duration.is_none()
        && supervised.as_deref().is_some_and(|v| v == "1")
        && env::var_os("LOCAL_AIR_APPLIANCE").is_some_and(|v| v == "1");
    let supervised = supervised.is_some();
    let boot_trial = supervised && owner.is_none() && duration.is_some();
    let session = if owner.is_none() && duration.is_none() {
        Session::configured(supervised)?
    } else {
        None
    };
    let proc_root = Path::new("/proc");
    let appliance = if appliance_child {
        let cwd = env::current_dir()?;
        if session.is_none()
            || env::var_os("LOCAL_AIR_SHUTDOWN_DIR").as_deref() != Some(cwd.as_os_str())
        {
            return Err("appliance child requires its private shutdown working directory".into());
        }
        Some(Appliance::new(cwd, proc_root)?)
    } else {
        None
    };
    let stop_requested = || match &appliance {
        Some(a) => a.stopped(proc_root),
        None => Ok(false),
    };
    let mode = if appliance_child {
        Boot::Appliance {
            rtc_failed: env::var_os("LOCAL_AIR_RTC_FAILED").is_some(),
        }
    } else {
        Boot::Strict
    };
    let Some((seed, warm, mut clock)) = board::startup(&archive, owner, mode, stop_requested)?
    else {
        return archive.checkpoint();
    };
    if station_log(
        format_args!(
            "sensor_power=enabled tvoc_prepare_s={} baseline_verified={}",
            warm.delay().as_secs(),
            matches!(warm, crate::lifecycle::TvocStart::Prepare(_))
        ),
        appliance_child,
    )? || stop_requested()?
    {
        return archive.checkpoint();
    }
    archive.set_sampling(true)?;
    let sensor = probe::acquire(owner)?;
    let mut pm = particles::Worker::start(owner, dev, appliance_child, clock.origin)?;
    let start = Instant::now();
    let until = duration.map(|s| start + Duration::from_secs(s));
    let mut next = start;
    let bus = Path::new(BUS);
    let mut air = runner::Station::new(
        Recorder::new(trh::Heat::default()),
        super::voc::Sensor::new(bus, warm),
        seed,
        start,
    );
    feed.set_compensation(Some(air.compensation()));
    let (runners, probes) = runner::Runners::start(sensor, bus, start)?;
    let mut runners_stalled = false;
    let mut count = 0;
    let mut valid = [0u64; 4];
    let mut shutdown = None;
    let mut appliance_stopped = false;
    let mut recovery = None::<Recovery>;
    let display = appliance_child.then_some((Path::new(super::profile::DISPLAY), 0));
    // Keep ownership of the ports and archive here even if a dev check fails.
    // Errors inside the loop must not bypass the last checkpoint or PM stop.
    let outcome = (|| -> Result<()> {
        while until.is_none_or(|end| next < end) {
            let wake = trial
                .as_ref()
                .and_then(battery::Trial::deadline)
                .map_or(next, |deadline| next.min(start + deadline));
            // Sensor results arrive on their own schedules and are published
            // at once. This cycle only reads the current values.
            air.pump(feed, &archive, &probes, &runners, wake);
            if until.is_some_and(|end| Instant::now() >= end)
                || (dev && Path::new("dev.stop").exists())
                || (boot_trial && Path::new("station.stop").exists())
            {
                break;
            }
            if stop_requested()? {
                appliance_stopped = true;
                break;
            }
            if let Some(s) = &session {
                if count > 0 && s.requested()? {
                    shutdown = Some(s);
                    break;
                }
            }
            if let Some(h) = owner {
                h.check(Path::new("/proc"))?;
                if let Some(test) = &mut trial {
                    if test.poll(start.elapsed())? {
                        break;
                    }
                } else {
                    battery::external_only()?;
                }
            } else if count % 15 == 0 {
                probe::available(None)?;
            }
            let observed = Instant::now();
            let tick = observed.duration_since(clock.origin).as_millis() as u64;
            let mut pm_request = None;
            let stamp = air.recorder.begin_observation(display, |snapshot| {
                pm_request = if dev {
                    particles::settings()
                } else {
                    particles::requested(snapshot)
                };
                match &mut recovery {
                    Some(panel) => panel.sample(&mut clock, &archive, snapshot, stop_requested),
                    None => clock.sample(&archive, tick, now_ms().ok()),
                }
            });
            let (particle, pm_value) = pm.for_cycle(tick, stamp, pm_request)?;
            let (values, boundary) = publish_cycle(
                feed,
                &mut air.recorder,
                &mut archive,
                Cycled {
                    stamp,
                    observed,
                    particle,
                    pm_value,
                    time_sync: recovery.as_ref().map(Recovery::sync_report),
                },
            )?;
            count += 1;
            for (n, v) in valid.iter_mut().zip(values) {
                *n += u64::from(v.is_some());
            }
            let battery_save = match &mut trial {
                Some(test) => test.cycle(values, air.failures)?,
                None => false,
            };
            air.recorder.checkpoint_cycle(
                &mut archive,
                stamp.trusted,
                (count == 20 && !boundary) || battery_save,
            )?;
            if count == 1 {
                if let Some(s) = &session {
                    s.arm()?;
                    if appliance_child {
                        recovery = Recovery::start(&clock, &archive);
                    }
                }
            }
            let stalled =
                observed.saturating_duration_since(air.last_probe) >= runner::RUNNERS_SILENCE;
            if stalled != runners_stalled {
                runners_stalled = stalled;
                eprintln!("sensor runners stalled={stalled}");
            }
            if supervised
                && !stalled
                && pipe_closed(
                    writeln!(io::stdout().lock(), "heartbeat {count}"),
                    appliance_child,
                )?
            {
                appliance_stopped = true;
                break;
            }
            if dev {
                let mut health = format!("cycle={count} errors={:?}", air.failures);
                if let Some(test) = &trial {
                    health.push_str(" battery=");
                    health.push_str(test.name());
                }
                health.push('\n');
                std::fs::write("worker.next", health)?;
                std::fs::rename("worker.next", "worker.health")?;
            } else if (duration.is_some() || boundary)
                && station_log(
                    format_args!(
                        "cycle={count} at={} values={values:?} errors={:?} clock_trusted={}",
                        stamp.ms, air.failures, stamp.trusted
                    ),
                    appliance_child,
                )?
            {
                appliance_stopped = true;
                break;
            }
            next += PERIOD;
            while next < Instant::now() {
                next += PERIOD;
            }
        }
        if let Some(end) = until {
            thread::sleep(end.saturating_duration_since(Instant::now()));
        }
        Ok(())
    })();
    drop(recovery);
    runners.stop();
    let outcome = outcome.and(pm.stop());
    if outcome.is_err() {
        // Only previously accepted cycles may be checkpointed here. An error
        // must never acknowledge shutdown, even if a request is pending.
        if let Err(e) = finish_station(archive, None, supervised) {
            eprintln!("last checkpoint failed: {e}");
        }
        return outcome;
    }
    finish_station(archive, shutdown, supervised)?;
    if let Some(test) = &trial {
        println!(
            "battery end={} checkpoint=ok station_s={} result={outcome:?}",
            test.name(),
            start.elapsed().as_secs()
        );
    }

    let _ = station_log(
        format_args!("cycles={count} valid={valid:?}"),
        appliance_child,
    );
    if !dev && !appliance_stopped && shutdown.is_none() && valid[..3].contains(&0) {
        return Err("incomplete station coverage".into());
    }
    Ok(())
}

/// What AirRunner knows at the start of one cycle.
struct Cycled {
    stamp: Stamp,
    observed: Instant,
    particle: crate::simulation::Reading,
    pm_value: Option<f32>,
    time_sync: Option<super::clock::SyncReport>,
}

/// Publish one AirRunner cycle and write history from the values the sensor
/// runners have already delivered: AirDataController::onFifteenMinutesUpdated
/// takes what each one last measured, never a sample from after `observed`.
/// Returns those values and whether a quarter boundary was written.
fn publish_cycle(
    feed: &super::Feed,
    recorder: &mut Recorder,
    archive: &mut Archive,
    c: Cycled,
) -> Result<(Values, bool)> {
    feed.tick(c.stamp, c.particle, c.observed, c.time_sync);
    let values = feed.values_at(c.observed);
    let boundary = soft_busy(
        recorder.store_station(archive, c.stamp, values, c.pm_value),
        "history write",
    )?;
    if c.stamp.trusted && boundary.is_some() && !archive.quarter_pending() {
        feed.history_processed(c.stamp.ms);
    }
    Ok((values, boundary.unwrap_or(false)))
}

/// A reader briefly holding the lock is not worth losing sensor warm-up.
/// The archive keeps unsaved samples in memory and bounds its own retries.
fn soft_busy<T>(outcome: Result<T>, what: &str) -> Result<Option<T>> {
    match outcome {
        Ok(v) => Ok(Some(v)),
        Err(e) if crate::history::archive::is_busy(&*e) => {
            eprintln!("{what} postponed: {e}");
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn finish_station(mut archive: Archive, session: Option<&Session>, supervised: bool) -> Result<()> {
    archive.set_sampling(false)?;
    archive.checkpoint()?;
    if let Some(s) = session {
        let integrity: String =
            archive
                .connection()
                .query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if integrity != "ok" {
            return Err("invalid history during shutdown".into());
        }
        drop(archive);
        s.saved(supervised)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn appliance_proc(dir: &Path) -> PathBuf {
        let root = dir.join("proc");
        fs::create_dir_all(root.join("self")).unwrap();
        fs::create_dir(root.join("42")).unwrap();
        fs::write(root.join("self/status"), "Name:\tlocal-air\nPPid:\t42\n").unwrap();
        fs::write(root.join("42/cmdline"), b"local-air\0--appliance\0").unwrap();
        symlink(APPLIANCE_EXE, root.join("42/exe")).unwrap();
        root
    }

    #[test]
    fn appliance_tracks_the_original_parent() {
        crate::supervisor::shutdown::fixture("appliance-parent", |_, dir| {
            let root = appliance_proc(dir);
            let appliance = Appliance::new(dir.into(), &root).unwrap();
            assert!(!appliance.stopped(&root).unwrap());

            fs::write(root.join("42/cmdline"), b"local-air\0--supervise\0").unwrap();
            assert!(Appliance::new(dir.into(), &root).is_err());
            fs::write(root.join("42/cmdline"), b"local-air\0--appliance\0").unwrap();
            fs::remove_file(root.join("42/exe")).unwrap();
            symlink("/tmp/local-air", root.join("42/exe")).unwrap();
            assert!(Appliance::new(dir.into(), &root).is_err());

            fs::write(root.join("self/status"), "PPid:\t1\n").unwrap();
            assert!(appliance.stopped(&root).unwrap());
            assert!(Appliance::new(dir.into(), &root)
                .unwrap()
                .stopped(&root)
                .unwrap());
        });
    }

    #[test]
    fn appliance_stop_checkpoints_without_acknowledging_shutdown() {
        for (name, marker) in [("appliance-stop", true), ("appliance-orphan", false)] {
            crate::supervisor::shutdown::fixture(name, |session, dir| {
                let root = appliance_proc(dir);
                let appliance = Appliance::new(dir.into(), &root).unwrap();
                let path = dir.join("history.sqlite3");
                let mut archive = Archive::open(&path).unwrap();
                archive
                    .accept(1_797_336_001_234, [Some(630.), None, None, None])
                    .unwrap();
                session.arm().unwrap();
                if marker {
                    fs::write(dir.join("station.stop"), "").unwrap();
                } else {
                    fs::write(root.join("self/status"), "PPid:\t1\n").unwrap();
                }
                assert!(appliance.stopped(&root).unwrap());
                finish_station(archive, None, true).unwrap();
                assert!(!dir.join("shutdown.done").exists());
                assert!(!dir.join("shutdown.ready").exists());
                let saved = Archive::read_only(&path).unwrap();
                assert_eq!(
                    number(
                        saved.connection(),
                        "SELECT count(*) FROM readings WHERE co2=630"
                    ),
                    1
                );
                assert!(saved.get("heat").unwrap().is_none());
            });
        }
    }

    #[test]
    fn closed_heartbeat_requests_a_checkpoint_only_in_appliance_mode() {
        assert!(pipe_closed(Err(io::ErrorKind::BrokenPipe.into()), true).unwrap());
        assert!(pipe_closed(Err(io::ErrorKind::BrokenPipe.into()), false).is_err());
        assert!(pipe_closed(Err(io::ErrorKind::PermissionDenied.into()), true).is_err());
        assert!(!pipe_closed(Ok(()), true).unwrap());
    }

    fn cycle(at: u64) -> Cycle {
        Cycle {
            at,
            climate: Ok((
                trh::decode("25111,29458").unwrap(),
                trh::DeviceState {
                    wifi: true,
                    screen_on: true,
                    brightness: 100,
                    cpu_load: 0,
                    charging: true,
                    current_ma: 4100,
                },
            )),
            voc: tvoc::Correction::default().decode("tvoc 518\n"),
            co2: Ok(s8::Reading {
                raw_ppm: 849,
                ppm: 849.0,
            }),
        }
    }

    fn fixture(name: &str, test: impl FnOnce(&mut Connection, &mut Recorder)) {
        let path =
            std::env::temp_dir().join(format!("direct-{}-{name}.sqlite3", std::process::id()));
        let mut db = create(&path).unwrap();
        prepare(&db, 1000, 180).unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        test(&mut db, &mut recorder);
        drop(db);
        let db =
            Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(
            number(
                &db,
                "SELECT count(*) FROM capture WHERE period_ms=2000 AND source='direct' AND finished_ms IS NULL"
            ),
            1
        );
        assert_eq!(
            number(&db, "SELECT count(*) FROM observations WHERE sensor='pm25'"),
            0
        );
        drop(db);
        fs::remove_file(path).unwrap();
    }

    fn number(db: &Connection, sql: &str) -> i64 {
        db.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn edit_during_sensor_read_cannot_relabel_the_previous_quarter() {
        use crate::history::Window;
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        crate::supervisor::shutdown::fixture("quarter-edit", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            let file = dir.join("history.sqlite3");
            let mut db = Archive::open(&file).unwrap();
            let mut recorder = Recorder::new(trh::Heat::default());
            let path = dir.join("display.json");
            let profile = Some((path.as_path(), fs::metadata(dir).unwrap().uid()));
            let publish = |milli| {
                let mut offsets = air_offsets::Offsets::default();
                offsets.0[air_offsets::CO2].milli = milli;
                let data = crate::live::profile::fixture(offsets);
                let tmp = dir.join("next");
                fs::write(&tmp, data.to_string()).unwrap();
                fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).unwrap();
                fs::rename(tmp, &path).unwrap();
            };
            let values = [Some(800.), None, None, None];
            publish(10_000);
            let start = recorder.begin_observation(profile, |_| Stamp::confirmed(T - 500));
            // The slower sensor finishes after the user saves at T + 100 ms.
            publish(-20_000);
            assert!(!recorder
                .store_station(&mut db, start, values, None)
                .unwrap());
            let after = recorder.begin_observation(profile, |_| Stamp::confirmed(T + 1500));
            assert_eq!(recorder.offsets, air_offsets::Offsets::default());
            assert!(recorder
                .store_station(&mut db, after, values, None)
                .unwrap());
            let end = T + 900_000;
            let exact = recorder.begin_observation(profile, |bytes| {
                assert!(bytes.is_some());
                publish(0);
                Stamp::confirmed(end)
            });
            assert!(recorder
                .store_station(&mut db, exact, values, None)
                .unwrap());
            drop(db);
            let reader = Archive::read_only(&file).unwrap();
            let display = reader
                .display_history_with_offset(end, Window::Day, None)
                .unwrap();
            let original = reader.history(end, Window::Day).unwrap();
            assert_eq!(display["sensors"]["co2"][94], 810.);
            assert_eq!(display["sensors"]["co2"][95], 780.);
            for i in [94, 95] {
                assert_eq!(original["sensors"]["co2"][i], 800.);
            }
            assert_eq!(display["indices"], original["indices"]);
            let month = reader
                .display_history_with_offset(end, Window::Month, None)
                .unwrap();
            assert_eq!(month["sensors"]["co2"][29]["min"], 780.);
            assert_eq!(month["sensors"]["co2"][29]["max"], 810.);
        });
    }

    #[test]
    fn warm_restart_does_not_invent_probes_or_fill_the_history_gap() {
        crate::supervisor::shutdown::fixture("heat-gap", |_, dir| {
            let path = dir.join("history.sqlite3");
            let quarter = 1_797_336_000_000;
            let at = quarter - 1_200_000;
            let mut db = Archive::open(&path).unwrap();
            let heat = trh::Heat {
                basic: 0.5,
                ..Default::default()
            };
            db.accept_station(
                at,
                [Some(620.), Some(21.), Some(40.), None],
                None,
                Default::default(),
                Some(heat),
            )
            .unwrap();
            finish_station(db, None, true).unwrap();

            let mut db = Archive::open(&path).unwrap();
            let saved = db.get("heat").unwrap().unwrap();
            let mut seed = crate::live::station::restored_heat(Some(&saved), quarter / 1000 - 40);
            let mut recorder = Recorder::new(trh::Heat::default());
            for i in 0..=20 {
                let stamp = Stamp::confirmed(quarter - 40_000 + i * 2000);
                let mut c = cycle(i * 2000);
                if i == 0 {
                    c.climate = Err(io::Error::other("not ready"));
                }
                let values = recorder
                    .station_cycle(&mut seed, stamp, c, Progress::Ready)
                    .unwrap();
                assert_eq!(recorder.climate_run, u32::try_from(i).unwrap());
                assert_eq!(recorder.heat_restored_after_s, (i > 0).then_some(1162));
                assert_eq!(values[1].is_some(), i == 20);
                assert_eq!(values[2].is_some(), i == 20);
                if i == 1 {
                    // The initial error did not consume the seed. Compare to
                    // the OEM loop at first success, 1162 seconds after save.
                    let (sample, state) = cycle(0).climate.unwrap();
                    let mut reference = trh::Filter::new(heat);
                    for _ in 0..=1162 {
                        reference.update(sample, state);
                    }
                    assert_eq!(recorder.filter.heat().basic, reference.heat().basic);
                }
                recorder
                    .store_station(&mut db, stamp, values, None)
                    .unwrap();
            }
            finish_station(db, None, true).unwrap();
            let db = Archive::read_only(&path).unwrap();
            assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 1);
            assert_eq!(
                number(db.connection(), "SELECT observed_ms FROM quarters"),
                quarter as i64
            );
            assert_eq!(
                number(db.connection(), "SELECT count(temperature) FROM quarters"),
                1
            );
        });
    }

    #[test]
    fn battery_checkpoints_keep_real_quarters_and_previous_pm_readings() {
        crate::supervisor::shutdown::fixture("battery", |_, dir| {
            let path = dir.join("history.sqlite3");
            let mut archive = Archive::open(&path).unwrap();
            let quarter = 1_797_336_000_000;
            let values = |n| [Some(n), None, None, None];
            archive
                .accept_with_pm(quarter, values(602.), Some(8.))
                .unwrap();
            for (offset, ppm) in [(839_000, 610.), (899_000, 620.)] {
                assert!(!archive.accept(quarter + offset, values(ppm)).unwrap());
                archive.checkpoint().unwrap();
                archive.checkpoint().unwrap();
            }
            // The samples straddling a boundary still qualify after a save.
            assert!(archive.accept(quarter + 901_000, values(630.)).unwrap());
            archive.checkpoint().unwrap();
            archive
                .accept_station(
                    quarter + 909_000,
                    values(640.),
                    None,
                    Default::default(),
                    Some(trh::Heat::default()),
                )
                .unwrap();
            finish_station(archive, None, false).unwrap();
            let db = Archive::read_only(&path).unwrap();
            let sql = |query| number(db.connection(), query);
            assert_eq!(sql("SELECT count(*) FROM quarters"), 2);
            assert_eq!(sql("SELECT max(co2)=620 FROM quarters"), 1);
            assert_eq!(sql("SELECT count(*) FROM readings WHERE is_quarter=0"), 2);
            assert_eq!(
                sql("SELECT max(co2)=640 FROM readings WHERE is_quarter=0"),
                1
            );
            assert_eq!(
                sql("SELECT count(*) FROM particles WHERE is_quarter=1 AND value=8"),
                1
            );
            assert!(db.get("heat").unwrap().is_some());
        });
    }

    #[test]
    fn supervised_shutdown_flushes_deferred_quarter_and_latest_sample_before_done() {
        crate::supervisor::shutdown::fixture("stop-deferred", |session, dir| {
            const T: u64 = 1_797_336_000_000;
            let path = dir.join("history.sqlite3");
            let mut db = Archive::open(&path).unwrap();
            db.connection().busy_timeout(Duration::ZERO).unwrap();
            db.accept(T - 110, [Some(932.), None, None, None]).unwrap();
            let reader = Connection::open(&path).unwrap();
            reader
                .execute_batch("BEGIN; SELECT count(*) FROM readings;")
                .unwrap();
            db.accept(T + 1000, [Some(945.), None, None, None]).unwrap();
            assert!(db.quarter_pending());
            session.arm().unwrap();
            fs::copy(dir.join("shutdown.token"), dir.join("shutdown.request")).unwrap();
            assert!(session.requested().unwrap());
            assert!(!dir.join("shutdown.done").exists());
            drop(reader);
            finish_station(db, Some(session), true).unwrap();
            assert!(dir.join("shutdown.done").is_file());
            assert!(!dir.join("shutdown.ready").exists());
            let db = Archive::read_only(&path).unwrap();
            for (quarter, co2, observed) in [(1, 932, T - 110), (0, 945, T + 1000)] {
                assert_eq!(
                    number(db.connection(), &format!(
                        "SELECT observed_ms FROM readings WHERE slot_ms={T} AND is_quarter={quarter} AND co2={co2}"
                    )),
                    observed as i64
                );
            }
        });
    }

    #[test]
    fn shutdown_saves_last_cycle_and_heat_before_acknowledgement() {
        crate::supervisor::shutdown::fixture("archive", |session, dir| {
            let path = dir.join("history.sqlite3");
            let mut archive = Archive::open(&path).unwrap();
            let at = 1_797_336_001_234;
            let heat = trh::Heat {
                brightness: 0.21,
                ..Default::default()
            };
            archive
                .accept_station(
                    at,
                    [Some(630.), None, None, None],
                    None,
                    Default::default(),
                    Some(heat),
                )
                .unwrap();
            session.arm().unwrap();
            let token = fs::read(dir.join("shutdown.token")).unwrap();
            fs::copy(dir.join("shutdown.token"), dir.join("shutdown.request")).unwrap();
            assert!(session.requested().unwrap());
            assert!(!dir.join("shutdown.ready").exists());
            finish_station(archive, Some(session), false).unwrap();
            assert_eq!(fs::read(dir.join("shutdown.ready")).unwrap(), token);
            let db = Archive::read_only(&path).unwrap();
            assert_eq!(
                number(
                    db.connection(),
                    "SELECT observed_ms FROM readings WHERE is_quarter=0 AND co2=630"
                ),
                at as i64
            );
            let (saved, restored): (u64, trh::Heat) =
                serde_json::from_str(&db.get("heat").unwrap().unwrap()).unwrap();
            assert_eq!(saved, at / 1000);
            assert_eq!(restored.brightness, heat.brightness);
        });
    }

    #[test]
    fn heat_and_measurement_survive_only_as_a_pair_across_a_boundary() {
        crate::supervisor::shutdown::fixture("heat-pair", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            let path = dir.join("history.sqlite3");
            let mut db = Archive::open(&path).unwrap();
            let mut recorder = Recorder::new(trh::Heat::default());
            let before = recorder.process(None, cycle(2000), true).unwrap();
            recorder
                .archive_cycle(&mut db, T - 1000, before, Some(21.))
                .unwrap();
            let first =
                serde_json::to_string(&((T - 1000) / 1000, recorder.filter.heat())).unwrap();
            assert!(db.get("heat").unwrap().is_none());
            let after = recorder.process(None, cycle(4000), true).unwrap();
            let second =
                serde_json::to_string(&((T + 1000) / 1000, recorder.filter.heat())).unwrap();
            assert!(recorder
                .archive_cycle(&mut db, T + 1000, after, Some(34.))
                .unwrap());
            let snapshot = Archive::read_only(&path).unwrap();
            assert_eq!(snapshot.clock_floor_ms(), T - 1000);
            assert_eq!(snapshot.get("heat").unwrap(), Some(first));
            assert_eq!(
                number(snapshot.connection(), "SELECT value=21 FROM particles"),
                1
            );
            drop(snapshot);
            db.checkpoint().unwrap();
            drop(db);
            let reopened = Archive::open(&path).unwrap();
            assert_eq!(reopened.clock_floor_ms(), T + 1000);
            assert_eq!(reopened.get("heat").unwrap(), Some(second));
            assert_eq!(
                number(
                    reopened.connection(),
                    "SELECT value=34 FROM particles WHERE is_quarter=0"
                ),
                1
            );
        });
    }

    #[test]
    fn rejected_heat_write_rolls_back_the_sample_and_allows_retry() {
        crate::supervisor::shutdown::fixture("heat-rollback", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            let path = dir.join("history.sqlite3");
            let mut db = Archive::open(&path).unwrap();
            let mut recorder = Recorder::new(trh::Heat::default());
            let before = recorder.process(None, cycle(2000), true).unwrap();
            recorder
                .archive_cycle(&mut db, T - 2000, before, Some(17.))
                .unwrap();
            db.connection()
                .execute_batch(
                    "CREATE TEMP TRIGGER fail_heat BEFORE INSERT ON state
                WHEN NEW.key='heat' BEGIN SELECT RAISE(ABORT,'heat save failed'); END;",
                )
                .unwrap();
            let floor = db.clock_floor_ms();
            assert!(db.checkpoint().is_err());
            let after = recorder.process(None, cycle(4000), true).unwrap();
            assert!(recorder
                .archive_cycle(&mut db, T, after, Some(19.))
                .is_err());
            assert_eq!(db.clock_floor_ms(), floor);
            assert_eq!(number(db.connection(), "SELECT count(*) FROM readings"), 0);
            assert_eq!(number(db.connection(), "SELECT count(*) FROM particles"), 0);
            assert!(db.get("heat").unwrap().is_none());
            db.connection()
                .execute_batch("DROP TRIGGER fail_heat")
                .unwrap();
            db.checkpoint().unwrap();
            assert_eq!(db.clock_floor_ms(), T - 2000);
            assert_eq!(number(db.connection(), "SELECT value=17 FROM particles"), 1);
            assert!(recorder
                .archive_cycle(&mut db, T, after, Some(19.))
                .unwrap());
            drop(db);
            let reopened = Archive::open(&path).unwrap();
            assert_eq!(reopened.clock_floor_ms(), T);
            assert_eq!(
                number(
                    reopened.connection(),
                    "SELECT value=19 FROM particles WHERE is_quarter=1"
                ),
                1
            );
            let saved = serde_json::to_string(&(T / 1000, recorder.filter.heat())).unwrap();
            assert_eq!(reopened.get("heat").unwrap(), Some(saved));
        });
    }

    #[test]
    fn failed_climate_reads_never_refresh_a_stored_heat_estimate() {
        crate::supervisor::shutdown::fixture("heat-age", |_, dir| {
            let path = dir.join("history.sqlite3");
            let mut db = Archive::open(&path).unwrap();
            let at = 1_797_336_001_234;
            let mut recorder = Recorder::new(trh::Heat::default());
            for offset in [0, 2000, 1800000] {
                let mut sample = cycle(at + offset);
                if offset > 0 {
                    sample.climate = Err(io::Error::other("SHT3x unavailable"));
                }
                let values = recorder.process(None, sample, true).unwrap();
                recorder
                    .archive_cycle(&mut db, at + offset, values, None)
                    .unwrap();
            }
            finish_station(db, None, true).unwrap();
            let mut db = Archive::open(&path).unwrap();
            let original = db.get("heat").unwrap().unwrap();
            let (time, seed): (u64, trh::Heat) = serde_json::from_str(&original).unwrap();
            assert_eq!(time, at / 1000);
            let mut restarted = Recorder::new(seed);
            let mut sample = cycle(at + 1802000);
            sample.climate = Err(io::Error::other("still not ready"));
            let values = restarted.process(None, sample, true).unwrap();
            restarted
                .archive_cycle(&mut db, at + 1802000, values, None)
                .unwrap();
            finish_station(db, None, true).unwrap();
            let reopened = Archive::read_only(&path).unwrap();
            assert_eq!(reopened.get("heat").unwrap(), Some(original));
        });
    }

    #[test]
    fn failed_checkpoint_never_acknowledges_shutdown() {
        crate::supervisor::shutdown::fixture("failure", |session, dir| {
            let mut archive = Archive::open(&dir.join("history.sqlite3")).unwrap();
            archive
                .accept(1_797_336_001_234, [Some(630.), None, None, None])
                .unwrap();
            archive
                .connection()
                .execute_batch("PRAGMA query_only=ON")
                .unwrap();
            assert!(finish_station(archive, Some(session), true).is_err());
            assert!(!dir.join("shutdown.done").exists());
            assert!(!dir.join("shutdown.ready").exists());
        });
    }

    #[test]
    fn runners_publish_each_sensor_on_arrival_and_one_failure_blocks_no_other() {
        use crate::{
            lifecycle::TvocStart,
            live::{
                feed,
                station::HeatSeed,
                station::VOC,
                voc::{Humidity, Sensor},
                Feed,
            },
            simulation::Status,
        };
        use runner::{Probe, Station};
        crate::supervisor::shutdown::fixture("runners", |_, dir| {
            let node = dir.join(VOC);
            fs::create_dir(&node).unwrap();
            fs::write(node.join("featureset_version"), "32").unwrap();
            let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            let start = Instant::now() - Duration::from_secs(120);
            let gas = Sensor::new(dir, TvocStart::Prepare(Duration::ZERO));
            let mut air = Station::new(
                Recorder::new(trh::Heat::default()),
                gas,
                HeatSeed::default(),
                start,
            );
            let feed = Feed::default();
            let checksum = || Err(uart::Error::Protocol(s8::Error::Checksum));
            for i in 0..20u64 {
                let at = start + Duration::from_millis(2000 * i + 300);
                air.handle(&feed, &db, Probe::Climate(at, cycle(0).climate));
                let co2 = if i % 2 == 0 { cycle(0).co2 } else { checksum() };
                air.handle(&feed, &db, Probe::Co2(at + Duration::from_millis(900), co2));
                let warm = i == 19;
                assert_eq!(air.recorder.climate_run, i as u32 + 1);
                assert_eq!(air.gas.target().is_some(), warm);
                let values = feed.values_at(at);
                assert_eq!(values[feed::TEMPERATURE].is_some(), warm);
                assert_eq!(values[feed::HUMIDITY].is_some(), warm);
                assert_eq!(air.failures, [0, 0, (i % 2) as u8]);
                // The failed S8 read keeps the sample it measured 2 s earlier.
                let co2 = feed.values_at(at + Duration::from_millis(900))[feed::CO2];
                assert_eq!(co2, Some(849.));
            }
            // TVOC arrives on its own schedule with the runner's humidity write.
            let at = start + Duration::from_millis(40_100);
            let voc = tvoc::Correction::default().decode("tvoc 518\n");
            air.handle(&feed, &db, Probe::Tvoc(at, Some((9010, Ok(()))), voc));
            assert_eq!(air.gas.humidity, Humidity::Written(9010));
            assert!(feed.values_at(at)[feed::TVOC].is_some());
            air.handle(
                &feed,
                &db,
                Probe::Tvoc(
                    at + Duration::from_secs(2),
                    Some((9010, Err("busy".into()))),
                    Err(io::Error::other("gone")),
                ),
            );
            assert_eq!(air.gas.humidity, Humidity::WriteFailed(9010));
            assert_eq!(air.failures, [0, 1, 1]);
            // A pause of the climate runner restarts the heat warm-up only.
            let late = start + Duration::from_millis(50_000);
            air.handle(&feed, &db, Probe::Climate(late, cycle(0).climate));
            assert_eq!(air.recorder.climate_run, 1);
            let s = feed.snapshot().sensors;
            assert_eq!(s.temperature.value, None);
            assert_eq!(s.co2.polls, 20);
            assert_eq!(s.tvoc.polls, 2);
            assert_eq!(s.temperature.polls, 21);
            assert_eq!(air.last_probe, late);
            assert!(matches!(
                s.humidity.status,
                Status::Preparing | Status::Stale
            ));
        });
    }

    /// Stand scenario for independent polling: real runner threads, scripted
    /// sensors, the station's own publish_cycle and a real SQLite archive.
    /// Runners start 0.5 s after the cycle timer, so no attempt races a tick.
    #[test]
    #[ignore = "stand: about 35 s of real time, run with --ignored --nocapture"]
    fn stand_independent_runners_delays_hangs_and_quarter_boundary() {
        use crate::{
            lifecycle::TvocStart,
            live::{station::HeatSeed, voc::Sensor, Feed},
            simulation::Status,
        };
        use runner::{Probe, Runners, Station, RUNNERS_SILENCE};
        use std::sync::mpsc;
        const Q: u64 = 1_797_336_000_000;
        crate::supervisor::shutdown::fixture("stand-runners", |_, dir| {
            let path = dir.join("history.sqlite3");
            let mut archive = Archive::open(&path).unwrap();
            let start = Instant::now();
            let first = start + Duration::from_millis(500);
            let at = move || start.elapsed().as_secs_f64();
            // Hold an attempt that starts inside [from, to) until `to`.
            let hold = move |t: f64, from: f64, to: f64| {
                if (from..to).contains(&t) {
                    thread::sleep(Duration::from_secs_f64(to - t));
                }
            };
            let feed = Feed::default();
            let mut air = Station::new(
                Recorder::new(trh::Heat::default()),
                Sensor::new(dir, TvocStart::Prepare(Duration::ZERO)),
                HeatSeed::default(),
                start,
            );
            // Skip the 40 s heat warm-up: the next climate sample is usable.
            air.recorder.climate_run = 19;
            let (tx, rx) = mpsc::channel();
            let mut runners = Runners::idle();
            runners
                .spawn("co2", first, &tx, move || {
                    let t = at();
                    let k = (t / 2.).floor() as u64;
                    hold(t, 0., 5.); // S8 is late at start
                    hold(t, 21., 33.); // all runners stop
                    let r = match k {
                        3 => Err(uart::Error::Protocol(s8::Error::Checksum)),
                        5 => {
                            // Answer arrives after the boundary cycle at 12 s.
                            thread::sleep(Duration::from_millis(2000));
                            Ok(s8::Reading {
                                raw_ppm: 410,
                                ppm: 410.,
                            })
                        }
                        _ => {
                            let ppm = 400 + 2 * k as u16;
                            Ok(s8::Reading {
                                raw_ppm: ppm,
                                ppm: ppm.into(),
                            })
                        }
                    };
                    Probe::Co2(Instant::now(), r)
                })
                .unwrap();
            runners
                .spawn("trh", first, &tx, move || {
                    hold(at(), 21., 33.);
                    Probe::Climate(Instant::now(), cycle(0).climate)
                })
                .unwrap();
            runners
                .spawn("tvoc", first, &tx, move || {
                    hold(at(), 13., 33.);
                    let r = tvoc::Correction::default().decode("tvoc 518\n");
                    Probe::Tvoc(Instant::now(), None, r)
                })
                .unwrap();
            drop(tx);
            let pm = Feed::default().snapshot().sensors.pm25;
            let mut co2_sampled = None;
            for k in 0..=17u64 {
                let t = k * 2;
                air.pump(
                    &feed,
                    &archive,
                    &rx,
                    &runners,
                    start + Duration::from_secs(t),
                );
                let observed = Instant::now();
                let elapsed = observed.duration_since(start).as_millis() as u64;
                let stamp = Stamp::confirmed(Q - 13_000 + elapsed);
                let (values, boundary) = publish_cycle(
                    &feed,
                    &mut air.recorder,
                    &mut archive,
                    Cycled {
                        stamp,
                        observed,
                        particle: pm,
                        pm_value: None,
                        time_sync: None,
                    },
                )
                .unwrap();
                let s = feed.snapshot();
                let n = s.sensors;
                let stalled = observed.saturating_duration_since(air.last_probe) >= RUNNERS_SILENCE;
                println!(
                    "t={t:>2}s cycle={} co2={:?}/{:?}/{:?}ms temp={:?} tvoc={:?}/{:?}ms history={values:?} boundary={boundary} stalled={stalled}",
                    s.cycle, n.co2.status, n.co2.value, n.co2.age_ms, n.temperature.status,
                    n.tvoc.status, n.tvoc.age_ms
                );
                assert_eq!(s.cycle, k + 1);
                assert_eq!(stalled, t == 32, "t={t}");
                let collecting = |r: &crate::simulation::Reading| r.status == Status::Collecting;
                match t {
                    2 | 4 => {
                        // S8 is late at start, the other channels do not wait.
                        assert_eq!((n.co2.polls, n.co2.value), (0, None));
                        assert!(collecting(&n.temperature) && collecting(&n.tvoc));
                        assert!(values[1].is_some() && values[3].is_some());
                    }
                    6 => {
                        assert_eq!(n.co2.value, Some(400.));
                        let age = n.co2.age_ms.unwrap();
                        assert!((900..2000).contains(&age), "{age}");
                        co2_sampled = n.co2.sampled_ms;
                    }
                    8 => {
                        // One failed read keeps the sample and its own time.
                        assert_eq!(
                            (n.co2.status, n.co2.value),
                            (Status::Collecting, Some(400.))
                        );
                        assert_eq!((n.co2.failures, n.co2.error), (1, Some("sensor_read")));
                        assert_eq!(n.co2.sampled_ms, co2_sampled);
                    }
                    10 => assert_eq!(n.co2.value, Some(408.)),
                    12 => {
                        assert_eq!(values[0], Some(408.));
                        assert!(values.iter().all(Option::is_some));
                    }
                    14 => assert_eq!(n.co2.value, Some(410.)),
                    18 => {
                        let age = n.tvoc.age_ms.unwrap();
                        assert!(collecting(&n.tvoc) && age < 6000, "{age}");
                    }
                    20 => {
                        // Only the stalled TVOC runner is hidden.
                        assert_eq!((n.tvoc.status, n.tvoc.value), (Status::Stale, None));
                        assert_eq!(n.tvoc.error, Some("poll_stalled"));
                        assert!(collecting(&n.co2) && collecting(&n.temperature));
                        assert!(values[0].is_some() && values[3].is_none());
                    }
                    28 | 30 | 32 => {
                        for r in [n.co2, n.temperature, n.humidity, n.tvoc] {
                            assert_eq!((r.status, r.value), (Status::Stale, None));
                        }
                        assert_eq!(values, [None; 4]);
                    }
                    34 => {
                        // Released runners resume without a restart. The
                        // 12 s climate pause restarts only the heat warm-up.
                        assert!([n.co2, n.tvoc].iter().all(collecting));
                        assert_eq!(n.co2.value, Some(422.));
                        assert_eq!(n.temperature.status, Status::Preparing);
                        assert!((36_000..38_000).contains(&n.temperature.remaining_ms));
                        assert_eq!(values, [Some(422.), None, None, Some(287.88885)]);
                    }
                    _ => {}
                }
            }
            runners.stop();
            finish_station(archive, None, true).unwrap();
            let db = Archive::read_only(&path).unwrap();
            assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 1);
            assert_eq!(
                number(db.connection(), "SELECT slot_ms FROM quarters"),
                Q as i64
            );
            // The 12 s cycle, about 1 s before the boundary, fills slot Q.
            let observed = number(db.connection(), "SELECT observed_ms FROM quarters");
            assert!(
                (Q as i64 - 6000..Q as i64).contains(&observed),
                "{observed}"
            );
            // The boundary cycle wrote the last S8 sample, not the late answer.
            assert_eq!(
                number(db.connection(), "SELECT CAST(co2 AS INTEGER) FROM quarters"),
                408
            );
            assert_eq!(
                number(db.connection(), "SELECT count(tvoc) FROM quarters"),
                1
            );
        });
    }

    #[test]
    fn a_hung_runner_does_not_delay_the_others() {
        use runner::{Probe, Runners};
        use std::sync::mpsc;
        let (tx, rx) = mpsc::channel();
        let (release, held) = mpsc::channel::<()>();
        let mut runners = Runners::idle();
        let start = Instant::now();
        runners
            .spawn("hung", start, &tx, move || {
                let _ = held.recv();
                Probe::Co2(
                    Instant::now(),
                    Err(uart::Error::Protocol(s8::Error::Checksum)),
                )
            })
            .unwrap();
        runners
            .spawn("trh", start, &tx, || {
                Probe::Climate(Instant::now(), cycle(0).climate)
            })
            .unwrap();
        drop(tx);
        let mut climate = 0;
        while climate < 2 {
            match rx.recv_timeout(Duration::from_secs(3)).unwrap() {
                Probe::Climate(..) => climate += 1,
                _ => panic!("the hung runner reported"),
            }
        }
        assert!(start.elapsed() < Duration::from_millis(2500));
        drop(release);
        let stopping = Instant::now();
        runners.stop();
        assert!(stopping.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn cold_tvoc_waits_for_driver_retry_while_co2_keeps_its_quarters() {
        use crate::{
            lifecycle::TvocStart,
            live::{station::VOC, voc::Sensor, Feed},
            simulation::Status,
        };
        crate::supervisor::shutdown::fixture("voc-retry", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            let file = dir.join("history.sqlite3");
            let mut db = Archive::open(&file).unwrap();
            let node = dir.join(VOC);
            fs::create_dir(&node).unwrap();
            let mut seed = crate::live::station::HeatSeed::default();
            let mut gas = Sensor::new(dir, TvocStart::Initialize);
            let feed = Feed::default();
            let mut recorder = Recorder::new(trh::Heat::default());
            for seconds in [
                13_680, 14_400, 15_300, 16_200, 17_100, 17_998, 18_000, 21_600,
            ] {
                let elapsed = Duration::from_secs(seconds);
                let tick = seconds * 1000;
                let stamp = Stamp::confirmed(T + tick);
                let sample = cycle(tick);
                let valid = (15_300..=18_000).contains(&seconds);
                fs::write(
                    node.join("iaq_baseline"),
                    if valid { "1234abcd" } else { "ffffffff" },
                )
                .unwrap();
                let result =
                    gas.check_baseline(&db, stamp.persisted(), elapsed, sample.voc.is_ok());
                assert_eq!(result.is_err(), matches!(seconds, 14_400 | 21_600));
                let progress = gas.progress(elapsed);
                let values = recorder
                    .station_cycle(&mut seed, stamp, sample, progress)
                    .unwrap();
                feed.push(
                    stamp,
                    values,
                    recorder.raw,
                    recorder.failures,
                    recorder.climate_run,
                    progress,
                );
                recorder
                    .store_station(&mut db, stamp, values, None)
                    .unwrap();
                let snapshot = feed.snapshot();
                let frame = crate::mqtt::Frame::from(snapshot);
                let voc = frame.sensors.tvoc;
                let state = serde_json::to_value(snapshot).unwrap();
                assert_eq!(
                    state["sensors"]["tvoc"]
                        .get("startup_ms")
                        .and_then(|v| v.as_u64()),
                    (seconds < 18_000).then_some(14_400_000),
                );
                assert_eq!(frame.sensors.co2.value, Some(849.));
                if seconds < 18_000 {
                    assert_eq!(voc.status, Status::Initializing);
                    assert!(voc.raw.is_none() && voc.value.is_none() && voc.sampled_ms.is_none());
                    if seconds >= 14_400 {
                        assert_eq!(voc.remaining_ms, 0);
                    }
                    assert!(db.get("baseline").unwrap().is_none());
                } else {
                    assert_eq!(voc.status, Status::Collecting);
                    assert!(voc.value.is_some());
                    assert_eq!(voc.sampled_ms, Some(T + tick));
                    assert!(db.get("baseline").unwrap().unwrap().contains("1234abcd"));
                }
            }
            drop(db);
            let db = Archive::open(&file).unwrap();
            assert_eq!(
                number(
                    db.connection(),
                    "SELECT count(*) FROM quarters WHERE co2=849 AND tvoc IS NULL"
                ),
                4
            );
            assert_eq!(
                number(db.connection(), "SELECT count(tvoc) FROM quarters"),
                2
            );
            assert_eq!(
                number(
                    db.connection(),
                    "SELECT min(observed_ms) FROM readings WHERE tvoc IS NOT NULL"
                ),
                (T + 18_000_000) as i64
            );
        });
    }

    #[test]
    fn cold_clock_recovery_keeps_live_readings_and_resumes_only_with_new_samples() {
        use crate::live::{clock::Clock, Feed};
        crate::supervisor::shutdown::fixture("rtc-gap", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            let file = dir.join("history.sqlite3");
            let mut db = Archive::open(&file).unwrap();
            db.accept_with_pm(T - 900_000, [Some(630.), None, None, None], Some(7.))
                .unwrap();
            // A cold boot reopens the file without the previous process's pending cycle.
            drop(db);
            let mut db = Archive::open(&file).unwrap();
            let mut clock =
                Clock::start(&db, Some(0), &Boot::Appliance { rtc_failed: false }).unwrap();
            let mut recorder = Recorder::new(trh::Heat::default());
            let feed = Feed::default();
            let spike = T + 40 * 86_400_000;
            let mut tick = 0;
            for wall in (1..=20).map(|i| Some(i * 2000)).chain([
                Some(spike),
                None,
                Some(T - 5000),
                Some(T - 5000),
                Some(T - 2000),
                Some(spike),
                Some(T - 2000),
            ]) {
                tick += 2000;
                let stamp = clock.sample(&db, tick, wall);
                let values = recorder.process(None, cycle(tick), false).unwrap();
                feed.push(
                    stamp,
                    values,
                    recorder.raw,
                    recorder.failures,
                    recorder.climate_run,
                    Progress::Initializing(Duration::from_secs(14400)),
                );
                assert!(!recorder
                    .store_station(&mut db, stamp, values, Some(9.))
                    .unwrap());
                let state = feed.snapshot();
                assert!(!state.clock_available && !state.clock_trusted);
                assert_eq!(state.now_ms, 0);
                assert_eq!(state.sensors.co2.polls, tick / 2000);
                assert!(state.sensors.co2.value.is_some() && state.sensors.co2.age_ms.is_some());
                assert_eq!(state.sensors.co2.sampled_ms, None);
                assert!(state.sensors.tvoc.value.is_none());
                assert_eq!(number(db.connection(), "SELECT count(*) FROM readings"), 1);
                assert_eq!(db.get("heat").unwrap(), None);
            }
            tick += 2000;
            let stamp = clock.sample(&db, tick, Some(T));
            let values = recorder.process(None, cycle(tick), false).unwrap();
            feed.push(
                stamp,
                values,
                recorder.raw,
                recorder.failures,
                recorder.climate_run,
                Progress::Initializing(Duration::from_secs(14340)),
            );
            assert!(recorder
                .store_station(&mut db, stamp, values, None)
                .unwrap());
            let state = feed.snapshot();
            assert!(state.clock_available && state.clock_trusted);
            assert_eq!(state.sensors.temperature.sampled_ms, Some(T));
            assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 2);
            assert_eq!(number(db.connection(), "SELECT count(*) FROM particles"), 1);
            assert_eq!(
                number(db.connection(), "SELECT min(observed_ms) FROM readings"),
                (T - 900_000) as i64
            );
        });
    }

    #[test]
    fn clock_loss_keeps_live_readings_but_never_dates_a_gap_or_expires_history() {
        use crate::live::{clock::Clock, Feed};
        use crate::simulation::Status;
        crate::supervisor::shutdown::fixture("station-clock", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            let file = dir.join("history.sqlite3");
            let mut db = Archive::open(&file).unwrap();
            let old = T - 900_000;
            db.accept_with_pm(old, [Some(630.), None, None, None], Some(7.))
                .unwrap();
            let mut recorder = Recorder::new(trh::Heat::default());
            let mut clock = Clock::new(T - 42_000);
            let feed = Feed::default();
            let run = |recorder: &mut Recorder, db: &mut Archive, stamp: Stamp, tick| {
                let v = recorder.process(None, cycle(tick), true).unwrap();
                feed.push(
                    stamp,
                    v,
                    recorder.raw,
                    recorder.failures,
                    recorder.climate_run,
                    Progress::Ready,
                );
                let boundary = recorder.store_station(db, stamp, v, Some(8.)).unwrap();
                (feed.snapshot(), boundary)
            };
            for i in 1..=20 {
                let tick = i * 2_000;
                let stamp = clock.sample(&db, tick, Some(T - 42_000 + tick));
                let (s, _) = run(&mut recorder, &mut db, stamp, tick);
                assert!(s.clock_trusted);
            }
            // The missed quarter must stay empty even when both good
            // neighbours are inside its usual six-second acceptance window.
            let stamp = clock.sample(&db, 42_000, Some(T - 2_000));
            assert!(!stamp.trusted);
            run(&mut recorder, &mut db, stamp, 42_000);
            let heat = db.get("heat").unwrap().unwrap();
            let (time, _): (u64, trh::Heat) = serde_json::from_str(&heat).unwrap();
            assert_eq!(time, (T - 2_000) / 1000);
            let stamp = clock.sample(&db, 44_000, Some(T + 2_000));
            let (s, boundary) = run(&mut recorder, &mut db, stamp, 44_000);
            assert!(s.clock_trusted && !boundary);
            assert_eq!(s.sensors.co2.sampled_ms, Some(T + 2_000));

            let bad = [
                Some(T + 1_999),
                None,
                Some(0),
                Some(T + 40 * 86_400_000),
                Some(u64::MAX),
            ];
            for (i, wall) in bad.into_iter().enumerate() {
                let tick = 46_000 + 2_000 * i as u64;
                let stamp = clock.sample(&db, tick, wall);
                let (s, boundary) = run(&mut recorder, &mut db, stamp, tick);
                assert!(!boundary && !s.clock_trusted);
                assert_eq!(stamp.ms, T - 42_000 + tick);
                assert_eq!(s.sensors.co2.polls, 23 + i as u64);
                for r in [
                    s.sensors.temperature,
                    s.sensors.humidity,
                    s.sensors.tvoc,
                    s.sensors.co2,
                ] {
                    assert_eq!(r.status, Status::Collecting);
                    assert!(r.value.is_some() && r.age_ms.is_some());
                    assert!(r.sampled_ms.is_none());
                }
                assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 1);
                assert_eq!(
                    number(db.connection(), "SELECT max(observed_ms) FROM readings"),
                    (T + 2000) as i64
                );
            }
            let stamp = clock.sample(&db, 56_000, Some(T + 14_000));
            let (s, _) = run(&mut recorder, &mut db, stamp, 56_000);
            assert!(s.clock_trusted && s.sensors.humidity.value.is_some());
            assert_eq!(s.sensors.co2.sampled_ms, Some(T + 14_000));
            let stamp = clock.sample(&db, 942_000, Some(T + 900_000));
            assert!(run(&mut recorder, &mut db, stamp, 942_000).1);
            drop(db);
            let db = Archive::read_only(&file).unwrap();
            assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 2);
            assert_eq!(
                number(
                    db.connection(),
                    "SELECT count(*) FROM particles WHERE is_quarter=1"
                ),
                2
            );
            assert_eq!(
                number(db.connection(), "SELECT min(slot_ms) FROM quarters"),
                old as i64
            );
        });
    }

    #[test]
    fn busy_checkpoint_retries_on_a_trusted_cycle_without_a_second_request() {
        crate::supervisor::shutdown::fixture("checkpoint-busy", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            let path = dir.join("history.sqlite3");
            let mut db = Archive::open(&path).unwrap();
            let mut recorder = Recorder::new(trh::Heat::default());
            let timeout = number(db.connection(), "PRAGMA busy_timeout");
            db.set_sampling(true).unwrap();
            assert!(number(db.connection(), "PRAGMA busy_timeout") < 200);
            let reader = Connection::open(&path).unwrap();
            reader
                .execute_batch("BEGIN; SELECT count(*) FROM readings")
                .unwrap();
            db.accept(T + 2000, [Some(730.), None, None, None]).unwrap();
            recorder.checkpoint_cycle(&mut db, true, true).unwrap();
            assert!(recorder.checkpoint_due);
            assert_eq!(number(&reader, "SELECT count(*) FROM readings"), 0);
            drop(reader);
            recorder.checkpoint_cycle(&mut db, false, false).unwrap();
            assert!(recorder.checkpoint_due);
            db.accept(T + 6000, [Some(750.), None, None, None]).unwrap();
            recorder.checkpoint_cycle(&mut db, true, false).unwrap();
            assert!(!recorder.checkpoint_due);
            assert_eq!(
                number(
                    db.connection(),
                    "SELECT observed_ms FROM readings WHERE is_quarter=0"
                ),
                T as i64 + 6000
            );
            db.accept(T + 8000, [Some(760.), None, None, None]).unwrap();
            recorder.checkpoint_cycle(&mut db, true, false).unwrap();
            assert_eq!(
                number(db.connection(), "SELECT observed_ms FROM readings"),
                T as i64 + 6000
            );
            db.set_sampling(false).unwrap();
            assert_eq!(number(db.connection(), "PRAGMA busy_timeout"), timeout);
        });
    }

    #[test]
    fn only_busy_history_is_postponed() {
        let failure = |code| -> Result<()> {
            Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None).into())
        };
        for code in [rusqlite::ffi::SQLITE_BUSY, rusqlite::ffi::SQLITE_LOCKED] {
            assert!(soft_busy(failure(code), "test").unwrap().is_none());
        }
        assert!(soft_busy(failure(rusqlite::ffi::SQLITE_FULL), "test").is_err());
        assert!(soft_busy(Err::<(), _>("history stayed busy".into()), "test").is_err());
        assert_eq!(soft_busy(Ok(true), "test").unwrap(), Some(true));
    }

    #[test]
    fn clock_loss_does_not_mask_storage_errors() {
        crate::supervisor::shutdown::fixture("clock-io", |_, dir| {
            let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            let mut recorder = Recorder::new(trh::Heat::default());
            let at = 1_797_336_001_000;
            let values = [Some(610.), None, None, None];
            recorder
                .store_station(&mut db, Stamp::confirmed(at), values, None)
                .unwrap();
            db.connection()
                .execute_batch("PRAGMA query_only=ON")
                .unwrap();
            let gap = Stamp {
                ms: at + 2000,
                trusted: false,
            };
            assert!(recorder.store_station(&mut db, gap, values, None).is_err());
            db.connection()
                .execute_batch("PRAGMA query_only=OFF")
                .unwrap();
            finish_station(db, None, true).unwrap();
            let db = Archive::read_only(&dir.join("history.sqlite3")).unwrap();
            assert_eq!(
                number(db.connection(), "SELECT observed_ms FROM readings"),
                at as i64
            );
        });
    }

    #[test]
    fn independent_station_masks_warmup_and_recovers_per_channel() {
        let mut recorder = Recorder::new(trh::Heat::default());
        for i in 0..21 {
            let mut c = cycle(1000 + i * 2000);
            if i < 7 {
                c.co2 = Err(uart::Error::Protocol(s8::Error::Checksum));
            }
            let row = recorder.process(None, c, i >= 20).unwrap();
            assert_eq!(row[0].is_some(), i >= 7);
            assert_eq!(row[1].is_some(), i >= 19);
            assert_eq!(row[2].is_some(), i >= 19);
            assert_eq!(row[3].is_some(), i >= 20);
        }
    }

    #[test]
    fn all_channels_survive_reopen_and_gaps_restart_climate_window() {
        fixture("window", |db, rec| {
            for n in 0..20 {
                rec.commit(db, cycle(1000 + n * 2000)).unwrap();
            }
            assert_eq!(number(db, "SELECT count(*) FROM observations"), 80);
            assert_eq!(
                number(
                    db,
                    "SELECT sum(ready) FROM observations WHERE sensor IN ('temperature','humidity')"
                ),
                2
            );
            assert_eq!(
                number(
                    db,
                    "SELECT count(*) FROM observations WHERE sensor='co2' AND value=849 AND unit='ppm'"
                ),
                20
            );
            rec.commit(db, cycle(44000)).unwrap();
            assert_eq!(
                number(db, "SELECT sum(ready) FROM observations WHERE at_ms=44000"),
                2
            );
            assert!(rec.commit(db, cycle(43999)).is_err());
            assert_eq!(number(db, "SELECT count(*) FROM observations"), 84);
        });
    }

    #[test]
    fn intermittent_errors_never_repeat_old_values_or_drop_other_channels() {
        fixture("faults", |db, rec| {
            for n in 0..9 {
                let mut c = cycle(1000 + n * 2000);
                if n != 2 {
                    c.co2 = Err(uart::Error::Protocol(s8::Error::Checksum));
                }
                if n == 1 {
                    c.climate = Err(io::Error::other("missing"));
                }
                assert_eq!(rec.commit(db, c).is_err(), n == 8);
            }
            assert_eq!(
                number(db, "SELECT count(*) FROM faults WHERE sensor='co2'"),
                8
            );
            assert_eq!(
                number(db, "SELECT count(*) FROM observations WHERE sensor='tvoc'"),
                9
            );
            assert_eq!(
                number(db, "SELECT count(*) FROM observations WHERE sensor='co2'"),
                1
            );
            assert_eq!(
                number(db, "SELECT count(*) FROM observations WHERE at_ms=3000"),
                1
            );
        });
    }

    #[test]
    fn failed_insert_rolls_back_the_whole_cycle_including_faults() {
        fixture("rollback", |db, rec| {
            rec.commit(db, cycle(1000)).unwrap();
            db.execute_batch("CREATE TRIGGER reject_tvoc BEFORE INSERT ON observations WHEN NEW.sensor='tvoc' BEGIN SELECT RAISE(ABORT,'write failed'); END;").unwrap();
            let mut c = cycle(3000);
            c.co2 = Err(uart::Error::Protocol(s8::Error::Checksum));
            assert!(rec.commit(db, c).is_err());
            assert_eq!(number(db, "SELECT count(*) FROM observations"), 4);
            assert_eq!(number(db, "SELECT count(*) FROM faults"), 0);
        });
    }
}
