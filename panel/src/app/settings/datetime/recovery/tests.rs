use super::*;
use crate::{locale::Locale, touch::Pointer};

const UTC: i64 = 1_792_888_200; // 2026-10-25 00:30 UTC, first 02:30 in Amsterdam
const MIN: u64 = UTC as u64 * 1000;

fn tap(n: &mut App, x: f32, y: f32) {
    for down in [true, false] {
        n.input(Pointer::button(x, y, down));
    }
}

fn poll(n: &mut App, seconds: u64, min: Option<u64>, available: bool) {
    n.clock_recovery(
        Duration::from_secs(seconds),
        available,
        min,
        |_| panic!("unexpected send"),
        |_| panic!("unexpected result read"),
    );
}

fn cold(min: u64) -> App {
    let mut n = App::co2();
    n.screen.prefs.clock = Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
    n.sync_display_time(None);
    n.navigation.page = Page::DateTime(View::Main);
    poll(&mut n, 0, Some(min), false);
    n
}

fn to_time(n: &mut App) {
    tap(n, 260., 460.);
    n.sync_display_time(None);
    assert_eq!(n.navigation.page, Page::DateTime(View::Date));
    tap(n, 650., 60.);
    assert_eq!(n.navigation.page, Page::DateTime(View::Time));
}

fn queued() -> App {
    let mut n = cold(MIN);
    to_time(&mut n);
    tap(&mut n, 650., 60.);
    assert_eq!(n.editors.datetime.recovery.phase, Phase::Review(UTC));
    tap(&mut n, 330., 660.);
    assert_eq!(n.editors.datetime.recovery.phase, Phase::Queued(UTC));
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
    assert_eq!(n.navigation.page, Page::DateTime(View::Main));
    to_time(&mut n);
    n.update_time_sync(Some("checking"), None);
    assert_eq!(n.navigation.page, Page::DateTime(View::Time));
    assert_eq!(n.editors.datetime.recovery.phase, Phase::Editing);
}

#[test]
fn auto_mode_allows_recovery_but_requires_explicit_review_and_confirmation() {
    for locale in Locale::ALL {
        let mut n = cold(MIN - 1);
        n.screen.prefs.locale = locale;
        assert!(n.screen.prefs.clock.automatic);
        to_time(&mut n);
        assert_eq!(n.editors.datetime.draft.minute, 30);
        assert_eq!(n.editors.datetime.draft.hour, 2);
        tap(&mut n, 650., 60.);
        poll(&mut n, 1, Some(MIN), false);
        assert_eq!(n.editors.datetime.recovery.phase, Phase::Review(UTC));
        for view in [View::Time, View::Date, View::Main] {
            tap(&mut n, 60., 60.);
            assert_eq!(n.navigation.page, Page::DateTime(view));
        }
        assert!(!n.editors.datetime.recovering());
        assert!(n.editors.datetime.pending.is_none());
        poll(&mut n, 2, Some(MIN), false);
    }
}

#[test]
fn fold_is_explicit_and_never_admits_an_earlier_instant_or_skipped_time() {
    let mut n = cold(MIN + 3_600_000);
    to_time(&mut n);
    assert!(n.editors.datetime.second_occurrence);
    tap(&mut n, 150., 160.);
    tap(&mut n, 650., 60.);
    tap(&mut n, 330., 660.);
    assert_eq!(n.editors.datetime.recovery.phase, Phase::Review(UTC));
    tap(&mut n, 60., 60.);
    tap(&mut n, 510., 160.);
    tap(&mut n, 650., 60.);
    tap(&mut n, 330., 660.);
    assert_eq!(n.editors.datetime.recovery.phase, Phase::Queued(UTC + 3600));
    let mut n = cold(1_774_744_200_000);
    to_time(&mut n);
    tap(&mut n, 210., 504.);
    tap(&mut n, 650., 60.);
    assert_eq!(n.navigation.page, Page::DateTime(View::Time));
    assert_eq!(n.editors.datetime.recovery.phase, Phase::Editing);
}

#[test]
fn queue_rechecks_the_offer_and_external_clock_wins() {
    for minimum in [None, Some(MIN + 1)] {
        let mut n = queued();
        poll(&mut n, 1, minimum, false);
        assert_eq!(n.editors.datetime.recovery.phase, Phase::Failed(UTC));
    }
    let mut n = queued();
    n.screen.prefs.clock.automatic = false;
    n.screen.prefs.correction = 45;
    poll(&mut n, 1, None, true);
    n.sync_display_time(Some(UTC + 5));
    assert_eq!(n.screen.unix, UTC + 50);
    assert_eq!(n.navigation.page, Page::DateTime(View::Main));
    assert!(!n.editors.datetime.recovering());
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
    assert_eq!(n.navigation.page, Page::DateTime(View::Review));
    poll(&mut n, 4, None, true);
    n.sync_display_time(Some(UTC + 3));
    assert_eq!(n.screen.unix, UTC + 3);
    assert!(!n.editors.datetime.rtc_unconfirmed);
    assert!(!n.screen.prefs.clock.automatic);
    assert_eq!(n.navigation.page, Page::DateTime(View::Main));
    assert!(!n.editors.datetime.recovering());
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
        assert_eq!(n.navigation.page, Page::DateTime(View::Main));
        assert!(!n.editors.datetime.recovering());
        assert!(n.editors.datetime.rtc_unconfirmed);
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
        assert!(n.editors.datetime.recovery.busy());
        assert_eq!(n.screen.prefs.correction, 0);
        poll(&mut n, second + 2, None, true);
        n.sync_display_time(Some(UTC + 2));
        assert_eq!(n.screen.unix, UTC + 2);
        assert_eq!(n.navigation.page, Page::DateTime(View::Main));
        assert!(n.editors.datetime.rtc_unconfirmed);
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
    assert!(n.editors.datetime.recovery.busy());
    poll(&mut n, 23, None, false);
    assert_eq!(n.editors.datetime.recovery.phase, Phase::Failed(UTC));
    assert!(n.editors.datetime.rtc_unconfirmed);
    tap(&mut n, 60., 60.);
    assert_eq!(n.navigation.page, Page::DateTime(View::Time));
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
        assert_eq!(n.editors.datetime.recovery.phase, Phase::Failed(UTC));
        assert_eq!(n.screen.prefs.correction, 45);
        assert!(!n.editors.datetime.rtc_unconfirmed);
        poll(&mut n, 15, Some(MIN), false);
        tap(&mut n, 330., 660.);
        assert_eq!(n.editors.datetime.recovery.phase, Phase::Queued(UTC));
    }
}

#[test]
fn a_date_that_ages_out_history_is_named_before_it_is_set() {
    const WEEK: i64 = 7 * 24 * 3600;
    let recovery = |min_ms| Recovery {
        min_ms: Some(min_ms),
        ..Recovery::default()
    };
    let after = recovery(MIN);
    assert!(!after.erases(UTC + 60));
    assert!(!after.erases(UTC + WEEK));
    assert!(after.erases(UTC + WEEK + 60));
    assert!(after.erases(UTC + 365 * 24 * 3600));
    assert!(!after.erases(UTC - 60));
    // Without history the minimum is only the first valid date.
    assert!(!recovery(air_sensors::archive::CLOCK.start).erases(UTC));
}
