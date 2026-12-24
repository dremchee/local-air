use super::*;
use crate::input::geometry::point;
use time::Month;

fn editor() -> App {
    let mut nav = App::co2();
    nav.navigation.page = Page::DateTime(View::Main);
    nav.screen.unix = Date::from_calendar_date(2024, Month::January, 31)
        .unwrap()
        .with_hms(20, 59, 45)
        .unwrap()
        .assume_utc()
        .unix_timestamp();
    nav
}
fn tap(nav: &mut App, x: f32, y: f32) {
    let Page::DateTime(view) = nav.navigation.page else {
        panic!("not in clock editor")
    };
    for down in [true, false] {
        nav.datetime_input(view, Pointer::button(x, y, down), Duration::ZERO);
    }
}
#[test]
fn sync_notice_follows_station_status_and_yields_to_the_rtc_warning() {
    let mut ui = crate::Preview::new().unwrap();
    ui.app.navigation.page = Page::DateTime(View::Main);
    let mut state = serde_json::json!({"version":1,"sensors":{},"now_ms":1_792_888_200_000i64});
    for (status, expected) in [
        ("checking", Some(Key::TimeSyncChecking)),
        ("synced", Some(Key::TimeSynced)),
        ("unavailable", Some(Key::TimeServerUnavailable)),
        ("conflict", Some(Key::ReviewClock)),
        ("failed", Some(Key::TimeSyncFailed)),
        ("off", None),
        ("unknown", None),
    ] {
        state["time_sync"] = status.into();
        ui.app.observe(&state).unwrap();
        assert_eq!(ui.app.clock_notice(), expected);
    }
    state["time_sync"] = "unavailable".into();
    for (error, expected) in [
        ("network_pending", Key::TimeNetworkWait),
        ("server_backoff", Key::TimeSyncLater),
        ("retry_wait", Key::TimeSyncLater),
        ("dns", Key::TimeDnsError),
        ("no_public_ipv4", Key::TimeDnsError),
        ("unknown", Key::TimeServerUnavailable),
    ] {
        state["time_sync_error"] = error.into();
        ui.app.observe(&state).unwrap();
        assert_eq!(ui.app.clock_notice(), Some(expected));
    }
    state["time_sync_error"] = "retry_wait".into();
    state["time_sync"] = "synced".into();
    ui.app.observe(&state).unwrap();
    assert_eq!(ui.app.clock_notice(), Some(Key::TimeSynced));
    tap(&mut ui.app, 600., 260.);
    assert_eq!(ui.app.clock_notice(), None);
    ui.app.editors.datetime.rtc_unconfirmed = true;
    assert_eq!(ui.app.clock_notice(), Some(Key::ClockMayReset));
    tap(&mut ui.app, 600., 260.);
    assert_eq!(ui.app.clock_notice(), Some(Key::ClockMayReset));
    ui.app.editors.datetime.rtc_unconfirmed = false;
    state.as_object_mut().unwrap().remove("time_sync");
    ui.app.observe(&state).unwrap();
    assert_eq!(ui.app.clock_notice(), None);
}

#[test]
fn the_rtc_warning_goes_once_a_network_sync_saves_the_clock() {
    let mut ui = crate::Preview::new().unwrap();
    let mut state = serde_json::json!({"version":1,"sensors":{},"now_ms":1_792_888_200_000i64});
    let mut observe = |saved: Option<bool>| {
        state["rtc_saved"] = serde_json::json!(saved);
        state["time_sync"] = "synced".into();
        ui.app.observe(&state).unwrap();
        ui.app.clock_notice()
    };
    // The panel can start after the failed attempt.
    assert_eq!(observe(None), Some(Key::TimeSynced));
    assert_eq!(observe(Some(false)), Some(Key::ClockMayReset));
    assert_eq!(observe(Some(false)), Some(Key::ClockMayReset));
    assert_eq!(observe(Some(true)), Some(Key::TimeSynced));
}

