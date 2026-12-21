//! Independent sensor runners after SnowApp's CO2Runner, TRHRunner and
//! TVOCRunner. Each thread performs only its own I/O on a 2 s schedule and
//! sends the result with its measurement time. The station thread processes a
//! result as soon as it arrives and updates that channel in the [`Feed`], the
//! counterpart of AirDataController. The screen, MQTT and history read the
//! current values from there and never wait for a sensor.
use super::{co2_point, voc_point, Point, Recorder, PERIOD};
use crate::{
    history::archive::Archive,
    live::{
        calibration, climate,
        co2::Sensor,
        feed::{self, Compensation, Feed, Sample},
        hardware::Board,
        station::HeatSeed,
        voc::{self, Progress},
    },
    sensors::{s8, trh, tvoc, uart},
};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// A longer pause between climate samples restarts the heat warm-up.
const CLIMATE_GAP: Duration = Duration::from_millis(3000);
/// The station stops its supervisor heartbeat when no runner has reported
/// for this long. One working timer must not hide that all sensors stopped.
pub(super) const RUNNERS_SILENCE: Duration = Duration::from_secs(10);
const CO2_TIMEOUT: Duration = Duration::from_millis(1200);
const NO_HUMIDITY: u64 = u64::MAX;

/// One observation: when it was taken and what the driver or decoder returned.
/// Everything after this point works the same for real, simulated and faulty
/// sensors. Only the closures given to [`Runners::spawn`] touch a device.
pub(super) enum Probe {
    Co2(Instant, Result<s8::Reading, uart::Error>),
    Climate(Instant, io::Result<(trh::Sample, trh::DeviceState)>),
    Tvoc(Instant, Option<voc::Written>, io::Result<tvoc::Reading>),
}

impl Probe {
    fn observed(&self) -> Instant {
        match self {
            Self::Co2(at, _) | Self::Climate(at, _) | Self::Tvoc(at, _, _) => *at,
        }
    }
}

pub(super) struct Runners {
    stop: Arc<AtomicBool>,
    humidity: Arc<AtomicU64>,
    clean: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Runners {
    /// Start the production sensors. `board` supplies the driver directories.
    pub(super) fn start(
        mut co2: Sensor,
        control: Arc<calibration::Control>,
        board: &Board,
        start: Instant,
    ) -> io::Result<(Self, Receiver<Probe>)> {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let humidity = Arc::new(AtomicU64::new(NO_HUMIDITY));
        let target = humidity.clone();
        let clean = Arc::new(AtomicBool::new(false));
        let cleaning = clean.clone();
        let mut runners = Self {
            stop,
            humidity,
            clean,
            threads: Vec::with_capacity(3),
        };
        let mut service = calibration::Service::default();
        runners.spawn("co2", start, &tx, move || {
            co2.calibrate(&mut service, &control, Instant::now());
            let r = co2.sample(CO2_TIMEOUT);
            let at = Instant::now();
            service.observe(at, &r);
            Probe::Co2(at, r)
        })?;
        let (bus, sys) = (board.bus(), board.sys());
        runners.spawn("trh", start, &tx, move || {
            let r = climate(&bus, &sys);
            Probe::Climate(Instant::now(), r)
        })?;
        let bus = board.bus();
        runners.spawn("tvoc", start, &tx, move || {
            let h = target.load(Ordering::Relaxed);
            let humidity = u32::try_from(h).ok().filter(|_| h != NO_HUMIDITY);
            if cleaning.swap(false, Ordering::Relaxed) {
                voc::clean(&bus);
            }
            let (written, r) = voc::measure(&bus, humidity);
            Probe::Tvoc(Instant::now(), written, r)
        })?;
        Ok((runners, rx))
    }

    #[cfg(test)]
    pub(super) fn idle() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            humidity: Arc::new(AtomicU64::new(NO_HUMIDITY)),
            clean: Arc::new(AtomicBool::new(false)),
            threads: Vec::new(),
        }
    }

    pub(super) fn spawn(
        &mut self,
        name: &str,
        start: Instant,
        tx: &Sender<Probe>,
        mut read: impl FnMut() -> Probe + Send + 'static,
    ) -> io::Result<()> {
        let tx = tx.clone();
        let stop = self.stop.clone();
        let handle = thread::Builder::new()
            .name(format!("{name}-runner"))
            .spawn(move || {
                let mut next = start;
                loop {
                    // Short slices, so stop() never waits for a full period.
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        let now = Instant::now();
                        if now >= next {
                            break;
                        }
                        thread::sleep((next - now).min(Duration::from_millis(100)));
                    }
                    if tx.send(read()).is_err() {
                        return;
                    }
                    next += PERIOD;
                    let now = Instant::now();
                    while next <= now {
                        next += PERIOD;
                    }
                }
            })?;
        self.threads.push(handle);
        Ok(())
    }

    /// The compensation the TVOC runner writes before its next read.
    pub(super) fn set_humidity(&self, value: Option<u32>) {
        self.humidity
            .store(value.map_or(NO_HUMIDITY, u64::from), Ordering::Relaxed);
    }

    /// Wait up to 5 s. A runner stuck inside a driver call is left behind:
    /// the process exit releases its device.
    pub(super) fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        let end = Instant::now() + Duration::from_secs(5);
        for t in self.threads {
            while !t.is_finished() && Instant::now() < end {
                thread::sleep(Duration::from_millis(20));
            }
            if t.is_finished() {
                let _ = t.join();
            } else {
                air_journal::report!("{} did not stop", t.thread().name().unwrap_or("runner"));
            }
        }
    }
}

