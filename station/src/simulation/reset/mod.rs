//! ResetSensors replay. All confirmation choices, responses and faults are
//! synthetic. The live station, settings, UART and sysfs are never accessed.
mod interactive;
mod s8;
use super::{Channel, Simulation};
use crate::model::{Reading, Status};
pub use interactive::{Decision, Interactive, Sensor};
use serde::Serialize;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Idle,
    Confirm,
    Cancelled,
    Initializing,
    Failed,
    Finished,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub phase: Phase,
    pub remaining_ms: u64,
    pub error: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Report {
    pub co2: Progress,
    pub tvoc: Progress,
}

const CO2_DURATION: u64 = 300_000;
const CLEAN: u64 = 900_000;
const SAVE_AFTER_CLEAN: u64 = 13_500_000;
const HOURLY: u64 = 3_600_000;

#[derive(Clone, Copy)]
enum Action {
    CancelCo2,
    CancelTvoc,
    Co2(&'static [(u64, &'static [u8])]),
    Tvoc { failed_saves: u8 },
}

// The virtual user spends five seconds on each confirmation page.
// Ordered by the instant of the decision, including across both channels.
const SCRIPT: &[(u64, Action)] = &[
    (6_000, Action::CancelCo2),
    (12_000, Action::CancelTvoc),
    (30_000, Action::Co2(s8::MISSING)),
    (350_000, Action::Co2(s8::REFUSED)),
    (400_000, Action::Tvoc { failed_saves: 1 }),
    (660_000, Action::Co2(s8::COMPLETE)),
];

fn tvoc_resume(failed_saves: u8) -> u64 {
    CLEAN + SAVE_AFTER_CLEAN + u64::from(failed_saves) * HOURLY
}

fn tvoc_progress(elapsed: u64, failed_saves: u8) -> Progress {
    // At 900 s cleanBaseline restarts the pending 13500 s save timer.
    // The countdown reaching zero has no power to end initialization.
    let due = CLEAN + SAVE_AFTER_CLEAN;
    let (phase, error) = if elapsed < due {
        (Phase::Initializing, None)
    } else if elapsed >= tvoc_resume(failed_saves) {
        (Phase::Finished, None)
    } else {
        (Phase::Failed, Some("baseline_save"))
    };
    Progress {
        phase,
        remaining_ms: due.saturating_sub(elapsed),
        error,
    }
}

impl Action {
    fn start(self, sim: &mut Simulation, at: u64) {
        match self {
            Self::CancelCo2 | Self::CancelTvoc => (),
            Self::Co2(_) => restart(&mut sim.co2, &mut sim.next_co2, at + CO2_DURATION),
            Self::Tvoc { failed_saves } => restart(
                &mut sim.tvoc,
                &mut sim.next_voc,
                at + tvoc_resume(failed_saves),
            ),
        }
    }

    fn progress(self, elapsed: u64) -> Progress {
        match self {
            Self::CancelCo2 | Self::CancelTvoc => Progress {
                phase: Phase::Cancelled,
                ..Progress::default()
            },
            Self::Tvoc { failed_saves } => tvoc_progress(elapsed, failed_saves),
            Self::Co2(events) => {
                let remaining_ms = CO2_DURATION.saturating_sub(elapsed);
                let error = match s8::replay(elapsed, events) {
                    s8::Result::Timeout => Some("timeout"),
                    s8::Result::Rejected => Some("rejected"),
                    _ => None,
                };
                let phase = if error.is_some() {
                    Phase::Failed
                } else if remaining_ms > 0 {
                    Phase::Initializing
                } else {
                    Phase::Finished
                };
                Progress {
                    phase,
                    remaining_ms,
                    error,
                }
            }
        }
    }
}

fn restart(channel: &mut Channel, next: &mut u64, at: u64) {
    // Forget the old sample and failures, preserve lifetime poll counters.
    channel.disable();
    channel.monitor.enable(Duration::from_millis(at));
    *next = at;
}

impl Simulation {
    pub(super) fn reset_until(&mut self, now: u64) {
        for &(at, action) in SCRIPT {
            if at <= self.now
                || at > now
                || matches!(action, Action::CancelCo2 | Action::CancelTvoc)
            {
                continue;
            }
            self.run_until(at - 1);
            action.start(self, at);
        }
        self.run_until(now);
    }
}

impl Report {
    pub(super) fn at(now: u64) -> Self {
        let mut report = Self {
            co2: Progress::default(),
            tvoc: Progress::default(),
        };
        for &(at, action) in SCRIPT {
            if now < at - 5_000 {
                break;
            }
            let target = match action {
                Action::Tvoc { .. } | Action::CancelTvoc => &mut report.tvoc,
                Action::Co2(_) | Action::CancelCo2 => &mut report.co2,
            };
            *target = if now < at {
                Progress {
                    phase: Phase::Confirm,
                    ..Progress::default()
                }
            } else {
                action.progress(now - at)
            };
        }
        report
    }

    pub(super) fn apply(self, co2: &mut Reading, tvoc: &mut Reading) {
        for (r, progress) in [(co2, self.co2), (tvoc, self.tvoc)] {
            if progress.remaining_ms > 0
                || (progress.phase == Phase::Failed && r.status == Status::Preparing)
            {
                r.status = Status::Initializing;
                r.remaining_ms = progress.remaining_ms;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_save_follows_clean_and_failures_retry_hourly_without_restarting_countdown() {
        for failed in [0, 1, 3] {
            for at in [0, 899_999, 900_000, 13_500_000, 14_399_999] {
                let p = tvoc_progress(at, failed);
                assert_eq!(p.phase, Phase::Initializing);
                assert_eq!(p.remaining_ms, 14_400_000 - at);
            }
            for i in 0..failed {
                for offset in [0, 3_599_999] {
                    let p = tvoc_progress(14_400_000 + 3_600_000 * u64::from(i) + offset, failed);
                    assert_eq!(p.phase, Phase::Failed);
                    assert_eq!(p.remaining_ms, 0);
                    assert_eq!(p.error, Some("baseline_save"));
                }
            }
            let p = tvoc_progress(14_400_000 + 3_600_000 * u64::from(failed), failed);
            assert_eq!(p.phase, Phase::Finished);
            assert_eq!(p.error, None);
        }
    }
}
