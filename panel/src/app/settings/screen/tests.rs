use super::*;
use std::time::Duration as D;
fn sec(n: u64) -> D {
    D::from_secs(n)
}
#[test]
fn idle_deadline_tracks_wall_clock_precision_and_power_even_while_off() {
    let mut screen = Screen::new(Preferences::default(), 300);
    let now = sec(6);
    let fraction = D::from_millis(750);
    screen.tick(now, 43211, true);
    assert_eq!(
        screen.next_deadline(now, fraction),
        now + D::from_millis(48250)
    );
    screen.mode = Mode::Saver;
    assert_eq!(
        screen.next_deadline(now, fraction),
        now + D::from_millis(48250)
    );
    screen.prefs.saver = 0;
    assert_eq!(
        screen.next_deadline(now, fraction),
        now + D::from_millis(250)
    );
    screen.prefs.saver = EYES;
    screen.prefs.saver_options.clock = options::Clock::Always;
    assert_eq!(
        screen.next_deadline(now, fraction),
        now + D::from_millis(250)
    );
    screen.prefs.saver_options.clock = options::Clock::Never;
    assert_eq!(
        screen.next_deadline(now, fraction),
        now + D::from_millis(48250)
    );
    screen.mode = Mode::Off;
    screen.power_key(true, now);
    assert_eq!(
        screen.next_deadline(now, fraction),
        now + D::from_millis(1500)
    );
    assert!(screen.held(now + D::from_millis(1500)));
    assert!(screen.next_deadline(now, fraction) > now + sec(2));
}

#[test]
fn idle_deadline_stops_at_saver_night_and_brightness_boundaries() {
    let mut prefs = Preferences::default();
    prefs.saver_min = 1;
    let mut screen = Screen::new(prefs, 32);
    screen.tick(sec(59), 43200, true);
    assert_eq!(screen.next_deadline(sec(59), D::ZERO), sec(60));
    screen.tick(sec(60), 43201, true);
    assert_eq!(screen.mode, Mode::Saver);
    assert_eq!(screen.next_deadline(sec(60), D::ZERO), sec(119));
    screen.ambient(0);
    screen.tick(sec(61), 43202, true);
    assert_eq!(
        screen.next_deadline(sec(61), D::ZERO),
        sec(61) + D::from_millis(30)
    );
    for n in 1..=4 {
        screen.tick(sec(61) + D::from_millis(n * 30), 43202, true);
    }
    assert_eq!(screen.brightness(), 20);
    assert_eq!(screen.next_deadline(sec(61), D::ZERO), sec(119));
    screen.tick(sec(62), 23 * 3600 + 2, true);
    assert_eq!(screen.mode, Mode::Off);
    screen.wake(sec(63));
    screen.tick(sec(122), 23 * 3600 + 62, true);
    assert_eq!(screen.next_deadline(sec(122), D::ZERO), sec(123));
}

#[test]
fn auto_off_and_saver_at_exact_minute_boundaries() {
    for adapter in [true, false] {
        for minutes in OFF_DELAYS {
            let mut prefs = Preferences::default();
            prefs.adapter_min = if adapter { minutes } else { 5 };
            prefs.battery_min = if adapter { 5 } else { minutes };
            prefs.saver_min = NEVER;
            let mut s = Screen::new(prefs, 610);
            let t = sec(u64::from(minutes) * 60);
            s.tick(t - sec(1), 42000, adapter);
            assert_eq!(s.mode, Mode::Active);
            s.tick(t, 42000, adapter);
            assert_eq!(
                s.mode,
                if minutes == NEVER {
                    Mode::Active
                } else {
                    Mode::Off
                }
            );
            s.tick(t + sec(1), 42000, !adapter);
            assert_eq!(s.mode, Mode::Active);
        }
    }
    for minutes in SAVER_DELAYS {
        let mut prefs = Preferences::default();
        prefs.saver_min = minutes;
        let mut s = Screen::new(prefs, 320);
        s.tick(sec(u64::from(minutes) * 60), 42000, true);
        assert_eq!(
            s.mode,
            if minutes == NEVER {
                Mode::Active
            } else {
                Mode::Saver
            }
        );
    }
}
#[test]
fn night_follows_real_local_minutes_when_a_clock_hour_skips_or_repeats() {
    use time::{Date, Month};
    let mut s = Screen::new(Preferences::default(), 308);
    s.prefs.clock = crate::datetime::Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
    s.prefs.from = 23 * 60;
    s.prefs.to = 150;
    let utc = |month, day| {
        Date::from_calendar_date(2026, month, day)
            .unwrap()
            .with_hms(1, 0, 0)
            .unwrap()
            .assume_utc()
            .unix_timestamp()
    };
    let spring = utc(Month::March, 29);
    let autumn = utc(Month::October, 25);
    let mut tick = |t, unix| {
        s.tick(sec(t), s.prefs.clock.seconds_since_midnight(unix), true);
        s.mode
    };
    assert_eq!(tick(90, spring - 1), Mode::Off);
    assert_eq!(tick(91, spring), Mode::Active);
    assert_eq!(tick(120, autumn - 1), Mode::Active);
    // The autumn repeat starts a new night with no recent touch.
    assert_eq!(tick(121, autumn), Mode::Off);
    assert_eq!(tick(181, autumn + 60), Mode::Off);
    assert_eq!(tick(1921, autumn + 1800), Mode::Active);
}

