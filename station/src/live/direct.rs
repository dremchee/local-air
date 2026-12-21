//! One transaction per physical sampling cycle. No polling of SnowApp or its database.
use super::clock::{Boot, Recovery, Stamp};
use super::voc::Progress;
use super::{
    battery, calibration,
    co2::{self, Co2},
    create, device, heat, insert, particles, probe, text, Point, Result,
};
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
                        sensor: air_sensors::Sensor::Temperature.key(),
                        raw: sample.milli_celsius as f32 / 1000.0,
                        value: r.celsius,
                        unit: "°C",
                        ready,
                    },
                    Point {
                        sensor: air_sensors::Sensor::Humidity.key(),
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
                    air_journal::report!("{name} error: {message}");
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
        sensor: air_sensors::Sensor::Tvoc.key(),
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
        sensor: air_sensors::Sensor::Co2.key(),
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
    let mut sensor = co2::Sensor::acquire(co2::configured()?, Some(handoff))?;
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
        let co2 = sensor.sample(Duration::from_millis(1200));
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
                } else if exe == device_paths::Programs::running().service_path()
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
    let Some((seed, warm, mut clock, kind)) =
        board::startup(&archive, owner, mode, stop_requested)?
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
    let sensor = co2::Sensor::acquire(kind, owner)?;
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
    let calibration_supported = sensor.calibration_supported();
    let co2_control = calibration::Control::new();
    let mut tvoc_resets = super::voc::ResetRuns::load(&archive)?;
    let (runners, probes) = runner::Runners::start(sensor, co2_control.clone(), bus, start)?;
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
                co2::available(kind, None)?;
            }
            let observed = Instant::now();
            let tick = observed.duration_since(clock.origin).as_millis() as u64;
            let mut pm_request = None;
            let mut tvoc_reset = None;
            let stamp = air.recorder.begin_observation(display, |snapshot| {
                // Only the appliance reads the panel's profile. Development
                // runs never issue calibration commands.
                if display.is_some() {
                    if calibration_supported {
                        co2_control.set_request(calibration::request(snapshot));
                    }
                    tvoc_reset = super::voc::reset_request(snapshot);
                }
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
            if display.is_some() {
                feed.set_co2_service(co2_control.report());
                if tvoc_resets.take(&archive, tvoc_reset)? {
                    air_journal::report!("TVOC reset requested by the owner");
                    air.reset_tvoc();
                }
                feed.set_tvoc_reset_run(tvoc_resets.applied());
            }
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
            // Do not let the other runners qualify a blind SCD30 trial.
            if kind == Co2::Scd30 && (6..=20).contains(&count) && values[super::feed::CO2].is_none()
            {
                return Err("SCD30 did not deliver fresh CO2 during startup".into());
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
                air_journal::report!("sensor runners stalled={stalled}");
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
            air_journal::report!("last checkpoint failed: {e}");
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
            air_journal::report!("{what} postponed: {e}");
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
mod tests;
