//! Physical samples for the local API.
use super::{
    clock::{Stamp, SyncReport},
    particles,
    voc::Progress,
};
use crate::{
    history::archive::Values,
    model::{Reading, Sensors, Status},
    mqtt::Frame,
    sensors::indices::Indices,
};
use air_sensors::Sensor;
use serde::Serialize;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Consecutive failed reads before the first value that mark a sensor as
/// faulty. The direct reader's diagnostics stop at the same count.
const STARTUP_FAILURES: u8 = 6;

#[derive(Clone, Copy, Serialize)]
pub struct Compensation {
    #[serde(flatten)]
    pub(super) humidity: super::voc::Humidity,
    pub(super) humidity_failures: u64,
    pub(super) heat_restored_after_s: Option<u64>,
    pub(super) heat: Option<crate::sensors::trh::Heat>,
}

#[derive(Clone, Copy, Serialize)]
pub struct Snapshot {
    pub version: u8,
    /// Station cycle number. The panel confirms it to the supervisor.
    pub cycle: u64,
    pub simulated: bool,
    pub source: &'static str,
    pub now_ms: u64,
    pub clock_available: bool,
    pub clock_trusted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_sync: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_sync_source: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_sync_error: Option<&'static str>,
    /// Absent until a date was set in this session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtc_saved: Option<bool>,
    // Diagnostics are for /health only. Keep the LCD and MQTT payloads unchanged.
    #[serde(skip)]
    pub compensation: Option<Compensation>,
    pub history_day_offset: bool,
    pub history_day_starts: bool,
    pub history_display: bool,
    #[serde(skip)]
    pub history_pending: bool,
    #[serde(skip)]
    pub history_error: bool,
    pub sensors: Sensors,
    pub indices: Indices,
    /// Owner-requested CO₂ calibration and S8 ABC state. Appliance only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub co2_service: Option<super::calibration::Report>,
    /// The last owner TVOC reset run the station acted on. Appliance only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tvoc_reset_run: Option<u64>,
}

impl From<Snapshot> for Frame {
    fn from(s: Snapshot) -> Self {
        Self {
            now_ms: s.now_ms,
            clock_trusted: s.clock_trusted,
            sensors: s.sensors,
            scenario: None,
        }
    }
}

/// Channel order of [`Values`] and of the station's sensors.
pub(super) const CO2: usize = 0;
pub(super) const TEMPERATURE: usize = 1;
pub(super) const HUMIDITY: usize = 2;
pub(super) const TVOC: usize = 3;

/// One processed attempt of a single sensor channel.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sample {
    /// Usable value after warm-up and filters. `None` while preparing or on error.
    pub(super) value: Option<f32>,
    pub(super) raw: Option<f32>,
    /// Consecutive failed attempts, zero for this one if it succeeded.
    pub(super) failures: u8,
    pub(super) remaining_ms: u64,
    pub(super) progress: Progress,
}

#[derive(Clone, Copy)]
struct State {
    // Clock anchor of the last station cycle.
    updated: Instant,
    pm25_at: Instant,
    at: u64,
    history_quarter: Option<u64>,
    history_error: bool,
    clock_trusted: bool,
    channels: [Reading; 4],
    // Monotonic time of the last attempt, successful or not.
    polled: [Instant; 4],
    // Monotonic time of the value currently held in the channel.
    seen: [Option<Instant>; 4],
    // The value it replaced. A history boundary must not take a later sample.
    previous: [Option<(Instant, f32)>; 4],
    // A channel that has not answered since start is still warming up.
    collected: [bool; 4],
    pm25: Reading,
    time_sync: Option<SyncReport>,
    compensation: Option<Compensation>,
    co2_service: Option<super::calibration::Report>,
    tvoc_reset_run: Option<u64>,
    staged: Option<Staged>,
    // Advances with every station cycle. The panel confirms this number.
    generation: u64,
}

fn millis(d: Duration) -> u64 {
    d.as_millis().try_into().unwrap_or(u64::MAX)
}

impl State {
    /// Move every station time into the past, as if the runners had stalled.
    #[cfg(test)]
    fn rewind(&mut self, by: Duration) {
        self.updated -= by;
        for i in 0..4 {
            self.polled[i] -= by;
            self.seen[i] = self.seen[i].map(|t| t - by);
            self.previous[i] = self.previous[i].map(|(t, v)| (t - by, v));
        }
    }

