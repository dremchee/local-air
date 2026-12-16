use super::{s8, Action, Phase, Progress, Report};
use crate::simulation::{Scenario, Simulation, Snapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensor {
    Co2,
    Tvoc,
}

impl Sensor {
    /// Time to the first simulated response after confirmation.
    pub fn duration_ms(self) -> u64 {
        match self {
            Self::Co2 => super::CO2_DURATION,
            Self::Tvoc => super::tvoc_resume(0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Open,
    Cancel,
    Confirm,
}

#[derive(Clone, Copy, Default)]
enum State {
    #[default]
    Idle,
    Confirm,
    Decided {
        at: u64,
        action: Action,
    },
}

impl State {
    fn progress(self, now: u64) -> Progress {
        match self {
            Self::Idle => Progress::default(),
            Self::Confirm => Progress {
                phase: Phase::Confirm,
                ..Progress::default()
            },
            Self::Decided { at, action } => action.progress(now - at),
        }
    }
}

/// A warm replay driven by explicit decisions instead of the timed script.
pub struct Interactive {
    sim: Simulation,
    co2: State,
    tvoc: State,
}

impl Default for Interactive {
    fn default() -> Self {
        Self::new()
    }
}

impl Interactive {
    pub fn new() -> Self {
        let mut sim = Simulation::new(Scenario::Reset, true);
        sim.run_until(0);
        Self {
            sim,
            co2: State::Idle,
            tvoc: State::Idle,
        }
    }

    pub fn advance_to(&mut self, now_ms: u64) -> Snapshot {
        let now = self.sim.now.max(now_ms);
        self.sim.run_until(now);
        let report = Report {
            co2: self.co2.progress(now),
            tvoc: self.tvoc.progress(now),
        };
        self.sim.snapshot(now, Some(report))
    }

    /// Apply a decision after all samples due at the current virtual time.
    /// A rejected decision leaves the dialog and both channels untouched.
    pub fn decide(&mut self, sensor: Sensor, choice: Decision) -> bool {
        let at = self.sim.now;
        let (target, other) = match sensor {
            Sensor::Co2 => (&mut self.co2, self.tvoc),
            Sensor::Tvoc => (&mut self.tvoc, self.co2),
        };
        if choice == Decision::Open {
            if matches!(other, State::Confirm)
                || matches!(
                    target.progress(at).phase,
                    Phase::Confirm | Phase::Initializing
                )
            {
                return false;
            }
            *target = State::Confirm;
            return true;
        }
        if !matches!(target, State::Confirm) {
            return false;
        }
        let action = match (sensor, choice) {
            (Sensor::Co2, Decision::Cancel) => Action::CancelCo2,
            (Sensor::Tvoc, Decision::Cancel) => Action::CancelTvoc,
            (Sensor::Co2, Decision::Confirm) => Action::Co2(s8::COMPLETE),
            (Sensor::Tvoc, Decision::Confirm) => Action::Tvoc { failed_saves: 0 },
            (_, Decision::Open) => unreachable!(),
        };
        action.start(&mut self.sim, at);
        *target = State::Decided { at, action };
        true
    }
}
