//! No hardware or wall-clock dependencies. Times are monotonic elapsed durations.
use air_service::history::State;
use air_service::lifecycle::{tvoc_start, Display, Monitor, ScreenTimers, TvocStart};
use std::time::Duration;

const fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn preparation_deadline_is_not_a_minimum_warmup() {
    let mut pm = Monitor::new(secs(10));
    assert_eq!(pm.poll(secs(39)), State::Preparing);
    assert_eq!(pm.poll(secs(40)), State::Abnormal);
    assert_eq!(pm.sample(secs(41), Some(0.0)), State::Collecting(0.0));
    let mut co2 = Monitor::new(secs(10));
    assert_eq!(co2.sample(secs(12), Some(744.0)), State::Collecting(744.0));
    assert_eq!(co2.poll(secs(40)), State::Collecting(744.0));
}

#[test]
fn sixth_failure_and_recovery() {
    let mut sensor = Monitor::new(secs(0));
    sensor.sample(secs(1), Some(22.5));
    for n in 1..=5 {
        assert_eq!(
            sensor.sample(secs(1 + 2 * n), None),
            State::Collecting(22.5)
        );
    }
    assert_eq!(sensor.sample(secs(13), Some(99999.0)), State::Abnormal);
    assert_eq!(sensor.sample(secs(15), Some(22.6)), State::Collecting(22.6));
    assert_eq!(
        sensor.sample(secs(17), Some(f32::NAN)),
        State::Collecting(22.6)
    );
    assert_eq!(sensor.last_success(), Some(secs(15)));
}

#[test]
fn disabling_discards_old_frames_until_explicit_enable() {
    let mut pm = Monitor::new(secs(0));
    pm.sample(secs(1), Some(8.0));
    pm.disable();
    assert_eq!(pm.sample(secs(2), Some(9.0)), State::Disabled);
    assert_eq!(pm.poll(secs(90)), State::Disabled);
    assert_eq!(pm.last_success(), None);
    pm.enable(secs(100));
    assert_eq!(pm.sample(secs(99), Some(9.0)), State::Preparing);
    pm.enable(secs(125));
    assert_eq!(pm.poll(secs(130)), State::Abnormal);
}

#[test]
fn tvoc_age_bands_and_persisted_minimum() {
    for (age, wait) in [
        (0, 30),
        (3600, 30),
        (3601, 90),
        (43200, 90),
        (43201, 360),
        (172800, 360),
        (172801, 720),
        (604799, 720),
    ] {
        assert_eq!(
            tvoc_start(Some(secs(age)), true, secs(0)),
            TvocStart::Prepare(secs(wait))
        );
    }
    assert_eq!(
        tvoc_start(Some(secs(850)), true, secs(720)),
        TvocStart::Prepare(secs(720))
    );
}

#[test]
fn tvoc_untrusted_baseline_needs_initialization() {
    for (age, accepted) in [
        (None, true),
        (Some(secs(604800)), true),
        (Some(secs(1)), false),
    ] {
        assert_eq!(tvoc_start(age, accepted, secs(30)), TvocStart::Initialize);
    }
}

const TIMERS: ScreenTimers = ScreenTimers {
    on_battery: Some(secs(300)),
    on_adapter: None,
    saver: Some(secs(300)),
};

#[test]
fn adapter_and_battery_have_distinct_idle_limits() {
    assert_eq!(TIMERS.idle(secs(299), false, false), Display::Active);
    assert_eq!(TIMERS.idle(secs(300), false, false), Display::Off);
    assert_eq!(TIMERS.idle(secs(300), true, false), Display::Saver);
    assert_eq!(TIMERS.idle(secs(3600), true, false), Display::Saver);
    assert_eq!(TIMERS.idle(secs(60), true, true), Display::Off);
}

#[test]
fn single_click_and_touch_have_different_roles() {
    assert_eq!(Display::Saver.short_press(), Display::Off);
    assert_eq!(Display::Active.short_press(), Display::Off);
    assert_eq!(Display::Off.short_press(), Display::Active);
    assert_eq!(Display::Saver.touch(), Display::Active);
    assert_eq!(Display::Off.touch(), Display::Off);
}

#[test]
fn stale_samples_are_hidden_even_before_the_sixth_failure() {
    let mut co2 = Monitor::new(secs(0));
    co2.sample(secs(2), Some(744.0));
    co2.sample(secs(4), None);
    assert_eq!(co2.current(secs(7), secs(6)), Some(744.0));
    assert_eq!(co2.current(secs(8), secs(6)), None);
    assert_eq!(co2.current(secs(1), secs(6)), None);
    co2.disable();
    assert_eq!(co2.current(secs(9), secs(60)), None);
}

#[test]
fn button_hold_opens_confirmation_only_once() {
    use air_service::lifecycle::{Button, Gesture};
    let mut key = Button::default();
    assert_eq!(key.update(secs(0), true), None);
    assert_eq!(
        key.update(Duration::from_millis(1200), false),
        Some(Gesture::Short)
    );
    assert_eq!(key.update(secs(2), true), None);
    assert_eq!(key.update(secs(3), true), None);
    assert_eq!(
        key.update(Duration::from_millis(3500), true),
        Some(Gesture::Long)
    );
    assert_eq!(key.update(secs(4), true), None);
    assert_eq!(key.update(secs(5), false), None);
    assert_eq!(key.update(secs(6), false), None);
    key.update(secs(7), true);
    assert_eq!(key.update(secs(9), false), Some(Gesture::Long));
}