#[test]
fn changing_zone_at_midnight_rechecks_night_without_resetting_battery_idle() {
    use crate::datetime::Clock;
    use time::{Date, Month};
    let mut s = Screen::new(Preferences::default(), 308);
    let midnight = Date::from_calendar_date(2026, Month::December, 16)
        .unwrap()
        .with_hms(23, 0, 0)
        .unwrap()
        .assume_utc()
        .unix_timestamp();
    let amsterdam = Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
    let tokyo = Clock::from_vendor("[datetime]\ntimezone=Asia/Tokyo");
    let mut tick = |t, clock: Clock| {
        s.prefs.clock = clock;
        let wall = clock.seconds_since_midnight(midnight + t as i64 - 60);
        s.tick(sec(t), wall, false);
        (s.mode, s.seconds)
    };
    assert_eq!(tick(0, amsterdam), (Mode::Active, 23 * 3600 + 59 * 60));
    assert_eq!(tick(60, amsterdam), (Mode::Off, 0));
    assert_eq!(tick(61, tokyo), (Mode::Active, 8 * 3600 + 1));
    // A zone update is not a touch. Returning to night restores sleep.
    assert_eq!(tick(62, amsterdam), (Mode::Off, 2));
    s.wake(sec(63));
    s.tick(sec(122), 62, false);
    assert_eq!(s.mode, Mode::Active);
    s.tick(sec(123), 63, false);
    assert_eq!(s.mode, Mode::Off);
}

#[test]
fn only_a_recent_touch_or_startup_grants_grace_at_night_entry() {
    for touch in [false, true] {
        let mut s = Screen::new(Preferences::default(), 308);
        let start = 23 * 3600;
        s.tick(sec(0), start - 105, true);
        s.tick(sec(100), start - 5, false);
        if touch {
            s.touch(sec(100));
        }
        s.tick(sec(105), start, false);
        assert_eq!(s.mode, if touch { Mode::Active } else { Mode::Off });
        s.tick(sec(164), start + 59, false);
        assert_eq!(s.mode, if touch { Mode::Active } else { Mode::Off });
        s.tick(sec(165), start + 60, false);
        assert_eq!(s.mode, Mode::Off);
    }
}

#[test]
fn changing_supply_dismisses_the_saver_and_wakes_for_one_minute_at_night() {
    for adapter in [true, false] {
        let mut s = Screen::new(Preferences::default(), 308);
        s.prefs.saver_min = 1;
        s.tick(sec(60), 21 * 3600, adapter);
        assert_eq!(s.mode, Mode::Saver);
        s.tick(sec(61), 21 * 3600 + 1, !adapter);
        assert_eq!(s.mode, Mode::Active);
        s.tick(sec(150), 86399, !adapter);
        assert_eq!(s.mode, Mode::Off);
        s.tick(sec(151), 0, adapter);
        assert_eq!(s.mode, Mode::Active);
        s.tick(sec(210), 59, adapter);
        assert_eq!(s.mode, Mode::Active);
        s.tick(sec(211), 60, adapter);
        assert_eq!(s.mode, Mode::Off);
    }
}

#[test]
fn dawn_restores_the_saver_unless_power_or_button_dismissed_it() {
    for adapter in [true, false] {
        let mut s = Screen::new(Preferences::default(), 308);
        s.prefs.saver_min = 1;
        s.tick(sec(60), 22 * 3600, adapter);
        assert_eq!(s.mode, Mode::Saver);
        s.tick(sec(120), 23 * 3600, adapter);
        assert_eq!(s.mode, Mode::Off);
        s.tick(sec(121), 7 * 3600, adapter);
        assert_eq!(s.mode, Mode::Saver);
        s.power_key(true, sec(122));
        assert!(s.power_key(false, sec(122) + D::from_millis(200)));
        assert_eq!(s.mode, Mode::Off);
        s.power_key(true, sec(123));
        assert!(s.power_key(false, sec(123) + D::from_millis(200)));
        assert_eq!(s.mode, Mode::Active);
    }
}

