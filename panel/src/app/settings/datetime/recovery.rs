//! Only a station that booted without a calendar can offer this operation.
//! Ordinary manual corrections remain local to the panel.
use super::{App, Choice, Clock, Draft, Editor, Page, View};
use air_sensors::archive::CLOCK;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    Accepted { rtc_saved: bool },
    Rejected,
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(crate) enum Phase {
    #[default]
    Idle,
    Editing,
    Review(i64),
    Queued(i64),
    Waiting {
        poll: u64,
        since: Duration,
        utc: i64,
        accepted: bool,
    },
    Failed(i64),
}

#[derive(Default)]
pub(crate) struct Recovery {
    pub min_ms: Option<u64>,
    pub phase: Phase,
}

/// Setting the clock further than this past the last record ages history out.
/// A shorter break in power is ordinary and not worth a warning.
const ERASE_WARNING_MS: u64 = 7 * 24 * 3600 * 1000;

impl Recovery {
    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Queued(_) | Phase::Waiting { .. })
    }
    pub fn valid(&self, utc: i64) -> bool {
        (1_577_836_800..4_102_444_800).contains(&utc)
            && self.min_ms.is_some_and(|min| utc as u64 * 1000 >= min)
    }
    /// With no history the minimum is the first date a clock can have.
    pub fn erases(&self, utc: i64) -> bool {
        self.valid(utc)
            && self.min_ms.is_some_and(|last| {
                last > CLOCK.start && utc as u64 * 1000 - last > ERASE_WARNING_MS
            })
    }
}

impl Editor {
    pub(crate) fn recovery_minimum(&self) -> Option<u64> {
        self.recovery.min_ms
    }

    // Web drafts enter the same LCD review as a date picked with the wheels.
    pub(crate) fn review_recovery(&mut self, clock: Clock, utc: i64) -> bool {
        if self.recovering() || !self.recovery.valid(utc) {
            return false;
        }
        self.draft = Draft::from_local(clock.local(utc));
        self.second_occurrence =
            matches!(self.resolve_draft(clock), Some(Choice::Fold {second,..}) if utc == second);
        self.recovery.phase = Phase::Review(utc);
        true
    }

    /// Take back a review that never reached the LCD.
    pub(crate) fn cancel_review(&mut self) {
        self.recovery.phase = Phase::Idle;
    }

    pub(crate) fn recovering(&self) -> bool {
        self.recovery.phase != Phase::Idle
    }

    pub(super) fn begin_recovery(&mut self, clock: Clock) -> bool {
        let Some(min) = self.recovery.min_ms else {
            return false;
        };
        // Seed the wheel with the earliest whole minute permitted by the archive.
        // This is a draft only. Never infer elapsed time after power loss.
        let first = min.div_ceil(60000) as i64 * 60;
        self.draft = Draft::from_local(clock.local(first));
        self.second_occurrence = matches!(self.resolve_draft(clock), Some(Choice::Fold { second, .. }) if second == first);
        self.recovery.phase = Phase::Editing;
        true
    }

    fn resolve_draft(&self, clock: Clock) -> Option<Choice> {
        let draft = self.draft;
        clock.resolve(draft.date.with_hms(draft.hour, draft.minute, 0).ok()?)
    }

    pub(crate) fn choice(&self, view: View, clock: Clock, unix: Option<i64>) -> Option<Choice> {
        if self.recovering() {
            self.resolve_draft(clock)
        } else {
            self.draft.choice(view, clock, unix?)
        }
    }

    pub(super) fn back(&mut self, view: View) -> Page {
        if self.recovering() {
            match view {
                View::Review => {
                    self.recovery.phase = Phase::Editing;
                    return Page::DateTime(View::Time);
                }
                View::Time => return Page::DateTime(View::Date),
                _ => self.recovery.phase = Phase::Idle,
            }
        }
        super::back(view)
    }
}

impl App {
    /// Called only by the installed panel's controls, with a session-local transport.
    /// No state in an HTTP response or preview can authorize a write to the clock.
    pub fn clock_recovery(
        &mut self,
        now: Duration,
        available: bool,
        minimum: Option<u64>,
        send: impl FnOnce(i64) -> Option<u64>,
        result: impl FnOnce(u64) -> Option<RecoveryOutcome>,
    ) -> bool {
        let editor = &mut self.editors.datetime;
        let old = (editor.recovery.phase, editor.recovery.min_ms);
        let recovery = &mut editor.recovery;
        recovery.min_ms = minimum;
        if !matches!(
            self.navigation.page,
            Page::DateTime(View::Date | View::Time | View::Review)
        ) && !matches!(recovery.phase, Phase::Waiting { .. })
        {
            recovery.phase = Phase::Idle;
        }
        if let Phase::Queued(utc) = recovery.phase {
            recovery.phase = match (!available && recovery.valid(utc))
                .then(|| send(utc))
                .flatten()
            {
                Some(poll) => Phase::Waiting {
                    poll,
                    since: now,
                    utc,
                    accepted: false,
                },
                None => Phase::Failed(utc),
            };
        }
        if let Phase::Waiting {
            poll,
            since,
            utc,
            accepted,
        } = recovery.phase
        {
            let status = if accepted { None } else { result(poll) };
            // A delayed panel poll can observe the reply at the deadline.
            // Start the wait for dated measurements only after acknowledgement.
            if let Some(RecoveryOutcome::Accepted { rtc_saved }) = status {
                self.screen.prefs.correction = 0;
                editor.rtc_unconfirmed = !rtc_saved;
                editor.rtc_saved = Some(rtc_saved);
                recovery.phase = Phase::Waiting {
                    poll,
                    since: now,
                    utc,
                    accepted: true,
                };
            } else if status == Some(RecoveryOutcome::Rejected)
                || (!available && now.saturating_sub(since) >= Duration::from_secs(12))
            {
                recovery.phase = Phase::Failed(utc);
            }
        }
        let close = available
            && recovery.phase != Phase::Idle
            && matches!(
                self.navigation.page,
                Page::DateTime(View::Date | View::Time | View::Review)
            );
        if available {
            if recovery.phase != Phase::Idle {
                editor.cancel();
            }
            editor.recovery = Recovery::default();
        }
        let changed = old != (editor.recovery.phase, editor.recovery.min_ms);
        if close {
            self.reply_page(Page::DateTime(View::Main), true);
        }
        changed
    }
}

#[cfg(test)]
mod tests;