#[test]
fn all_zones_and_months_follow_the_selected_locale() {
    let draft = Draft::default();
    for locale in Locale::ALL {
        for &(_, city, _) in ZONES {
            let translated = locale.text(city);
            assert!(!translated.is_empty());
            if locale != Locale::Ru {
                assert_ne!(Locale::Ru.text(city), translated);
            }
        }
        for i in 0..12 {
            let month = draft.display(Field::Month, i, locale);
            assert!(!month.is_empty());
            if locale != Locale::Ru {
                assert_ne!(month, draft.display(Field::Month, i, Locale::Ru));
            }
        }
    }
    assert_eq!(Locale::En.text(ZONES[42].1), "Moscow");
    assert_eq!(Locale::ZhHans.text(ZONES[42].1), "莫斯科");
    assert_eq!(draft.display(Field::Month, 0, Locale::Fr), "janv.");
}

#[test]
fn localized_pickers_use_the_same_order_for_display_and_touch() {
    let mut n = editor();
    n.screen.prefs.locale = Locale::ZhHant;
    tap(&mut n, 600., 260.);
    tap(&mut n, 210., 460.);
    tap(&mut n, 170., 504.);
    assert_eq!(n.editors.datetime.draft.date.year(), 2025);
    assert_eq!(
        n.editors
            .datetime
            .wheel_text(Field::Month, 0, Locale::ZhHant),
        "1月"
    );
    tap(&mut n, 580., 336.);
    assert_eq!(n.editors.datetime.draft.date.day(), 30);
    let date = n.editors.datetime.draft.date.midnight().assume_utc();
    assert_eq!(Locale::ZhHant.date(date, true), "2025/01/30");
    assert_eq!(Locale::En.date(date, true), "01/30/2025");
    assert_eq!(Locale::Ru.date(date, true), "30.01.2025");
    let clock = Clock {
        h24: false,
        ..Clock::default()
    };
    assert_eq!(clock.localized_time(Locale::ZhHans, 0, 1), "上午 12:01");
    assert_eq!(clock.localized_time(Locale::ZhHant, 12, 1), "下午 12:01");
    assert_eq!(clock.localized_time(Locale::En, 13, 5), "01:05 PM");
}

#[test]
fn vendor_clock_reads_correct_section_and_validates_zone() {
    let mut c=Clock::from_vendor("[application]\nis_24h=false\n[datetime]\nis_automatically=1\ntimezone=Europe/Moscow\ntimezone_auto=Asia/Katmandu\n[location]\ntimezone=Europe/Minsk\n");
    assert!(c.valid() && c.automatic && !c.h24);
    assert_eq!(c.offset_min, 345);
    assert_eq!(gmt(c.offset_min), "GMT+05:45");
    assert_eq!(c.time_text(0, 1), "12:01 AM");
    assert_eq!(c.time_text(12, 1), "12:01 PM");
    assert_eq!(c.time_text(23, 1), "11:01 PM");
    c.zone = 255;
    assert!(!c.valid());
    for (i, z) in ZONES.iter().enumerate() {
        c.select(i);
        assert!(c.valid());
        assert_eq!(c.offset_min, z.2);
        assert_eq!(RULES[i].iana_name(), Some(z.0));
    }
}
#[test]
fn manual_input_rejects_missing_hour_and_offers_both_repeated_instants() {
    let mut n = editor();
    n.screen.prefs.clock =
        Clock::from_vendor("[datetime]\nis_automatically=false\ntimezone=Europe/Amsterdam");
    let utc = |month, day, hour| {
        Date::from_calendar_date(2026, month, day)
            .unwrap()
            .with_hms(hour, 30, 0)
            .unwrap()
            .assume_utc()
            .unix_timestamp()
    };
    n.screen.unix = utc(Month::March, 29, 0);
    tap(&mut n, 200., 560.);
    tap(&mut n, 210., 504.);
    assert_eq!(n.editors.datetime.draft.hour, 2);
    tap(&mut n, 655., 60.);
    assert!(n.editors.datetime.pending.is_none());
    assert_eq!(n.navigation.page, Page::DateTime(View::Time));
    tap(&mut n, 60., 60.);
    for (initial, choice) in [(0, 1), (1, 0)] {
        n.screen.unix = utc(Month::October, 25, initial);
        tap(&mut n, 200., 560.);
        assert_eq!(n.editors.datetime.second_occurrence, initial == 1);
        tap(&mut n, if choice == 0 { 150. } else { 510. }, 160.);
        tap(&mut n, 655., 60.);
        assert_eq!(
            n.editors.datetime.pending.take(),
            Some(utc(Month::October, 25, choice))
        );
    }
}