#[test]
fn missing_clock_is_not_sunrise() {
    for adapter in [true, false] {
        let mut s = Screen::new(Preferences::default(), 308);
        s.tick(sec(60), 86399, adapter);
        assert_eq!(s.mode, Mode::Off);
        s.clock_unavailable = true;
        s.tick(sec(61), 0, adapter);
        assert_eq!(s.mode, Mode::Off);
        s.wake(sec(62));
        s.tick(sec(121), 0, adapter);
        assert_eq!(s.mode, Mode::Active);
        assert_eq!(s.next_deadline(sec(121), D::ZERO), sec(122));
        s.tick(sec(122), 0, adapter);
        assert_eq!(s.mode, Mode::Off);
        s.clock_unavailable = false;
        s.tick(sec(123), 7 * 3600 - 1, adapter);
        assert_eq!(s.mode, Mode::Off);
        s.tick(sec(124), 7 * 3600, adapter);
        assert_eq!(s.mode, Mode::Active);
    }
}

#[test]
fn night_spans_midnight_and_exits_on_time() {
    let mut s = Screen::new(Preferences::default(), 308);
    s.tick(sec(90), 22 * 3600, true);
    s.tick(sec(91), 23 * 3600, true);
    assert_eq!(s.brightness(), 5);
    s.wake(sec(98));
    s.tick(sec(157), 120, true);
    assert_eq!(s.mode, Mode::Active);
    s.tick(sec(158), 121, true);
    assert_eq!(s.mode, Mode::Off);
    s.tick(sec(159), 7 * 3600, true);
    assert_eq!(s.brightness(), 308);
    s.prefs.from = 60;
    s.prefs.to = 120;
    assert!(!s.prefs.at_night(59));
    assert!(s.prefs.at_night(60));
    assert!(!s.prefs.at_night(120));
}
#[test]
fn redraw_depends_on_clock_precision_and_skips_missed_ticks() {
    let mut s = Screen::new(Preferences::default(), 20);
    s.tick(sec(0), 43200, true);
    assert!(!s.tick(sec(1), 43201, true));
    assert!(s.tick(sec(123), 43323, true));
    assert_eq!(s.seconds, 43323);
    s.mode = Mode::Saver;
    assert!(!s.tick(sec(124), 43324, true));
    s.prefs.saver = 0;
    assert!(s.tick(sec(125), 43325, true));
    s.mode = Mode::Off;
    assert!(!s.tick(sec(126), 43400, true));
}
#[test]
fn smoothing_deadband_and_short_press() {
    let mut s = Screen::new(Preferences::default(), 26);
    s.ambient(0);
    s.tick(sec(1), 42000, true);
    assert_eq!(s.level, 26);
    s.ambient(500);
    s.tick(sec(2), 42000, true);
    assert_eq!(s.level, 29);
    s.tick(sec(2) + D::from_millis(29), 42000, true);
    assert_eq!(s.level, 29);
    assert!(!s.power_key(true, sec(3)));
    assert!(s.power_key(false, sec(4)));
    assert_eq!(s.brightness(), 5);
    s.power_key(true, sec(6));
    assert!(!s.power_key(false, sec(8)));
    assert_eq!(s.mode, Mode::Off);
    s.power_key(true, sec(10));
    assert!(s.power_key(false, sec(11)));
    assert_eq!(s.brightness(), 29);
}

#[test]
fn touch_reverses_an_incomplete_fade_and_power_cancels_it() {
    let ms = D::from_millis;
    let mut screen = Screen::default();
    screen.show_saver();
    assert_eq!(screen.visible_frame(ms(10)), (Mode::Active, 1.));
    let before = screen.visible_frame(ms(310));
    assert_eq!(before.0, Mode::Saver);
    screen.wake_touch(ms(320));
    assert_eq!(screen.visible_frame(ms(320)), before);
    assert!(screen.visible_frame(ms(350)).1 < before.1);
    screen.power_key(true, ms(360));
    assert!(screen.power_key(false, ms(410)));
    assert_eq!(screen.visible_frame(ms(420)), (Mode::Off, 1.));
    assert!(!screen.fading());
    screen.show_saver();
    assert_eq!(screen.visible_frame(ms(430)), (Mode::Saver, 0.));
}
