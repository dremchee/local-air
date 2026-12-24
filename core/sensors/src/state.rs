//! The version 1 collector state contract. The collector publishes complete
//! readings; the panel also accepts older packets with optional metadata.
use crate::Sensor;
use serde::Serialize;
use serde_json::Value;

pub const VERSION: u8 = 1;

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

impl Status {
    pub fn from_key(key: &str) -> Self {
        match key {
            "disabled" => Self::Disabled,
            "preparing" => Self::Preparing,
            "initializing" => Self::Initializing,
            "collecting" => Self::Collecting,
            "stale" => Self::Stale,
            _ => Self::Abnormal,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Preparing => "preparing",
            Self::Initializing => "initializing",
            Self::Collecting => "collecting",
            Self::Stale => "stale",
            Self::Abnormal => "abnormal",
        }
    }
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

pub fn valid_reading(value: f32) -> bool {
    value.is_finite() && value != 99999.0
}

impl Reading {
    /// The one age limit of a sample. A sample without a known age is too old.
    pub fn expired(&self, age_ms: Option<u64>) -> bool {
        age_ms.is_none_or(|age| age >= self.stale_after_ms)
    }

    /// Hide the number of a reader that stopped answering.
    pub fn stall(&mut self) {
        self.status = Status::Stale;
        self.raw = None;
        self.value = None;
        self.error = Some("poll_stalled");
    }

    pub fn fresh_value(&self, age_ms: Option<u64>) -> Option<f32> {
        self.value.filter(|&x| {
            self.powered
                && self.status == Status::Collecting
                && !self.expired(age_ms)
                && valid_reading(x)
        })
    }
}

/// The same named sensor fields are used in live and simulated packets.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
pub struct Sensors<R = Reading> {
    pub co2: R,
    pub pm25: R,
    pub temperature: R,
    pub humidity: R,
    pub tvoc: R,
}

impl<R: Copy> Sensors<R> {
    pub fn get(&self, sensor: Sensor) -> R {
        match sensor {
            Sensor::Pm25 => self.pm25,
            Sensor::Tvoc => self.tvoc,
            Sensor::Co2 => self.co2,
            Sensor::Humidity => self.humidity,
            Sensor::Temperature => self.temperature,
        }
    }

    pub fn get_mut(&mut self, sensor: Sensor) -> &mut R {
        match sensor {
            Sensor::Pm25 => &mut self.pm25,
            Sensor::Tvoc => &mut self.tvoc,
            Sensor::Co2 => &mut self.co2,
            Sensor::Humidity => &mut self.humidity,
            Sensor::Temperature => &mut self.temperature,
        }
    }
}

impl Sensors<Reading> {
    /// Any station sensor runner has reported. Each sensor has its own timer.
    pub fn polled(&self) -> bool {
        [&self.co2, &self.temperature, &self.humidity, &self.tvoc]
            .iter()
            .any(|r| r.polls > 0)
    }

    pub fn climate_paired(&self) -> bool {
        self.temperature.sampled_ms == self.humidity.sampled_ms
            && self.temperature.age_ms == self.humidity.age_ms
    }
}

/// The panel preserves the precision of the JSON number and the distinction
/// between absent metadata and zero. Old recordings may have only a status
/// and a value; an invalid optional field is treated as unavailable.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sample {
    pub status: Option<Status>,
    pub raw: Option<f64>,
    pub value: Option<f64>,
    pub sampled_ms: Option<u64>,
    pub age_ms: Option<u64>,
    pub stale_after_ms: Option<u64>,
    pub remaining_ms: Option<u64>,
    /// None means an older collector omitted the field. Some(None) means an
    /// explicit invalid value, which must not authorize the legacy timer.
    pub startup_ms: Option<Option<u64>>,
    pub pm25_run: Option<u64>,
    pub pm25_paused: bool,
    pub polls: Option<u64>,
    pub failures: Option<u64>,
}