#[test]
fn auto_blocks_manual_fields_date_clamps_and_confirms_utc() {
    let mut n = editor();
    for y in [360., 460., 560.] {
        tap(&mut n, 200., y);
        assert_eq!(n.navigation.page, Page::DateTime(View::Main));
    }
    tap(&mut n, 600., 260.);
    tap(&mut n, 210., 460.);
    tap(&mut n, 345., 504.);
    assert_eq!(n.editors.datetime.draft.date.day(), 29);
    tap(&mut n, 560., 504.);
    assert_eq!(n.editors.datetime.draft.date.day(), 28);
    assert!(n.editors.datetime.pending.is_none());
    tap(&mut n, 660., 60.);
    let t = OffsetDateTime::from_unix_timestamp(n.editors.datetime.pending.unwrap()).unwrap();
    assert_eq!(t.to_calendar_date(), (2025, Month::February, 28));
    assert_eq!(t.to_hms(), (20, 59, 45));
}
#[test]
fn twelve_hour_picker_handles_midnight_and_cancel() {
    let mut n = editor();
    tap(&mut n, 600., 160.);
    tap(&mut n, 600., 260.);
    tap(&mut n, 200., 560.);
    tap(&mut n, 135., 336.);
    tap(&mut n, 60., 60.);
    assert!(n.editors.datetime.pending.is_none());
    tap(&mut n, 200., 560.);
    tap(&mut n, 135., 336.);
    tap(&mut n, 310., 504.);
    tap(&mut n, 535., 504.);
    assert_eq!(
        n.editors.datetime.wheel_text(Field::Hour12, 0, Locale::Ru),
        "12"
    );
    tap(&mut n, 660., 60.);
    let t = OffsetDateTime::from_unix_timestamp(n.editors.datetime.pending.unwrap()).unwrap();
    assert_eq!(t.to_calendar_date(), (2024, Month::January, 30));
    assert_eq!(t.to_hms(), (21, 0, 0));
}
#[test]
fn a_lost_date_cancels_the_held_picker_before_exposing_the_automatic_switch() {
    for y in [460., 560.] {
        let mut n = editor();
        n.screen.prefs.clock.automatic = false;
        tap(&mut n, 200., y);
        let held = point(605., 260.);
        n.input_at(Pointer::Down(held), Duration::from_millis(10));
        assert!(n.touching());
        n.sync_display_time(None);
        assert_eq!(n.navigation.page, Page::DateTime(View::Main));
        n.input_at(Pointer::Up(held), Duration::from_millis(50));
        assert!(!n.screen.prefs.clock.automatic);
        assert!(!n.touching());
    }
}

