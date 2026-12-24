//! One transaction per physical sampling cycle. No polling of SnowApp or its database.
use super::clock::Stamp;
use super::voc::Progress;
use super::{
    battery, climate, co2, create, hardware::Board, heat, insert, particles, probe, text, Point,
    Result,
};
use crate::{
    history::archive::{Archive, Values, CHANNELS},
    sensors::{s8, trh, tvoc, uart},
};
use rusqlite::{params, Connection};

mod publisher;
mod runner;
mod session;
use std::{
    io::{self, Write},
    path::Path,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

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

/// Checkpoints that fail are tried again in the next cycles, as a busy
/// database is free soon, and then once a minute.
const CHECKPOINT_RETRIES: u32 = 5;
const CHECKPOINT_PAUSE: u32 = 30;

struct Recorder {
    offsets: air_offsets::Offsets,
    filter: trh::Filter,
    heat_restored_after_s: Option<u64>,
    checkpoint_due: bool,
    checkpoint_failures: u32,
    // Cycles left until the next attempt.
    checkpoint_pause: u32,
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
            checkpoint_failures: 0,
            checkpoint_pause: 0,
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
            if archive.is_behind(stamp.ms) && !archive.rewind(stamp.ms)? {
                return Ok(false);
            }
            return self.archive_cycle(archive, stamp.ms, values, pm);
        }
        // Only the last confirmed sample can be saved here. Clearing the
        // pending slot also prevents bridging a gap on clock recovery.
        archive.strand();
        self.checkpoint_due |= !self.checkpoint(archive)?;
        Ok(false)
    }

    /// Call once a cycle. True when everything is saved.
    fn checkpoint(&mut self, archive: &mut Archive) -> Result<bool> {
        if self.checkpoint_pause > 0 {
            self.checkpoint_pause -= 1;
            return Ok(false);
        }
        let saved = soft_storage(archive.checkpoint(), "checkpoint")?.is_some();
        if saved {
            self.checkpoint_failures = 0;
        } else {
            self.checkpoint_failures += 1;
            if self.checkpoint_failures > CHECKPOINT_RETRIES {
                self.checkpoint_pause = CHECKPOINT_PAUSE - 1;
            }
        }
        Ok(saved)
    }

    /// The quick attempts did not help, so this is no busy reader.
    fn checkpoint_failing(&self) -> bool {
        self.checkpoint_failures > CHECKPOINT_RETRIES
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
            self.checkpoint_due = !self.checkpoint(archive)?;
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
    let board = Board::device();
    let (bus, sys) = (board.bus(), board.sys());
    let mut archive = super::station::if_installed()?;
    let mut sensor = co2::Sensor::acquire(board.configured()?, Some(handoff))?;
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
        let climate = climate(&bus, &sys);
        let voc = tvoc::Correction::default().read(&bus);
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
    let trial = battery::Trial::configure(dev)?;
    let lock = std::fs::File::open(device_paths::ROOT)?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
    let mut archive = board::acquire()?.ok_or("run --setup-station first")?;
    let mut session = session::RunSession::new(owner, dev, duration, trial)?;
    let Some((seed, warm, clock, hardware)) =
        board::startup(&archive, owner, session.boot_mode(), || {
            session.stop_requested()
        })?
    else {
        return archive.checkpoint();
    };
    if session.log(format_args!(
        "sensor_power=enabled tvoc_prepare_s={} baseline_verified={}",
        warm.delay().as_secs(),
        matches!(warm, crate::lifecycle::TvocStart::Prepare(_))
    ))? || session.stop_requested()?
    {
        return archive.checkpoint();
    }
    archive.set_sampling(true)?;
    let sensor = co2::Sensor::acquire(hardware.co2, owner)?;
    let mut pm = particles::Worker::start(owner, dev, session.is_appliance(), clock.origin)?;
    let start = Instant::now();
    let until = duration.map(|s| start + Duration::from_secs(s));
    let mut next = start;
    let nodes = Board::device();
    let bus = nodes.bus();
    let mut air = runner::Station::new(
        Recorder::new(trh::Heat::default()),
        super::voc::Sensor::new(&bus, warm),
        seed,
        start,
    );
    feed.set_compensation(Some(air.compensation()));
    let mut publisher = publisher::Publisher::new(
        clock,
        dev,
        session.is_appliance(),
        hardware.co2_calibration,
        &archive,
    )?;
    let (runners, probes) =
        runner::Runners::start(sensor, publisher.calibration_control(), &nodes, start)?;
    // Keep ownership of the ports and archive here even if a dev check fails.
    // Errors inside the loop must not bypass the last checkpoint or PM stop.
    let outcome = (|| -> Result<()> {
        while until.is_none_or(|end| next < end) {
            // Sensor results arrive on their own schedules and are published
            // at once. This cycle only reads the current values.
            air.pump(feed, &archive, &probes, &runners, session.wake(next, start));
            if session.should_stop(until, start, hardware.co2)? {
                break;
            }
            let cycle = publisher.publish(feed, &mut air, &mut archive, &mut pm, &session)?;
            let checkpoint = session.accept_cycle(hardware.co2, &cycle, air.failures)?;
            air.recorder
                .checkpoint_cycle(&mut archive, cycle.stamp.trusted, checkpoint)?;
            if session.arm_after_first_cycle()? {
                publisher.start_recovery(&archive);
            }
            if session.report_cycle(&cycle, air.last_probe, air.failures)? {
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
    drop(publisher);
    runners.stop();
    session.finish(archive, outcome.and(pm.stop()), start)
}

/// A full disk or a damaged database must not stop the measurements. The
/// archive keeps unsaved quarters in memory and reports when it starts failing.
fn soft_storage<T>(outcome: Result<T>, what: &str) -> Result<Option<T>> {
    match outcome {
        Ok(v) => Ok(Some(v)),
        Err(e) if crate::history::archive::is_storage(&*e) => {
            if crate::history::archive::is_busy(&*e) {
                air_journal::report!("{what} postponed: {e}");
            }
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests;
