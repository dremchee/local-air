//! A deterministic, in-memory replay. Virtual milliseconds start at zero.
//! Each source has its own deadline. Only the SHT3x pair shares an acquisition.
pub mod frames;
mod recording;
pub mod reset;
pub mod storage;

use crate::{
    history::{self, State},
    lifecycle::{tvoc_start, Monitor},
    sensors::{indices::Indices, trh},
};
use recording::Sample;
use serde::Serialize;
use std::time::Duration;

#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Scenario {
    Warm,
    Restart,
    Cold,
    Faults,
    Power,
    Reset,
    Day,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Disabled,
    Preparing,
    Initializing,
    Collecting,
    Stale,
    Abnormal,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Reading {
    pub status: Status,
    pub powered: bool,
    pub unit: &'static str,
    pub raw: Option<f32>,
    pub value: Option<f32>,
    pub sampled_ms: Option<u64>,
    pub age_ms: Option<u64>,
    pub period_ms: u64,
    pub stale_after_ms: u64,
    pub remaining_ms: u64,
    /// Length of the active startup interval, independent of poll time or UTC.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup_ms: Option<u64>,
    /// Omitted for simulations and non-particle channels. Identifies one user start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pm25_run: Option<u64>,
    /// The owner's night schedule has the particle sensor switched off.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pm25_paused: bool,
    pub polls: u64,
    pub failures: u64,
    pub error: Option<&'static str>,
}