#[test]
fn missing_clock_blocks_pickers_and_keeps_saved_correction() {
    let mut n = editor();
    n.screen.prefs.clock.automatic = false;
    n.screen.prefs.correction = 480;
    n.editors.datetime.pending = Some(n.screen.unix - 720);
    n.navigation.page = Page::DateTime(View::Time);
    n.sync_display_time(None);
    assert!(n.editors.datetime.pending.is_none());
    for y in [460., 560.] {
        tap(&mut n, 200., y);
        assert_eq!(n.navigation.page, Page::DateTime(View::Main));
    }
    let raw = n.screen.unix;
    n.sync_display_time(Some(raw));
    assert_eq!(n.screen.prefs.correction, 480);
    assert_eq!(n.screen.unix, raw + 480);
    tap(&mut n, 200., 560.);
    assert_eq!(n.navigation.page, Page::DateTime(View::Time));
}
#[test]
fn zone_flick_coasts_then_can_be_interrupted() {
    let mut n = editor();
    tap(&mut n, 600., 260.);
    tap(&mut n, 200., 360.);
    let y = n.editors.datetime.scroll;
    let view = View::Zone;
    n.datetime_input(
        view,
        Pointer::Down(point(350., 650.)),
        Duration::from_millis(10),
    );
    n.datetime_input(
        view,
        Pointer::Up(point(350., 450.)),
        Duration::from_millis(110),
    );
    assert_eq!(n.editors.datetime.scroll, y + 200.);
    assert!(n.datetime_tick(Duration::from_millis(260)));
    assert!(n.editors.datetime.scroll > y + 200.);
    n.datetime_input(
        view,
        Pointer::Down(point(350., 400.)),
        Duration::from_millis(270),
    );
    assert!(n.editors.datetime.touching());
    assert!(!n.datetime_tick(Duration::from_millis(350)));
    n.datetime_input(view, Pointer::Cancel, Duration::from_millis(400));
    assert!(!n.editors.datetime.touching());
    assert_eq!(n.screen.prefs.clock.zone, 42);
    n.editors.datetime.scroll = 0.;
    tap(&mut n, 200., 260.);
    assert_eq!(n.screen.prefs.clock.offset_min, -660);
    assert!(n.editors.datetime.pending.is_none());
}

fn coasting_zone_list() -> App {
    let mut n = editor();
    tap(&mut n, 600., 260.);
    tap(&mut n, 200., 360.);
    n.input_at(Pointer::Down(point(350., 650.)), Duration::from_millis(10));
    n.input_at(Pointer::Up(point(350., 450.)), Duration::from_millis(110));
    assert!(n.tick_ui(Duration::from_millis(205)));
    n
}

#[test]
fn zone_flick_stop_does_not_change_the_saved_time_zone() {
    let mut n = coasting_zone_list();
    let clock = n.screen.prefs.clock;
    let scroll = n.editors.datetime.scroll;
    let row = (scroll / settings::PITCH).ceil() as usize + 1;
    let point = settings::at(settings::top(row) - scroll).center();
    assert_ne!(row, clock.zone as usize);
    for at in [210, 510] {
        n.input_at(Pointer::Down(point.into()), Duration::from_millis(at));
        n.input_at(Pointer::Up(point.into()), Duration::from_millis(at + 40));
        assert_eq!(n.editors.datetime.scroll, scroll);
        assert!(!n.tick_ui(Duration::from_millis(at + 100)));
        if at == 210 {
            assert_eq!(n.screen.prefs.clock, clock);
        } else {
            assert_eq!(n.screen.prefs.clock.zone as usize, row);
        }
    }
    assert!(n.editors.datetime.pending.is_none());
}

#[test]
fn zone_scroll_regrab_keeps_the_axis_and_back_still_works_during_motion() {
    let mut n = coasting_zone_list();
    let scroll = n.editors.datetime.scroll;
    let clock = n.screen.prefs.clock;
    for (t, event) in [
        (210, Pointer::Down(point(300., 350.))),
        (225, Pointer::Move(point(300., 362.))),
        (280, Pointer::Up(point(465., 430.))),
    ] {
        n.input_at(event, Duration::from_millis(t));
    }
    assert_eq!(n.navigation.page, Page::DateTime(View::Zone));
    assert_eq!(n.editors.datetime.scroll, scroll - 80.);
    assert!(n.tick_ui(Duration::from_millis(310)));
    assert!(n.editors.datetime.scroll < scroll - 80.);
    for down in [true, false] {
        n.input_at(Pointer::button(60., 60., down), Duration::from_millis(315));
    }
    assert_eq!(n.navigation.page, Page::DateTime(View::Main));
    assert_eq!(n.screen.prefs.clock, clock);
    assert!(n.tick_ui(Duration::from_millis(355)));
    assert!(n
        .navigation
        .motion
        .transition()
        .is_some_and(|(_, _, back)| back));
    // tick_ui reports the motion seen before it advances the clock.
    n.tick_ui(Duration::from_millis(315 + 220));
    assert!(!n.tick_ui(Duration::from_millis(540)));
}

