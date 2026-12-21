//! Countdowns of sensor resets and the TVOC warm-up, as the station reports them.
use super::measurements::{countdown, Measurement};
use crate::locale::Key;
use air_sensors::state::{ResetPhase as Phase, ResetProgress, StationState, Status};
#[cfg(test)]
use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) enum ResetSensor {
    Co2,
    Tvoc,
}

impl ResetSensor {
    pub(crate) const ALL: [Self; 2] = [Self::Co2, Self::Tvoc];

    pub(crate) fn measurement_index(self) -> usize {
        let sensor = match self {
            Self::Co2 => crate::Sensor::Co2,
            Self::Tvoc => crate::Sensor::Tvoc,
        };
        crate::SENSORS
            .iter()
            .position(|&s| s == sensor)
            .unwrap_or_default()
    }

    pub(crate) fn duration_ms(self) -> u64 {
        match self {
            Self::Co2 => 5 * 60_000,
            Self::Tvoc => 4 * 3_600_000,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct SensorReset {
    pub(crate) phase: Phase,
    pub(crate) remaining_ms: u64,
    pub(crate) error: Option<Key>,
}

impl SensorReset {
    #[cfg(test)]
    pub(crate) fn parse(state: &Value, sensor: ResetSensor) -> Option<Self> {
        ResetProgress::decode(state)
            .as_ref()
            .map(|report| Self::from_report(report, sensor))
    }

    pub(crate) fn from_report(report: &ResetProgress, sensor: ResetSensor) -> Self {
        let error = report.error.as_deref().map(|message| match message {
            "timeout" => Key::SensorResetTimedOut,
            "rejected" => Key::SensorResetRejected,
            "baseline_save" => Key::SensorResetBaselineError,
            _ => Key::SensorResetError,
        });
        Self {
            phase: report.phase,
            remaining_ms: report.remaining_ms.min(sensor.duration_ms()),
            error,
        }
    }

    pub(crate) fn initializing(self, current: &Measurement) -> bool {
        self.phase == Phase::Initializing
            || self.phase == Phase::Failed
                && (self.remaining_ms > 0 || current.state == "initializing")
    }

    pub(crate) fn remaining(self) -> Option<u64> {
        (self.remaining_ms > 0).then_some(self.remaining_ms)
    }

    pub(crate) fn countdown(self) -> String {
        countdown(self.remaining_ms)
    }

    pub(crate) fn progress(self, sensor: ResetSensor) -> f32 {
        1. - self.remaining_ms as f32 / sensor.duration_ms() as f32
    }
}

/// The TVOC warm-up. The station owns the timer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Startup {
    pub(crate) total_ms: u64,
    pub(crate) remaining_seconds: u64,
    pub(crate) cold: bool,
}

impl Startup {
    #[cfg(test)]
    pub(crate) fn read(state: &Value) -> Option<Self> {
        Self::from_state(&StationState::decode(state).ok()?)
    }

    pub(crate) fn from_state(state: &StationState) -> Option<Self> {
        if state.reset_replay() {
            return None;
        }
        let sample = state.sensors.tvoc;
        let cold = match sample.status? {
            Status::Initializing => true,
            Status::Preparing => false,
            _ => return None,
        };
        let left = sample.remaining_ms?;
        let total_ms = match sample.startup_ms {
            Some(ms) => ms?,
            // Older stations had fixed durations. Do not treat the initial
            // zero-poll snapshot or a generic preparing status as a completed timer.
            None if left == 0 && (!cold || sample.polls.unwrap_or(0) == 0) => return None,
            None if cold => 14_400_000,
            None => 720_000,
        };
        if !(1..=14_400_000).contains(&total_ms) || left > total_ms {
            return None;
        }
        Some(Self {
            cold,
            total_ms,
            remaining_seconds: left.div_ceil(1000),
        })
    }

    pub(crate) fn note(self) -> Key {
        match (self.cold, self.remaining_seconds) {
            (true, 0) => Key::TvocWaiting,
            (true, _) => Key::TvocStarting,
            (false, _) => Key::TvocPreparing,
        }
    }

    pub(crate) fn progress(self) -> f32 {
        self.total_ms.saturating_sub(self.remaining_seconds * 1000) as f32 / self.total_ms as f32
    }
}
