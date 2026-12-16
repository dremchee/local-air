//! Only a station that booted without a calendar can offer this operation.
//! Ordinary manual corrections remain local to the panel.
use super::{Choice, Clock, Draft, Editor, Navigation, Page, View};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    Accepted { rtc_saved: bool },
    Rejected,
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub(super) enum Phase {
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
pub(super) struct Recovery {
    pub min_ms: Option<u64>,
    pub phase: Phase,
}

impl Recovery {
    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Queued(_) | Phase::Waiting { .. })
    }
    pub fn valid(&self, utc: i64) -> bool {
        (1_577_836_800..4_102_444_800).contains(&utc)
            && self.min_ms.is_some_and(|min| utc as u64 * 1000 >= min)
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

    pub(super) fn choice(&self, view: View, clock: Clock, unix: Option<i64>) -> Option<Choice> {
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

impl Navigation {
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
        let editor = &mut self.datetime;
        let old = (editor.recovery.phase, editor.recovery.min_ms);
        let recovery = &mut editor.recovery;
        recovery.min_ms = minimum;
        if !matches!(
            self.page,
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
        if available {
            if recovery.phase != Phase::Idle {
                if matches!(
                    self.page,
                    Page::DateTime(View::Date | View::Time | View::Review)
                ) {
                    self.page = Page::DateTime(View::Main);
                }
                editor.cancel();
            }
            editor.recovery = Recovery::default();
        }
        old != (editor.recovery.phase, editor.recovery.min_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{locale::Locale, touch::Pointer};

    const UTC: i64 = 1_792_888_200; // 2026-10-25 00:30 UTC, first 02:30 in Amsterdam
    const MIN: u64 = UTC as u64 * 1000;

    fn tap(n: &mut Navigation, x: f32, y: f32) {
        for down in [true, false] {
            n.input(Pointer::button(x, y, down));
        }
    }

    fn poll(n: &mut Navigation, seconds: u64, min: Option<u64>, available: bool) {
        n.clock_recovery(
            Duration::from_secs(seconds),
            available,
            min,
            |_| panic!("unexpected send"),
            |_| panic!("unexpected result read"),
        );
    }

    fn cold(min: u64) -> Navigation {
        let mut n = Navigation::co2();
        n.screen.prefs.clock = Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
        n.sync_display_time(None);
        n.page = Page::DateTime(View::Main);
        poll(&mut n, 0, Some(min), false);
        n
    }

    fn to_time(n: &mut Navigation) {
        tap(n, 260., 460.);
        n.sync_display_time(None);
        assert_eq!(n.page, Page::DateTime(View::Date));
        tap(n, 650., 60.);
        assert_eq!(n.page, Page::DateTime(View::Time));
    }

    fn queued() -> Navigation {
        let mut n = cold(MIN);
        to_time(&mut n);
        tap(&mut n, 650., 60.);
        assert_eq!(n.datetime.recovery.phase, Phase::Review(UTC));
        tap(&mut n, 330., 660.);
        assert_eq!(n.datetime.recovery.phase, Phase::Queued(UTC));
        n
    }

    #[test]
    fn time_sync_is_read_only_and_keeps_cold_recovery_accessible() {
        let mut n = cold(MIN);
        n.update_time_sync(Some("unavailable"), None);
        assert_eq!(
            n.clock_notice(),
            Some(crate::locale::Key::TimeServerUnavailable)
        );
        tap(&mut n, 260., 560.);
        assert_eq!(n.page, Page::DateTime(View::Main));
        to_time(&mut n);
        n.update_time_sync(Some("checking"), None);
        assert_eq!(n.page, Page::DateTime(View::Time));
        assert_eq!(n.datetime.recovery.phase, Phase::Editing);
    }

    #[test]
    fn auto_mode_allows_recovery_but_requires_explicit_review_and_confirmation() {
        for locale in Locale::ALL {
            let mut n = cold(MIN - 1);
            n.screen.prefs.locale = locale;
            assert!(n.screen.prefs.clock.automatic);
            to_time(&mut n);
            assert_eq!(n.datetime.draft.minute, 30);
            assert_eq!(n.datetime.draft.hour, 2);
            tap(&mut n, 650., 60.);
            poll(&mut n, 1, Some(MIN), false);
            assert_eq!(n.datetime.recovery.phase, Phase::Review(UTC));
            for view in [View::Time, View::Date, View::Main] {
                tap(&mut n, 60., 60.);
                assert_eq!(n.page, Page::DateTime(view));
            }
            assert!(!n.datetime.recovering());
            assert!(n.datetime.pending.is_none());
            poll(&mut n, 2, Some(MIN), false);
        }
    }

    #[test]
    fn fold_is_explicit_and_never_admits_an_earlier_instant_or_skipped_time() {
        let mut n = cold(MIN + 3_600_000);
        to_time(&mut n);
        assert!(n.datetime.second_occurrence);
        tap(&mut n, 150., 160.);
        tap(&mut n, 650., 60.);
        tap(&mut n, 330., 660.);
        assert_eq!(n.datetime.recovery.phase, Phase::Review(UTC));
        tap(&mut n, 60., 60.);
        tap(&mut n, 510., 160.);
        tap(&mut n, 650., 60.);
        tap(&mut n, 330., 660.);
        assert_eq!(n.datetime.recovery.phase, Phase::Queued(UTC + 3600));
        let mut n = cold(1_774_744_200_000);
        to_time(&mut n);
        tap(&mut n, 210., 504.);
        tap(&mut n, 650., 60.);
        assert_eq!(n.page, Page::DateTime(View::Time));
        assert_eq!(n.datetime.recovery.phase, Phase::Editing);
    }

    #[test]
    fn queue_rechecks_the_offer_and_external_clock_wins() {
        for minimum in [None, Some(MIN + 1)] {
            let mut n = queued();
            poll(&mut n, 1, minimum, false);
            assert_eq!(n.datetime.recovery.phase, Phase::Failed(UTC));
        }
        let mut n = queued();
        n.screen.prefs.clock.automatic = false;
        n.screen.prefs.correction = 45;
        poll(&mut n, 1, None, true);
        n.sync_display_time(Some(UTC + 5));
        assert_eq!(n.screen.unix, UTC + 50);
        assert_eq!(n.page, Page::DateTime(View::Main));
        assert!(!n.datetime.recovering());
    }

    #[test]
    fn one_submission_waits_for_dated_feed_and_resets_the_old_display_correction() {
        let mut n = queued();
        n.screen.prefs.clock.automatic = false;
        n.screen.prefs.correction = 45;
        tap(&mut n, 330., 660.);
        n.clock_recovery(
            Duration::ZERO,
            false,
            Some(MIN),
            |utc| {
                assert_eq!(utc, UTC);
                Some(7)
            },
            |_| None,
        );
        tap(&mut n, 60., 60.);
        tap(&mut n, 330., 660.);
        assert_eq!(n.screen.prefs.correction, 45);
        n.clock_recovery(
            Duration::from_secs(3),
            false,
            None,
            |_| panic!(),
            |id| {
                assert_eq!(id, 7);
                Some(RecoveryOutcome::Accepted { rtc_saved: true })
            },
        );
        n.sync_display_time(None);
        assert_eq!(n.page, Page::DateTime(View::Review));
        poll(&mut n, 4, None, true);
        n.sync_display_time(Some(UTC + 3));
        assert_eq!(n.screen.unix, UTC + 3);
        assert!(!n.datetime.rtc_unconfirmed);
        assert!(!n.screen.prefs.clock.automatic);
        assert_eq!(n.page, Page::DateTime(View::Main));
        assert!(!n.datetime.recovering());
    }

    #[test]
    fn unconfirmed_rtc_still_restores_time_and_warns_after_the_feed_recovers() {
        for available in [false, true] {
            let mut n = queued();
            n.screen.prefs.clock.automatic = false;
            n.screen.prefs.correction = 45;
            n.clock_recovery(Duration::ZERO, false, Some(MIN), |_| Some(7), |_| None);
            n.clock_recovery(
                Duration::from_secs(1),
                available,
                None,
                |_| panic!(),
                |_| Some(RecoveryOutcome::Accepted { rtc_saved: false }),
            );
            poll(&mut n, 2, None, true);
            n.sync_display_time(Some(UTC + 2));
            assert_eq!(n.screen.unix, UTC + 2);
            assert_eq!(n.screen.prefs.correction, 0);
            assert_eq!(n.page, Page::DateTime(View::Main));
            assert!(!n.datetime.recovering());
            assert!(n.datetime.rtc_unconfirmed);
        }
    }

    #[test]
    fn response_at_timeout_wins_and_allows_time_for_the_first_dated_sample() {
        for second in [11, 12, 14] {
            let mut n = queued();
            n.screen.prefs.clock.automatic = false;
            n.screen.prefs.correction = 45;
            n.clock_recovery(Duration::ZERO, false, Some(MIN), |_| Some(7), |_| None);
            n.clock_recovery(
                Duration::from_secs(second),
                false,
                None,
                |_| panic!(),
                |poll| {
                    assert_eq!(poll, 7);
                    Some(RecoveryOutcome::Accepted { rtc_saved: false })
                },
            );
            poll(&mut n, second + 1, None, false);
            assert!(n.datetime.recovery.busy());
            assert_eq!(n.screen.prefs.correction, 0);
            poll(&mut n, second + 2, None, true);
            n.sync_display_time(Some(UTC + 2));
            assert_eq!(n.screen.unix, UTC + 2);
            assert_eq!(n.page, Page::DateTime(View::Main));
            assert!(n.datetime.rtc_unconfirmed);
        }
    }

    #[test]
    fn missing_dated_feed_after_ack_is_bounded_and_never_resends() {
        let mut n = queued();
        n.clock_recovery(Duration::ZERO, false, Some(MIN), |_| Some(7), |_| None);
        n.clock_recovery(
            Duration::from_secs(11),
            false,
            None,
            |_| panic!(),
            |_| Some(RecoveryOutcome::Accepted { rtc_saved: false }),
        );
        poll(&mut n, 22, None, false);
        assert!(n.datetime.recovery.busy());
        poll(&mut n, 23, None, false);
        assert_eq!(n.datetime.recovery.phase, Phase::Failed(UTC));
        assert!(n.datetime.rtc_unconfirmed);
        tap(&mut n, 60., 60.);
        assert_eq!(n.page, Page::DateTime(View::Time));
    }

    #[test]
    fn send_error_rejection_and_timeout_never_retry_automatically() {
        for (send, reply) in [
            (None, None),
            (Some(7), Some(RecoveryOutcome::Rejected)),
            (Some(7), None),
        ] {
            let mut n = queued();
            n.screen.prefs.correction = 45;
            n.clock_recovery(Duration::ZERO, false, Some(MIN), |_| send, |_| reply);
            n.clock_recovery(
                Duration::from_secs(12),
                false,
                Some(MIN),
                |_| panic!(),
                |_| None,
            );
            assert_eq!(n.datetime.recovery.phase, Phase::Failed(UTC));
            assert_eq!(n.screen.prefs.correction, 45);
            assert!(!n.datetime.rtc_unconfirmed);
            poll(&mut n, 15, Some(MIN), false);
            tap(&mut n, 330., 660.);
            assert_eq!(n.datetime.recovery.phase, Phase::Queued(UTC));
        }
    }
}