#[test]
fn zone_selection_requires_press_and_release_inside_the_row() {
    let mut n = editor();
    tap(&mut n, 600., 260.);
    tap(&mut n, 200., 360.);
    n.editors.datetime.scroll = 0.;
    let row = settings::row(1);
    let x = row.center().x;
    n.datetime_input(
        View::Zone,
        Pointer::Down(point(x, row.min.y - 1.)),
        Duration::ZERO,
    );
    assert!(!n.datetime_input(
        View::Zone,
        Pointer::Up(point(x, row.min.y + 1.)),
        Duration::ZERO,
    ));
    assert_eq!(n.screen.prefs.clock.zone, 42);
    tap(&mut n, x, row.center().y);
    assert_eq!(n.screen.prefs.clock.zone, 1);
}

fn flick(n: &mut App, x: f32, delta: f32, duration: u64) {
    n.input_at(Pointer::Down(point(x, 420.)), Duration::from_millis(10));
    n.input_at(
        Pointer::Up(point(x, 420. - delta)),
        Duration::from_millis(10 + duration),
    );
}

#[test]
fn kinetic_wheel_distance_depends_on_speed_and_not_frame_count() {
    let run = |duration, frames: &[u64]| {
        let mut n = editor();
        n.screen.prefs.clock.automatic = false;
        tap(&mut n, 200., 560.);
        flick(&mut n, 510., 84., duration);
        for &ms in frames {
            n.tick_ui(Duration::from_millis(ms));
        }
        n.tick_ui(Duration::from_secs(1));
        assert_eq!(n.editors.datetime.shift, 0.);
        assert!(!n.tick_ui(Duration::from_secs(2)));
        assert!(n.editors.datetime.pending.is_none());
        assert_eq!(n.editors.datetime.draft.hour, 23);
        n.editors.datetime.draft.minute
    };
    assert_eq!(run(410, &[]), 0);
    let fast = run(40, &[]);
    assert!((1..=7).contains(&fast));
    assert_eq!(fast, run(40, &[55, 80, 120, 166, 213, 400, 440]));
}

#[test]
fn kinetic_wheel_stops_on_touch_without_selecting_the_touched_row() {
    let mut n = editor();
    n.screen.prefs.clock.automatic = false;
    tap(&mut n, 200., 560.);
    flick(&mut n, 510., 84., 40);
    n.tick_ui(Duration::from_millis(130));
    let displayed = n.editors.datetime.draft.minute;
    assert_ne!(displayed, 0);
    let shift = n.editors.datetime.shift;
    assert_ne!(shift, 0.);
    n.input_at(
        Pointer::button(510., 588., true),
        Duration::from_millis(140),
    );
    assert!(!n.tick_ui(Duration::from_millis(300)));
    assert_eq!(n.editors.datetime.shift, shift);
    n.input_at(
        Pointer::button(510., 588., false),
        Duration::from_millis(310),
    );
    n.tick_ui(Duration::from_secs(1));
    assert_eq!(n.editors.datetime.shift, 0.);
    assert_eq!(n.editors.datetime.draft.minute, displayed);
    assert!(n.editors.datetime.pending.is_none());
}