    /// Wall time of a monotonic instant, only while the clock is trusted.
    fn wall(&self, observed: Instant) -> Option<u64> {
        if !self.clock_trusted || self.at == 0 {
            return None;
        }
        Some(match observed.checked_duration_since(self.updated) {
            Some(later) => self.at.saturating_add(millis(later)),
            None => self
                .at
                .saturating_sub(millis(self.updated.duration_since(observed))),
        })
    }

    fn anchor(&mut self, stamp: Stamp, observed: Instant) {
        self.updated = observed;
        self.generation += 1;
        self.at = stamp.ms;
        self.clock_trusted = stamp.trusted;
    }

    /// Like AirDataController::updateValue/updateState for one channel.
    fn set(&mut self, i: usize, observed: Instant, s: Sample) {
        let wall = self.wall(observed);
        self.polled[i] = observed;
        let c = &mut self.channels[i];
        c.polls += 1;
        c.failures = s.failures.into();
        c.error = (s.failures > 0).then_some("sensor_read");
        c.remaining_ms = s.remaining_ms;
        if let Some(v) = s.value {
            self.previous[i] = self.seen[i].zip(c.value);
            self.seen[i] = Some(observed);
            c.value = Some(v);
            c.raw = s.raw;
            c.sampled_ms = wall;
            c.status = Status::Collecting;
            self.collected[i] = true;
        } else if s.failures > 0 && c.value.is_some() {
            // A transient read error keeps the previous sample with its own
            // time. The age limit hides it, a later failure never renews it.
            c.status = Status::Collecting;
        } else {
            self.seen[i] = None;
            self.previous[i] = None;
            c.value = None;
            c.raw = None;
            // Sensors often miss their first reads after power-up. Until the
            // first value, only a run of failures counts as a fault.
            let warming = !self.collected[i] && s.failures < STARTUP_FAILURES;
            c.status = if s.failures > 0 && !warming {
                Status::Abnormal
            } else if i == TVOC && matches!(s.progress, Progress::Initializing(_)) {
                Status::Initializing
            } else {
                Status::Preparing
            };
        }
        c.startup_ms = match (i, c.status, s.progress) {
            (TVOC, Status::Initializing, Progress::Initializing(_)) => {
                Some(crate::lifecycle::TvocStart::Initialize.delay().as_millis() as u64)
            }
            (TVOC, Status::Preparing, Progress::Preparing { total, .. }) => {
                Some(total.as_millis() as u64)
            }
            _ => None,
        };
    }
}

#[derive(Clone, Copy)]
struct Staged {
    pm25: Reading,
    observed: Instant,
    time_sync: Option<SyncReport>,
    compensation: Option<Compensation>,
}

pub struct Feed(Mutex<State>);

pub(super) fn remaining(progress: Progress) -> u64 {
    match progress {
        Progress::Initializing(left) | Progress::Preparing { left, .. } => left.as_millis() as u64,
        Progress::Ready => 0,
    }
}

