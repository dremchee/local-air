//! Measurement state shared by physical sensors, simulation and publishers.
use crate::{history, sensors::indices::Indices};
use serde::Serialize;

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

    pub(crate) fn climate_paired(&self) -> bool {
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