/// Station-side processing of the runners' results.
pub(super) struct Station<'a> {
    pub(super) recorder: Recorder,
    pub(super) gas: voc::Sensor<'a>,
    seed: HeatSeed,
    /// Consecutive failures of climate, TVOC and CO2.
    pub(super) failures: [u8; 3],
    last_climate: Option<Instant>,
    start: Instant,
    pub(super) last_probe: Instant,
}

impl<'a> Station<'a> {
    pub(super) fn new(
        recorder: Recorder,
        gas: voc::Sensor<'a>,
        seed: HeatSeed,
        start: Instant,
    ) -> Self {
        Self {
            recorder,
            gas,
            seed,
            failures: [0; 3],
            last_climate: None,
            start,
            last_probe: start,
        }
    }

    /// The owner's TVOC reset, from now.
    pub(super) fn reset_tvoc(&mut self) {
        self.gas
            .reset(Instant::now().saturating_duration_since(self.start));
    }

    pub(super) fn compensation(&self) -> Compensation {
        Compensation {
            humidity: self.gas.humidity,
            humidity_failures: self.gas.humidity_failures,
            heat_restored_after_s: self.recorder.heat_restored_after_s,
            heat: self.recorder.heat(),
        }
    }

    /// Process runner results until `until`, each as soon as it arrives.
    pub(super) fn pump(
        &mut self,
        feed: &Feed,
        archive: &Archive,
        probes: &Receiver<Probe>,
        runners: &Runners,
        until: Instant,
    ) {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match probes.recv_timeout(left) {
                Ok(probe) => {
                    self.handle(feed, archive, probe);
                    runners.set_humidity(self.gas.target());
                    let elapsed = Instant::now().saturating_duration_since(self.start);
                    if self.gas.clean_due(elapsed) {
                        runners.clean.store(true, Ordering::Relaxed);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return,
                Err(RecvTimeoutError::Disconnected) => {
                    thread::sleep(left);
                    return;
                }
            }
        }
    }

    fn fail(&mut self, i: usize, name: &str, message: &str) -> u8 {
        air_journal::report!("{name} error: {message}");
        self.failures[i] = self.failures[i].saturating_add(1);
        self.failures[i]
    }

    fn publish(feed: &Feed, channel: usize, at: Instant, p: &Point, progress: Progress) {
        let remaining_ms = if channel == feed::TVOC {
            feed::remaining(progress)
        } else {
            0
        };
        feed.sample(
            channel,
            at,
            Sample {
                value: p.ready.then_some(p.value),
                raw: Some(p.raw),
                failures: 0,
                remaining_ms,
                progress,
            },
        );
    }

    pub(super) fn handle(&mut self, feed: &Feed, archive: &Archive, probe: Probe) {
        let at = probe.observed();
        self.last_probe = self.last_probe.max(at);
        match probe {
            Probe::Co2(at, r) => match co2_point(r) {
                Ok(p) => {
                    self.failures[2] = 0;
                    Self::publish(feed, feed::CO2, at, &p, Progress::Ready);
                }
                Err(e) => {
                    let failures = self.fail(2, "co2", &e);
                    feed.sample(feed::CO2, at, failed(failures, 0, Progress::Ready));
                }
            },
            Probe::Climate(at, r) => {
                if self
                    .last_climate
                    .replace(at)
                    .is_some_and(|last| at.saturating_duration_since(last) > CLIMATE_GAP)
                {
                    self.recorder.climate_run = 0;
                }
                self.recorder
                    .restore_heat(&mut self.seed, feed.wall_ms(at), &r);
                let points = self.recorder.climate(r);
                let remaining_ms = 20u32.saturating_sub(self.recorder.climate_run) as u64 * 2000;
                match points {
                    Ok([t, h]) => {
                        self.failures[0] = 0;
                        for (channel, p) in [(feed::TEMPERATURE, &t), (feed::HUMIDITY, &h)] {
                            feed.sample(
                                channel,
                                at,
                                Sample {
                                    value: p.ready.then_some(p.value),
                                    raw: Some(p.raw),
                                    failures: 0,
                                    remaining_ms,
                                    progress: Progress::Ready,
                                },
                            );
                        }
                        let mut values = [None; 4];
                        values[feed::TEMPERATURE] = t.ready.then_some(t.value);
                        values[feed::HUMIDITY] = h.ready.then_some(h.value);
                        self.gas.compensate_next(values);
                    }
                    Err(e) => {
                        let failures = self.fail(0, "climate", &e);
                        for channel in [feed::TEMPERATURE, feed::HUMIDITY] {
                            feed.sample(
                                channel,
                                at,
                                failed(failures, remaining_ms, Progress::Ready),
                            );
                        }
                    }
                }
            }
            Probe::Tvoc(at, written, r) => {
                self.gas.written(written);
                let elapsed = at.saturating_duration_since(self.start);
                let measured = r.is_ok();
                if let Err(e) =
                    self.gas
                        .check_baseline(archive, feed.wall_ms(at), elapsed, measured)
                {
                    air_journal::report!("baseline not saved: {e}");
                }
                let progress = self.gas.progress(elapsed);
                match voc_point(r, progress == Progress::Ready) {
                    Ok(p) => {
                        self.failures[1] = 0;
                        Self::publish(feed, feed::TVOC, at, &p, progress);
                    }
                    Err(e) => {
                        let failures = self.fail(1, "tvoc", &e);
                        let left = feed::remaining(progress);
                        feed.sample(feed::TVOC, at, failed(failures, left, progress));
                    }
                }
            }
        }
        feed.set_compensation(Some(self.compensation()));
    }
}

fn failed(failures: u8, remaining_ms: u64, progress: Progress) -> Sample {
    Sample {
        value: None,
        raw: None,
        failures,
        remaining_ms,
        progress,
    }
}