impl Reading {
    pub(crate) fn fresh_value(&self, age_ms: Option<u64>) -> Option<f32> {
        self.value.filter(|&x| {
            self.powered
                && self.status == Status::Collecting
                && age_ms.is_some_and(|age| age < self.stale_after_ms)
                && history::valid(x)
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Sensors {
    pub co2: Reading,
    pub pm25: Reading,
    pub temperature: Reading,
    pub humidity: Reading,
    pub tvoc: Reading,
}

impl Sensors {
    pub fn get(&self, sensor: air_sensors::Sensor) -> Reading {
        use air_sensors::Sensor;
        match sensor {
            Sensor::Pm25 => self.pm25,
            Sensor::Tvoc => self.tvoc,
            Sensor::Co2 => self.co2,
            Sensor::Humidity => self.humidity,
            Sensor::Temperature => self.temperature,
        }
    }

    /// Any station sensor runner has reported. Each sensor has its own
    /// timer, so a delayed CO2 reading must not hold back the others.
    pub fn polled(&self) -> bool {
        [&self.co2, &self.temperature, &self.humidity, &self.tvoc]
            .iter()
            .any(|r| r.polls > 0)
    }

    fn climate_paired(&self) -> bool {
        // Live samples still have a monotonic age when the RTC is unavailable.
        self.temperature.sampled_ms == self.humidity.sampled_ms
            && self.temperature.age_ms == self.humidity.age_ms
    }

    pub(crate) fn indices(&self) -> Indices {
        let fresh = |r: Reading| r.fresh_value(r.age_ms);
        Indices::from_sample(
            fresh(self.co2),
            fresh(self.temperature).filter(|_| self.climate_paired()),
            fresh(self.humidity),
        )
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct Snapshot {
    pub version: u8,
    pub simulated: bool,
    pub scenario: Scenario,
    pub now_ms: u64,
    pub device: trh::DeviceState,
    pub sensors: Sensors,
    pub indices: Indices,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset: Option<reset::Report>,
}

struct Channel {
    monitor: Monitor,
    unit: &'static str,
    period: u64,
    raw: Option<f32>,
    polls: u64,
    failures: u64,
    error: Option<&'static str>,
}

impl Channel {
    fn new(unit: &'static str, period: u64, start: u64) -> Self {
        Self {
            monitor: Monitor::new(Duration::from_millis(start)),
            unit,
            period,
            raw: None,
            polls: 0,
            failures: 0,
            error: None,
        }
    }

    fn disable(&mut self) {
        self.monitor.disable();
        self.raw = None;
        self.error = None;
        self.failures = 0;
    }

    fn record(&mut self, at: u64, result: Result<Sample, &'static str>) {
        self.polls += 1;
        match result {
            Ok(s) => {
                self.raw = Some(s.raw);
                self.error = None;
                self.failures = 0;
            }
            Err(error) => {
                self.error = Some(error);
                self.failures += 1;
            }
        }
        self.monitor
            .sample(Duration::from_millis(at), result.ok().map(|s| s.value));
    }

    fn reading(&mut self, now_ms: u64, next: u64) -> Reading {
        let now = Duration::from_millis(now_ms);
        let stale_after_ms = 3 * self.period;
        let value = self
            .monitor
            .current(now, Duration::from_millis(stale_after_ms));
        let status = match self.monitor.poll(now) {
            State::Disabled => Status::Disabled,
            State::Abnormal => Status::Abnormal,
            State::Initializing => Status::Initializing,
            State::Preparing => Status::Preparing,
            State::Collecting(_) if value.is_none() => Status::Stale,
            State::Collecting(_) => Status::Collecting,
        };
        let sampled_ms = self.monitor.last_success().map(|t| t.as_millis() as u64);
        Reading {
            status,
            powered: status != Status::Disabled,
            unit: self.unit,
            raw: value.and(self.raw),
            value,
            sampled_ms,
            age_ms: sampled_ms.map(|t| now_ms - t),
            period_ms: self.period,
            stale_after_ms,
            startup_ms: None,
            pm25_run: None,
            pm25_paused: false,
            remaining_ms: if status == Status::Preparing {
                next.saturating_sub(now_ms)
            } else {
                0
            },
            polls: self.polls,
            failures: self.failures,
            error: self.error,
        }
    }
}

pub struct Simulation {
    scenario: Scenario,
    now: u64,
    co2: Channel,
    pm25: Channel,
    temperature: Channel,
    humidity: Channel,
    tvoc: Channel,
    filter: trh::Filter,
    pm_enabled: bool,
    tvoc_ready: u64,
    tvoc_startup: u64,
    next_co2: u64,
    next_pm: u64,
    next_trh: u64,
    next_voc: u64,
}

fn tvoc_delay(age: Option<Duration>) -> u64 {
    tvoc_start(age, age.is_some(), Duration::from_secs(720))
        .delay()
        .as_millis() as u64
}

impl Simulation {
    pub fn new(scenario: Scenario, pm_enabled: bool) -> Self {
        let cold = matches!(scenario, Scenario::Cold | Scenario::Day);
        let starting = cold || scenario == Scenario::Restart;
        let tvoc_ready = match scenario {
            Scenario::Warm | Scenario::Faults | Scenario::Power | Scenario::Reset => 0,
            Scenario::Cold | Scenario::Day => tvoc_delay(None),
            Scenario::Restart => tvoc_delay(Some(Duration::from_secs(850))),
        };
        let mut pm25 = Channel::new("µg/m³", 1000, 0);
        if !pm_enabled {
            pm25.disable();
        }
        let co2 = Channel::new("ppm", 2100, 0);
        let temperature = Channel::new("°C", 2000, 0);
        Self {
            scenario,
            now: 0,
            pm_enabled,
            tvoc_ready,
            tvoc_startup: tvoc_ready,
            next_co2: if starting { co2.period } else { 0 },
            next_pm: if starting { pm25.period } else { 0 },
            next_trh: if starting { temperature.period } else { 0 },
            next_voc: tvoc_ready,
            co2,
            pm25,
            temperature,
            humidity: Channel::new("%", 2000, 0),
            tvoc: Channel::new("ppb", 2000, tvoc_ready),
            filter: recording::filter(cold),
        }
    }

    fn power_cycle(&mut self, now: u64) {
        const OFF: u64 = 10_000;
        const ON: u64 = 20_000;
        if self.now < OFF && now >= OFF {
            self.run_until(OFF - 1);
            for channel in [
                &mut self.co2,
                &mut self.pm25,
                &mut self.temperature,
                &mut self.humidity,
                &mut self.tvoc,
            ] {
                channel.disable();
            }
        }
        if self.now < ON && now >= ON {
            let start = Duration::from_millis(ON);
            self.co2.monitor.enable(start);
            self.temperature.monitor.enable(start);
            self.humidity.monitor.enable(start);
            if self.pm_enabled {
                self.pm25.monitor.enable(start);
            }
            self.next_co2 = ON + self.co2.period;
            self.next_trh = ON + self.temperature.period;
            self.next_pm = ON + self.pm25.period;
            self.tvoc_startup = tvoc_delay(Some(Duration::from_millis(ON - OFF)));
            self.tvoc_ready = ON + self.tvoc_startup;
            self.next_voc = self.tvoc_ready;
            self.tvoc
                .monitor
                .enable(Duration::from_millis(self.tvoc_ready));
        }
        if !(OFF..ON).contains(&now) {
            self.run_until(now);
        }
    }

    fn run_until(&mut self, end: u64) {
        let faults = self.scenario == Scenario::Faults;
        loop {
            let at = self
                .next_co2
                .min(self.next_pm)
                .min(self.next_trh)
                .min(self.next_voc);
            if at > end {
                break;
            }
            let phase = at % 84_000;
            if at == self.next_co2 {
                self.next_co2 += self.co2.period;
                self.co2
                    .record(at, recording::co2(faults && (4200..16800).contains(&phase)));
            }
            if at == self.next_pm {
                self.next_pm += self.pm25.period;
                if self.pm_enabled {
                    match (faults, phase) {
                        (true, 18000) => self.pm25.disable(),
                        (true, 18001..=23999) => {}
                        (true, 24000) => self.pm25.monitor.enable(Duration::from_millis(at)),
                        _ => self.pm25.record(
                            at,
                            recording::pm25(faults && (27000..33000).contains(&phase)),
                        ),
                    }
                }
            }
            if at == self.next_trh {
                self.next_trh += self.temperature.period;
                let pair = recording::climate(
                    self.temperature.polls,
                    faults && (34000..46000).contains(&phase),
                    recording::device(self.scenario, at),
                    &mut self.filter,
                );
                self.temperature.record(at, pair.map(|p| p.0));
                self.humidity.record(at, pair.map(|p| p.1));
            }
            if at == self.next_voc {
                self.next_voc += self.tvoc.period;
                self.tvoc.record(
                    at,
                    recording::voc(self.tvoc.polls, faults && (46000..58000).contains(&phase)),
                );
            }
        }
    }

    /// Run all due events, even if the caller skipped a deadline. API reads never
    /// consume a frame. The fault cycle is a multiple of each source period.
    pub fn advance_to(&mut self, now_ms: u64) -> Snapshot {
        let now = self.now.max(now_ms);
        match self.scenario {
            Scenario::Power => self.power_cycle(now),
            Scenario::Reset => self.reset_until(now),
            _ => self.run_until(now),
        }
        let reset = (self.scenario == Scenario::Reset).then(|| reset::Report::at(now));
        self.snapshot(now, reset)
    }

    fn snapshot(&mut self, now: u64, reset: Option<reset::Report>) -> Snapshot {
        self.now = now;
        let mut tvoc = self.tvoc.reading(self.now, self.next_voc);
        if self.now < self.tvoc_ready {
            tvoc.status = if matches!(self.scenario, Scenario::Cold | Scenario::Day) {
                Status::Initializing
            } else {
                Status::Preparing
            };
            tvoc.remaining_ms = self.tvoc_ready - self.now;
            tvoc.startup_ms = Some(self.tvoc_startup);
        }
        let mut co2 = self.co2.reading(self.now, self.next_co2);
        if let Some(report) = reset {
            report.apply(&mut co2, &mut tvoc);
        }
        let sensors = Sensors {
            co2,
            pm25: self.pm25.reading(self.now, self.next_pm),
            temperature: self.temperature.reading(self.now, self.next_trh),
            humidity: self.humidity.reading(self.now, self.next_trh),
            tvoc,
        };
        Snapshot {
            reset,
            version: 1,
            simulated: true,
            scenario: self.scenario,
            now_ms: self.now,
            device: recording::device(self.scenario, now),
            sensors,
            indices: sensors.indices(),
        }
    }
}