impl Sample {
    pub fn decode(item: &Value) -> Self {
        Self {
            status: item["status"].as_str().map(Status::from_key),
            raw: item["raw"].as_f64(),
            value: item["value"].as_f64(),
            sampled_ms: item["sampled_ms"].as_u64(),
            age_ms: item["age_ms"].as_u64(),
            stale_after_ms: item["stale_after_ms"].as_u64(),
            remaining_ms: item["remaining_ms"].as_u64(),
            startup_ms: item.get("startup_ms").map(Value::as_u64),
            pm25_run: item["pm25_run"].as_u64(),
            pm25_paused: item["pm25_paused"] == true,
            polls: item["polls"].as_u64(),
            failures: item["failures"].as_u64(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comfort {
    pub poa: Option<f64>,
    pub pmv: Option<f64>,
}

impl Comfort {
    fn decode(value: &Value) -> Option<Self> {
        let fields = value.as_object()?;
        Some(Self {
            poa: fields.get("poa")?.as_f64(),
            pmv: fields.get("pmv")?.as_f64(),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CalibrationPhase {
    #[default]
    Idle,
    Waiting,
    Applying,
    Finished,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calibration {
    pub phase: CalibrationPhase,
    pub reference_ppm: u16,
    pub duration_ms: u64,
    pub run: Option<u64>,
    pub remaining_ms: u64,
    pub error: Option<String>,
    pub abc_hours: Option<u16>,
}

impl Calibration {
    pub fn decode(value: &Value) -> Option<Self> {
        let phase = match value["phase"].as_str()? {
            "idle" => CalibrationPhase::Idle,
            "waiting" => CalibrationPhase::Waiting,
            "applying" => CalibrationPhase::Applying,
            "finished" => CalibrationPhase::Finished,
            "failed" => CalibrationPhase::Failed,
            _ => return None,
        };
        // Older S8 collectors omit the reference and duration.
        let reference_ppm = match value.get("reference_ppm").map(Value::as_u64) {
            None | Some(Some(400)) => 400,
            Some(Some(405)) => 405,
            _ => return None,
        };
        let duration_ms =
            value["duration_ms"]
                .as_u64()
                .filter(|&v| v > 0)
                .unwrap_or(if reference_ppm == 405 {
                    300_000
                } else {
                    246_000
                });
        Some(Self {
            phase,
            reference_ppm,
            duration_ms,
            run: value["run"].as_u64(),
            remaining_ms: value["remaining_ms"].as_u64().unwrap_or(0),
            error: value["error"].as_str().map(str::to_owned),
            abc_hours: value["abc_hours"]
                .as_u64()
                .and_then(|h| u16::try_from(h).ok()),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResetPhase {
    #[default]
    Idle,
    Confirm,
    Cancelled,
    Initializing,
    Failed,
    Finished,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResetProgress {
    pub phase: ResetPhase,
    pub remaining_ms: u64,
    pub error: Option<String>,
}

impl ResetProgress {
    pub fn decode(value: &Value) -> Option<Self> {
        let phase = match value["phase"].as_str()? {
            "idle" => ResetPhase::Idle,
            "confirm" => ResetPhase::Confirm,
            "cancelled" => ResetPhase::Cancelled,
            "initializing" => ResetPhase::Initializing,
            "failed" => ResetPhase::Failed,
            "finished" => ResetPhase::Finished,
            _ => return None,
        };
        Some(Self {
            phase,
            remaining_ms: value["remaining_ms"].as_u64()?,
            error: value["error"].as_str().map(str::to_owned),
        })
    }
}

/// A validated /v1/state envelope, independent of hardware and presentation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StationState {
    pub now_ms: i64,
    pub cycle: Option<u64>,
    pub simulated: Option<bool>,
    pub source: Option<String>,
    pub scenario: Option<String>,
    pub clock_available: Option<bool>,
    pub clock_trusted: bool,
    pub time_sync: Option<String>,
    pub time_sync_error: Option<String>,
    /// Whether the last date also reached the hardware clock.
    pub rtc_saved: Option<bool>,
    pub history_display: bool,
    pub history_day_offset: bool,
    pub history_day_starts: bool,
    pub offsets_applied: bool,
    pub sensors: Sensors<Sample>,
    pub indices: Option<Comfort>,
    pub co2_service: Option<Calibration>,
    pub tvoc_reset_run: Option<u64>,
    pub co2_reset: Option<ResetProgress>,
    pub tvoc_reset: Option<ResetProgress>,
    /// Desktop replay extension. Weather has its own data contract.
    pub forecast: Option<Value>,
    /// Simulated power supply, used by the virtual LCD.
    pub charging: bool,
}

impl StationState {
    pub fn decode(state: &Value) -> Result<Self, &'static str> {
        if state["version"] != VERSION || !state["sensors"].is_object() {
            return Err("expected /v1/state JSON");
        }
        let now_ms = state["now_ms"].as_i64().ok_or("missing now_ms")?;
        let sensors = &state["sensors"];
        Ok(Self {
            now_ms,
            cycle: state["cycle"].as_u64(),
            simulated: state["simulated"].as_bool(),
            source: state["source"].as_str().map(str::to_owned),
            scenario: state["scenario"].as_str().map(str::to_owned),
            clock_available: state["clock_available"].as_bool(),
            clock_trusted: state["clock_trusted"] == true,
            time_sync: state["time_sync"].as_str().map(str::to_owned),
            time_sync_error: state["time_sync_error"].as_str().map(str::to_owned),
            rtc_saved: state["rtc_saved"].as_bool(),
            history_display: state["history_display"] == true,
            history_day_offset: state["history_day_offset"] == true,
            history_day_starts: state["history_day_starts"] == true,
            offsets_applied: state["offsets_applied"] == true,
            sensors: Sensors {
                co2: Sample::decode(&sensors["co2"]),
                pm25: Sample::decode(&sensors["pm25"]),
                temperature: Sample::decode(&sensors["temperature"]),
                humidity: Sample::decode(&sensors["humidity"]),
                tvoc: Sample::decode(&sensors["tvoc"]),
            },
            indices: Comfort::decode(&state["indices"]),
            co2_service: Calibration::decode(&state["co2_service"]),
            tvoc_reset_run: state["tvoc_reset_run"].as_u64(),
            co2_reset: ResetProgress::decode(&state["reset"]["co2"]),
            tvoc_reset: ResetProgress::decode(&state["reset"]["tvoc"]),
            forecast: state.get("forecast").cloned(),
            charging: state["device"]["charging"] == true,
        })
    }

    pub fn station_cycle(&self) -> Option<u64> {
        self.cycle.or(self.sensors.co2.polls)
    }

    pub fn direct(&self) -> bool {
        self.simulated == Some(false) && self.source.as_deref() == Some("direct")
    }

    pub fn simulated(&self) -> bool {
        self.simulated == Some(true)
    }

    pub fn reset_replay(&self) -> bool {
        self.simulated() && self.scenario.as_deref() == Some("reset")
    }
}