#[test]
fn fast_month_passes_february_without_losing_the_31st() {
    let mut n = editor();
    n.screen.prefs.clock.automatic = false;
    tap(&mut n, 200., 460.);
    flick(&mut n, 345., 84., 80);
    assert_eq!(
        n.editors.datetime.draft.date.to_calendar_date(),
        (2024, Month::February, 29)
    );
    n.tick_ui(Duration::from_millis(100));
    n.tick_ui(Duration::from_millis(500));
    assert_eq!(
        n.editors.datetime.draft.date.to_calendar_date(),
        (2024, Month::March, 31)
    );
    assert_eq!(n.editors.datetime.shift, 0.);
    assert!(n.editors.datetime.pending.is_none());
}

#[test]
fn reversing_direction_retains_the_column_and_holding_brakes_the_flick() {
    let ms = Duration::from_millis;
    for hold in [false, true] {
        let mut n = editor();
        n.screen.prefs.clock.automatic = false;
        tap(&mut n, 200., 560.);
        n.input_at(Pointer::Down(point(510., 420.)), ms(10));
        n.input_at(Pointer::Move(point(510., 300.)), ms(70));
        n.input_at(Pointer::Move(point(210., 336.)), ms(100));
        n.input_at(
            Pointer::Up(point(210., 336.)),
            ms(if hold { 250 } else { 110 }),
        );
        n.tick_ui(ms(700));
        assert_eq!(n.editors.datetime.draft.hour, 23);
        assert_eq!(n.editors.datetime.draft.minute, if hold { 0 } else { 59 });
        assert_eq!(n.navigation.page, Page::DateTime(View::Time));
    }
}

#[test]
fn power_cancel_during_night_drag_restores_the_original_draft() {
    let ms = Duration::from_millis;
    let mut n = editor();
    n.screen.prefs.night = true;
    n.navigation.page = Page::Night;
    let before = n.screen.prefs;
    for down in [true, false] {
        n.input(Pointer::button(140., 260., down));
    }
    n.input_at(Pointer::Down(point(510., 420.)), ms(10));
    n.input_at(Pointer::Move(point(510., 336.)), ms(40));
    assert_ne!(n.editors.datetime.night_minutes(), before.from);
    n.power_key(true, ms(60));
    assert!(n.power_key(false, ms(100)));
    assert!(!n.touching());
    n.input_at(Pointer::Up(point(660., 60.)), ms(130));
    n.tick_ui(ms(600));
    assert_eq!(n.editors.datetime.night_minutes(), before.from);
    assert_eq!(n.screen.prefs, before);
    assert_eq!(n.navigation.page, Page::NightTime(true));
    assert!(n.editors.datetime.pending.is_none());
}

#[test]
fn night_picker_uses_localized_period_and_never_queues_clock_changes() {
    for locale in Locale::ALL {
        for (row, from, expected) in [(260., true, 11 * 60), (360., false, 19 * 60)] {
            let mut n = editor();
            n.screen.prefs.locale = locale;
            n.screen.prefs.clock.h24 = false;
            n.screen.prefs.night = true;
            n.screen.prefs.from = 23 * 60;
            n.screen.prefs.to = 7 * 60;
            n.sync_display_time(None);
            let before = n.screen.prefs;
            n.navigation.page = Page::Night;
            let tap = |n: &mut App, x, y| {
                for down in [true, false] {
                    n.input(Pointer::button(x, y, down));
                }
            };
            for confirm in [false, true] {
                tap(&mut n, 120., row);
                assert_eq!(n.navigation.page, Page::NightTime(from));
                tap(&mut n, 135., if from { 336. } else { 504. });
                assert_eq!(n.screen.prefs, before);
                tap(&mut n, if confirm { 655. } else { 60. }, 60.);
                assert_eq!(n.navigation.page, Page::Night);
                assert!(n.editors.datetime.pending.is_none());
                let mut after = before;
                if confirm {
                    if from {
                        after.from = expected;
                    } else {
                        after.to = expected;
                    }
                }
                assert_eq!(n.screen.prefs, after);
            }
        }
    }
}

