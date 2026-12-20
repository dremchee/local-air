use air_service::history::{day, month, Range, State};
use std::time::Duration;

const END: u64 = 1797329700;
const TTL: Duration = Duration::from_secs(6);

#[test]
fn unavailable_is_never_a_measurement() {
    for state in [
        State::Disabled,
        State::Preparing,
        State::Initializing,
        State::Abnormal,
        State::Collecting(99999.0),
        State::Collecting(f32::NAN),
        State::Collecting(f32::INFINITY),
    ] {
        assert_eq!(state.current(Duration::ZERO, TTL), None);
    }
    assert_eq!(
        State::Collecting(0.0).current(Duration::ZERO, TTL),
        Some(0.0)
    );
}

#[test]
fn stale_reading_expires_and_fresh_reading_recovers() {
    let old = State::Collecting(767.0);
    assert_eq!(
        old.current(TTL - Duration::from_millis(1), TTL),
        Some(767.0)
    );
    assert_eq!(old.current(TTL, TTL), None);
    assert_eq!(
        State::Collecting(768.0).current(Duration::ZERO, TTL),
        Some(768.0)
    );
}

#[test]
fn disabled_pm_does_not_erase_other_channels() {
    let snapshot = [
        State::Disabled,
        State::Collecting(767.0),
        State::Collecting(22.7),
        State::Collecting(32.9),
        State::Collecting(291.479),
    ];
    let series =
        snapshot.map(|state| day(END, state.current(Duration::ZERO, TTL).map(|x| (END, x))));
    assert_eq!(series[0], [None; 96]);
    assert_eq!(
        series.map(|s| s[95]),
        [None, Some(767.0), Some(22.7), Some(32.9), Some(291.479)]
    );
}

#[test]
fn day_has_96_quarters_oldest_first() {
    let rows = (0..=96).rev().map(|i| (END - i * 900, i as f32));
    let slots = day(END + 899, rows);
    assert_eq!(slots.len(), 96);
    for (index, x) in slots.iter().enumerate() {
        assert_eq!(*x, Some((95 - index) as f32));
    }
}

#[test]
fn gaps_clock_changes_and_repeated_samples() {
    let slots = day(
        END,
        [
            (END - 3600, -5.0),
            (END - 2700, 99999.0),
            (END - 1800, f32::NAN),
            (END - 900, 42.0),
            (END - 900, 43.0),
            (END - 900, f32::INFINITY),
            (END - 1, 100.0),
            (END + 900, 888.0),
            (0, 655.0),
            (u64::MAX, 1.0),
        ],
    );
    assert_eq!(&slots[91..], &[Some(-5.0), None, None, Some(43.0), None]);
    assert_eq!(slots.iter().flatten().count(), 2);
    assert_eq!(day(0, [(0, 0.0)])[95], Some(0.0));
}

#[test]
fn month_uses_calendar_days_and_valid_extrema() {
    let days = month(
        101,
        [
            (71, 91.0),
            (72, -1.5),
            (72, -3.0),
            (100, 99999.0),
            (101, 23.5),
            (101, 22.7),
            (101, 22.7),
            (102, 50.0),
            (i32::MIN, 12.0),
        ],
    );
    assert_eq!(days.len(), 30);
    assert_eq!(
        days[0],
        Some(Range {
            min: -3.0,
            max: -1.5
        })
    );
    assert_eq!(
        days[29],
        Some(Range {
            min: 22.7,
            max: 23.5
        })
    );
    assert_eq!(days.iter().flatten().count(), 2);
}