fn empty(unit: &'static str, status: Status) -> Reading {
    Reading {
        status,
        powered: status != Status::Disabled,
        unit,
        raw: None,
        value: None,
        sampled_ms: None,
        age_ms: None,
        period_ms: 2000,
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

impl Default for Feed {
    fn default() -> Self {
        let updated = Instant::now();
        Self(Mutex::new(State {
            updated,
            pm25_at: updated,
            at: 0,
            history_quarter: None,
            history_error: false,
            clock_trusted: false,
            channels: [
                Sensor::Co2,
                Sensor::Temperature,
                Sensor::Humidity,
                Sensor::Tvoc,
            ]
            .map(|s| empty(s.unit(), Status::Initializing)),
            polled: [updated; 4],
            seen: [None; 4],
            previous: [None; 4],
            collected: [false; 4],
            pm25: empty(Sensor::Pm25.unit(), Status::Disabled),
            time_sync: None,
            compensation: None,
            co2_service: None,
            tvoc_reset_run: None,
            staged: None,
            generation: 0,
        }))
    }
}

impl Feed {
    pub(super) fn set_history_error(&self, error: bool) {
        self.0.lock().unwrap().history_error = error;
    }

    // The snapshot clock extrapolates between polls, so it can already be
    // in the next quarter while the collector is still sampling or writing.
    pub(super) fn history_processed(&self, ms: u64) {
        self.0.lock().unwrap().history_quarter = Some(ms / crate::archive::STEP);
    }

    /// Stage the independent UART reading. Publish it atomically with the
    /// next cycle so HTTP and MQTT see the same clock for all five channels.
    #[cfg(test)]
    pub(super) fn stage(
        &self,
        pm25: Reading,
        observed: Instant,
        time_sync: Option<SyncReport>,
        compensation: Option<Compensation>,
    ) {
        self.0.lock().unwrap().staged = Some(Staged {
            pm25,
            observed,
            time_sync,
            compensation,
        });
    }

    /// Publish one station cycle with every channel sampled at its start.
    /// Diagnostic captures read all sensors in one sequence.
    pub(super) fn push(
        &self,
        stamp: Stamp,
        values: Values,
        raw: Values,
        failures: [u8; 3],
        climate_run: u32,
        progress: Progress,
    ) {
        let mut state = self.0.lock().unwrap();
        let observed = Instant::now();
        state.anchor(stamp, observed);
        state.compensation = None;
        if let Some(staged) = state.staged.take() {
            state.time_sync = staged.time_sync;
            state.compensation = staged.compensation;
            state.pm25 = staged.pm25;
            state.pm25_at = staged.observed;
        }
        let [climate, voc, co2] = failures;
        for i in 0..4 {
            let remaining_ms = match i {
                TEMPERATURE | HUMIDITY => 20u32.saturating_sub(climate_run) as u64 * 2000,
                TVOC => remaining(progress),
                _ => 0,
            };
            let sample = Sample {
                value: values[i],
                raw: raw[i].filter(|_| values[i].is_some()),
                failures: [co2, climate, climate, voc][i],
                remaining_ms,
                progress: if i == TVOC { progress } else { Progress::Ready },
            };
            state.set(i, observed, sample);
        }
    }

    /// AirRunner: advance the clock, the cycle number and the PM2.5 reading.
    /// The other channels keep the time of their own samples.
    pub(super) fn tick(
        &self,
        stamp: Stamp,
        pm25: Reading,
        observed: Instant,
        time_sync: Option<SyncReport>,
    ) {
        let mut state = self.0.lock().unwrap();
        state.anchor(stamp, observed);
        state.time_sync = time_sync;
        state.pm25 = pm25;
        state.pm25_at = observed;
    }

    /// A sensor runner's processed attempt, published as soon as it arrives.
    pub(super) fn sample(&self, channel: usize, observed: Instant, sample: Sample) {
        self.0.lock().unwrap().set(channel, observed, sample);
    }

    pub(super) fn set_compensation(&self, compensation: Option<Compensation>) {
        self.0.lock().unwrap().compensation = compensation;
    }

    pub(super) fn set_tvoc_reset_run(&self, run: Option<u64>) {
        self.0.lock().unwrap().tvoc_reset_run = run;
    }

    pub(super) fn set_co2_service(&self, report: Option<super::calibration::Report>) {
        self.0.lock().unwrap().co2_service = report;
    }

    /// Wall time of a sample, if the station clock is trusted.
    pub(super) fn wall_ms(&self, observed: Instant) -> Option<u64> {
        self.0.lock().unwrap().wall(observed)
    }

    /// AirDataController::onFifteenMinutesUpdated: the latest usable value of
    /// every channel measured at or before `at`, no older than its age limit.
    pub(super) fn values_at(&self, at: Instant) -> Values {
        let state = self.0.lock().unwrap();
        std::array::from_fn(|i| {
            [
                state.seen[i].zip(state.channels[i].value),
                state.previous[i],
            ]
            .into_iter()
            .flatten()
            .find(|&(seen, _)| {
                at.checked_duration_since(seen)
                    .is_some_and(|age| !state.channels[i].expired(Some(millis(age))))
            })
            .map(|(_, v)| v)
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_with(|_| particles::settings())
    }

    /// MQTT checks every 100 ms. Cache only the PM setting so every report
    /// uses the current age of each reading, including during a stalled poll.
    pub fn publisher(self: Arc<Self>) -> impl Fn() -> Snapshot + Send + Sync {
        self.publisher_with(
            super::profile::DISPLAY,
            particles::settings,
            Duration::from_secs(2),
        )
    }

    fn publisher_with(
        self: Arc<Self>,
        path: impl AsRef<Path> + Send + Sync,
        current: impl Fn() -> Option<u64> + Send + Sync,
        refresh: Duration,
    ) -> impl Fn() -> Snapshot + Send + Sync {
        let cache = Mutex::new(None::<(_, Instant, Option<u64>)>);
        move || {
            self.snapshot_with(|generation| {
                let mut cache = cache.lock().unwrap();
                // The panel commits by rename. Also invalidate on changes to
                // the file or the permissions checked by profile::read.
                let Ok(m) = fs::symlink_metadata(&path) else {
                    *cache = None;
                    return None;
                };
                let key = (
                    generation,
                    m.dev(),
                    m.ino(),
                    m.ctime(),
                    m.ctime_nsec(),
                    m.len(),
                    m.mode(),
                    m.uid(),
                    m.nlink(),
                );
                if let Some((saved, at, run)) = *cache {
                    if saved == key && at.elapsed() < refresh {
                        return run;
                    }
                }
                let run = current();
                *cache = Some((key, Instant::now(), run));
                run
            })
        }
    }

    fn snapshot_with(&self, current: impl FnOnce(u64) -> Option<u64>) -> Snapshot {
        // Release the station lock before checking the committed panel profile.
        // A report, reconnect or HTTP request can arrive between two polls.
        let mut state = *self.0.lock().unwrap();
        if state.pm25.pm25_run.is_some() {
            state.pm25 = particles::for_request(state.pm25, current(state.generation));
        }
        state.snapshot(Instant::now())
    }
}

impl State {
    /// Everything published at `at`. The clock is an argument, so freshness
    /// can be compared with the simulator at the same timestamps.
    fn snapshot(&self, at: Instant) -> Snapshot {
        let mut pm25 = self.pm25;
        let elapsed = at.duration_since(self.updated).as_millis() as u64;
        let now = if self.at == 0 {
            0
        } else {
            self.at.saturating_add(elapsed)
        };
        // UART age was measured before the I²C/S8 reads, not at publication.
        let pm_elapsed = at.duration_since(self.pm25_at).as_millis() as u64;
        pm25.age_ms = pm25
            .age_ms
            .map(|age| age.saturating_add(pm_elapsed))
            .or_else(|| pm25.sampled_ms.and_then(|t| now.checked_sub(t)));
        pm25.remaining_ms = pm25.remaining_ms.saturating_sub(pm_elapsed);
        if pm25.status == Status::Collecting && pm25.expired(pm25.age_ms) {
            pm25.stall();
        }
        // Keep relative ages and live values for the LCD. MQTT requires a
        // confirmed sample timestamp and therefore publishes no guessed dates.
        if !self.clock_trusted {
            pm25.sampled_ms = None;
        }
        // Each channel ages on its own. A stalled runner or an expired sample
        // hides only that number, even while the other sensors keep updating.
        let attempt = |i: usize| millis(at.saturating_duration_since(self.polled[i]));
        let [co2, temperature, humidity, tvoc] = std::array::from_fn(|i| {
            let mut c = self.channels[i];
            let since = attempt(i);
            let age = self.seen[i]
                .filter(|_| c.value.is_some())
                .map(|seen| millis(at.saturating_duration_since(seen)));
            c.age_ms = age.or_else(|| c.sampled_ms.and_then(|t| now.checked_sub(t)));
            if !self.clock_trusted {
                c.sampled_ms = None;
            }
            c.remaining_ms = c.remaining_ms.saturating_sub(since);
            if c.expired(Some(since)) {
                c.stall();
                c.startup_ms = None;
            } else if age.is_some_and(|age| c.expired(Some(age))) {
                if c.failures > 0 {
                    c.status = Status::Abnormal;
                    c.raw = None;
                    c.value = None;
                } else {
                    c.stall();
                }
            }
            c
        });
        let sensors = Sensors {
            co2,
            temperature,
            humidity,
            tvoc,
            pm25,
        };
        Snapshot {
            version: air_sensors::state::VERSION,
            cycle: self.generation,
            simulated: false,
            source: "direct",
            now_ms: now,
            clock_available: self.at != 0,
            clock_trusted: self.clock_trusted,
            time_sync: self.time_sync.map(|s| s.status),
            time_sync_source: self.time_sync.and_then(|s| s.source),
            time_sync_error: self.time_sync.and_then(|s| s.error),
            rtc_saved: self.time_sync.and_then(|s| s.rtc_saved),
            compensation: self
                .compensation
                .filter(|_| !tvoc.expired(Some(attempt(TVOC)))),
            history_day_offset: true,
            history_day_starts: true,
            history_display: true,
            history_pending: self.clock_trusted
                && self.history_quarter != Some(now / crate::archive::STEP),
            history_error: self.history_error,
            sensors,
            indices: crate::model::indices(&sensors),
            co2_service: self.co2_service,
            tvoc_reset_run: self.tvoc_reset_run,
        }
    }
}

#[cfg(test)]
mod parity;
#[cfg(test)]
mod tests;