#[test]
fn wheel_drag_cancel_and_release_snap() {
    let mut n = editor();
    tap(&mut n, 600., 260.);
    tap(&mut n, 200., 560.);
    let view = View::Time;
    for event in [Pointer::Cancel, Pointer::Up(point(210., 350.))] {
        n.datetime_input(
            view,
            Pointer::Down(point(210., 420.)),
            Duration::from_millis(1),
        );
        n.datetime_input(
            view,
            Pointer::Move(point(210., 350.)),
            Duration::from_millis(50),
        );
        assert_eq!(n.editors.datetime.draft.hour, 0);
        n.datetime_input(view, event, Duration::from_millis(100));
        if matches!(event, Pointer::Cancel) {
            assert_eq!(n.editors.datetime.draft.hour, 23);
        }
    }
    assert_ne!(n.editors.datetime.shift, 0.);
    assert!(n.datetime_tick(Duration::from_millis(300)));
    assert_eq!(n.editors.datetime.shift, 0.);
    assert!(!n.datetime_tick(Duration::from_millis(350)));
    assert!(n.editors.datetime.pending.is_none());
}

#[test]
fn date_and_time_rows_slide_out_when_the_automatic_switch_turns() {
    const MS: fn(u64) -> Duration = Duration::from_millis;
    let mut ui = crate::Preview::new().unwrap();
    ui.app.navigation.page = Page::DateTime(View::Main);
    ui.app.screen.unix = 1_797_349_260;
    ui.app.screen.prefs.clock.automatic = true;
    let mut pixels = vec![[0; 4]; crate::SIDE * crate::SIDE];
    // The edge of the tiles from the bottom of the time zone row down.
    let mut column = |ui: &mut crate::Preview| {
        ui.render(&mut pixels).unwrap();
        (400..620)
            .map(|y| pixels[y * crate::SIDE + 60])
            .collect::<Vec<_>>()
    };
    let turn = |ui: &mut crate::Preview, ms| {
        let at = Point { x: 606., y: 260. };
        ui.app.input_at(Pointer::Down(at), MS(ms));
        assert!(ui.app.input_at(Pointer::Up(at), MS(ms)));
    };
    let hidden = column(&mut ui);
    let empty = hidden[0];
    turn(&mut ui, 1000);
    assert!(!ui.app.screen.prefs.clock.automatic);
    assert_eq!(column(&mut ui), hidden);
    ui.app.tick_ui(MS(1060));
    let half = column(&mut ui);
    // Whole tiles are on the way, not faded ones.
    let tile = *half.iter().find(|&&pixel| pixel != empty).unwrap();
    assert!(half.iter().filter(|&&pixel| pixel == tile).count() > 40);
    // Turned back halfway, the rows return from the same place.
    turn(&mut ui, 1060);
    assert_eq!(column(&mut ui), half);
    ui.app.tick_ui(MS(1500));
    assert!(!ui.app.navigation.motion.animating());
    assert_eq!(column(&mut ui), hidden);
    turn(&mut ui, 2000);
    ui.app.tick_ui(MS(2400));
    assert!(!ui.app.navigation.motion.animating());
    let shown = column(&mut ui);
    assert_eq!((shown[60], shown[160]), (tile, tile));
    assert_eq!(shown[10], empty);
}

#[test]
fn the_notice_follows_the_rows_and_gives_way_without_a_clock() {
    let clock = |automatic| Clock {
        automatic,
        ..Clock::default()
    };
    let last = |automatic, unix| {
        let notice = Some(Key::ClockMayReset);
        let list = main_list(&clock(automatic), Locale::En, unix, false, notice);
        let index = list.items.len() - 1;
        (list.items[index].key, list.row(index))
    };
    let unix = Some(1_797_349_260);
    assert_eq!(last(true, unix), (Some("notice"), settings::row(3)));
    assert_eq!(last(false, unix), (Some("manual notice"), settings::row(5)));
    assert_eq!(last(false, None), (Some("time"), settings::row(4)));
}
