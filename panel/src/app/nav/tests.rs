use super::*;
use crate::screen::Screen;
fn at(n: &mut App, ms: u64, event: Pointer) {
    n.input_at(event, Duration::from_millis(ms));
}

#[test]
fn short_swipe_switches_by_duration_and_bounces_by_velocity() {
    for (elapsed, hold, target, bounces) in [
        (38, 6, Page::Quick, true),
        (38, 180, Page::Quick, false),
        (38, 300, Page::Sensors, false),
        (400, 6, Page::Sensors, false),
    ] {
        let mut n = App::co2();
        at(&mut n, 0, Pointer::Down(point(500., 380.)));
        at(&mut n, elapsed / 4, Pointer::Move(point(494., 380.)));
        assert!((n.navigation.motion.position(false) * 720. - 6.).abs() < 0.001);
        at(&mut n, elapsed, Pointer::Move(point(452., 380.)));
        let release = elapsed + hold;
        at(&mut n, release, Pointer::Up(point(452., 380.)));
        assert_eq!(
            n.navigation.page, target,
            "move {elapsed} ms, hold {hold} ms"
        );
        let quick = target == Page::Quick;
        let mut prev = n.navigation.motion.position(quick);
        assert_eq!(n.navigation.motion.dot(quick), 0.);
        let mut peak = 0_f32;
        let mut returning = false;
        for ms in 1..=310 {
            n.tick_ui(Duration::from_millis(release + ms));
            let x = n.navigation.motion.position(quick);
            if bounces {
                if x < prev {
                    returning = true
                }
                if returning {
                    assert!(x <= prev && x >= 1.)
                }
                peak = peak.max((x - 1.) * 720.);
            } else if quick {
                assert!(x >= prev && x <= 1.);
            } else {
                assert!(x >= 0. && x <= prev);
                assert_eq!(n.navigation.motion.dot(false), 0.);
            }
            prev = x;
        }
        if bounces {
            assert!((3.0..=8.01).contains(&peak));
        }
        assert_eq!(prev, f32::from(quick));
        assert!(!n.navigation.motion.animating());
    }
}

#[test]
fn fast_swipe_requires_twelve_pixels_and_includes_three_hundred_ms() {
    for (page, next, direction) in [
        (Page::Sensors, Page::Quick, -1.),
        (Page::Quick, Page::Sensors, 1.),
    ] {
        let quick = page == Page::Quick;
        let origin = f32::from(quick);
        for (distance, elapsed, target) in [(11., 300, page), (12., 300, next), (12., 301, page)] {
            let mut n = App::co2();
            n.navigation.page = page;
            let end = point(360. + direction * distance, 380.);
            at(&mut n, 10, Pointer::Down(point(360., 380.)));
            at(
                &mut n,
                25,
                Pointer::Move(point(360. + direction * 5., 380.)),
            );
            assert_eq!(n.navigation.motion.position(quick), origin);
            at(&mut n, 40, Pointer::Move(end));
            assert!(
                ((n.navigation.motion.position(quick) - origin) * 720. + direction * distance)
                    .abs()
                    < 0.001
            );
            at(&mut n, 10 + elapsed, Pointer::Up(end));
            assert_eq!(
                n.navigation.page, target,
                "{page:?}, {distance} px in {elapsed} ms"
            );
        }
    }
}

#[test]
fn slow_swipe_switches_only_after_crossing_half_the_screen() {
    for (page, next, direction) in [
        (Page::Sensors, Page::Quick, -1.),
        (Page::Quick, Page::Sensors, 1.),
    ] {
        let quick = page == Page::Quick;
        let origin = f32::from(quick);
        let start = point(360. - direction * 140., 380.);
        for (distance, target) in [(359., page), (361., next)] {
            let mut n = App::co2();
            n.navigation.page = page;
            let end = point(start.x + direction * distance, start.y);
            at(&mut n, 10, Pointer::Down(start));
            at(&mut n, 410, Pointer::Move(end));
            assert!(
                ((n.navigation.motion.position(quick) - origin) * 720. + direction * distance)
                    .abs()
                    < 0.001
            );
            at(&mut n, 510, Pointer::Up(end));
            assert_eq!(n.navigation.page, target, "{page:?}, {distance} px");
        }
    }
}

#[test]
fn pulling_past_either_edge_resists_and_returns_without_bouncing() {
    for (page, direction) in [(Page::Sensors, 1.), (Page::Quick, -1.)] {
        let quick = page == Page::Quick;
        let origin = f32::from(quick);
        let mut n = App::co2();
        n.navigation.page = page;
        at(&mut n, 10, Pointer::Down(point(360., 380.)));
        let end = point(360. + direction * 120., 380.);
        at(&mut n, 40, Pointer::Move(end));
        let pulled = n.navigation.motion.position(quick);
        let expected = 120_f32.powf(0.85) - 1.;
        assert!(((origin - pulled) * direction * 720. - expected).abs() < 0.001);
        at(&mut n, 45, Pointer::Up(end));
        assert_eq!(n.navigation.page, page);
        assert_eq!(n.navigation.motion.position(quick), pulled);
        let mut prev = expected + 0.001;
        for ms in 46..=355 {
            n.tick_ui(Duration::from_millis(ms));
            let offset = (origin - n.navigation.motion.position(quick)) * direction * 720.;
            assert!(offset >= 0. && offset <= prev);
            assert_eq!(n.navigation.motion.dot(quick), origin);
            prev = offset;
        }
        assert_eq!(n.navigation.motion.position(quick), origin);
        assert!(!n.navigation.motion.animating());
    }
}

#[test]
fn grabbing_edge_return_keeps_the_current_offset() {
    for (page, direction) in [(Page::Sensors, 1.), (Page::Quick, -1.)] {
        let quick = page == Page::Quick;
        let origin = f32::from(quick);
        let mut n = App::co2();
        n.navigation.page = page;
        let start = point(360., 380.);
        let end = point(start.x + direction * 120., start.y);
        at(&mut n, 10, Pointer::Down(start));
        at(&mut n, 40, Pointer::Move(end));
        at(&mut n, 45, Pointer::Up(end));
        let pulled = n.navigation.motion.position(quick);
        n.tick_ui(Duration::from_millis(75));
        let grab = n.navigation.motion.position(quick);
        assert!((origin - grab) * direction > 0.);
        assert!((grab - pulled) * direction > 0.);
        at(&mut n, 75, Pointer::Down(end));
        at(&mut n, 100, Pointer::Move(end));
        n.tick_ui(Duration::from_millis(200));
        assert_eq!(n.navigation.motion.position(quick), grab);
        at(&mut n, 200, Pointer::Up(end));
        assert_eq!(n.navigation.page, page);
        assert_eq!(n.navigation.motion.position(quick), grab);
        n.tick_ui(Duration::from_millis(510));
        assert_eq!(n.navigation.motion.position(quick), origin);
        assert!(!n.navigation.motion.animating());
    }
}

#[test]
fn grabbing_slide_keeps_offset_and_reverses_without_tapping_quick_controls() {
    let mut n = App::co2();
    at(&mut n, 10, Pointer::Down(point(600., 350.)));
    at(&mut n, 86, Pointer::Up(point(360., 350.)));
    assert_eq!(n.navigation.page, Page::Quick);
    n.tick_ui(Duration::from_millis(154));
    let x = n.navigation.motion.position(true);
    assert!((0.5..1.).contains(&x));
    at(&mut n, 154, Pointer::Down(point(350., 350.)));
    n.tick_ui(Duration::from_millis(500));
    assert_eq!(n.navigation.motion.position(true), x);
    at(&mut n, 500, Pointer::Up(point(350., 350.)));
    assert_eq!(n.navigation.page, Page::Quick);
    assert_eq!(n.navigation.motion.position(true), x);
    n.tick_ui(Duration::from_millis(523));
    let grab = n.navigation.motion.position(true);
    at(&mut n, 523, Pointer::Down(point(350., 350.)));
    at(&mut n, 550, Pointer::Move(point(394., 350.)));
    let y = n.navigation.motion.position(true);
    assert!(((grab - y) * 720. - 44.).abs() < 0.001);
    at(&mut n, 556, Pointer::Up(point(394., 350.)));
    assert_eq!(n.navigation.page, Page::Sensors);
    assert_eq!(n.navigation.motion.position(false), y);
    n.tick_ui(Duration::from_millis(900));
    assert_eq!(n.navigation.motion.position(false), 0.);
    assert!(!n.navigation.motion.animating());
}

#[test]
fn menu_and_chart_flick_coast_only_after_a_fast_release() {
    for menu in [true, false] {
        for (elapsed, hold, coast) in [(32, 4, true), (32, 150, false), (400, 4, false)] {
            let mut n = App::co2();
            if menu {
                n.navigation.page = Page::Menu;
            } else {
                n.open_history(Window::Day);
            }
            let start = n.navigation.scroll;
            let end = if menu {
                point(300., 376.)
            } else {
                point(324., 400.)
            };
            at(&mut n, 10, Pointer::Down(point(300., 400.)));
            at(&mut n, 10 + elapsed, Pointer::Move(end));
            let release = 10 + elapsed + hold;
            at(&mut n, release, Pointer::Up(end));
            assert_eq!((n.navigation.scroll - start).abs(), 24.);
            n.tick_ui(Duration::from_millis(release + 70));
            let distance = (n.navigation.scroll - start).abs();
            if coast {
                assert!(distance > 50.);
            } else {
                assert_eq!(distance, 24.);
            }
            n.tick_ui(Duration::from_millis(release + 1500));
            // The menu scroll bar fades for 400 ms after coasting ends.
            n.tick_ui(Duration::from_millis(release + 2000));
            assert!(!n.navigation.motion.animating());
        }
    }
}
fn drag(n: &mut App, start: (f32, f32), end: (f32, f32)) {
    n.input(Pointer::Down(start.into()));
    n.input(Pointer::Move(end.into()));
    n.input(Pointer::Up(end.into()));
}
#[test]
fn history_drag_tap_tabs_and_back() {
    let mut n = App::co2();
    drag(&mut n, (648., 260.), (648., 260.));
    assert_eq!((n.navigation.page, n.history.cursor), (Page::History, 95));
    drag(&mut n, (465., 380.), (465., 380.));
    assert_eq!(n.history.cursor, 88);
    for _ in 0..4 {
        drag(&mut n, (45., 400.), (700., 400.));
    }
    assert_eq!(n.navigation.scroll, 0.);
    drag(&mut n, (73., 430.), (73., 430.));
    assert_eq!(n.history.cursor, 0);
    drag(&mut n, (520., 650.), (520., 650.));
    assert_eq!((n.history.window, n.history.cursor), (Window::Month, 29));
    for page in [Page::Legend, Page::History, Page::Sensors] {
        let x = if page == Page::Legend { 650. } else { 55. };
        drag(&mut n, (x, 50.), (x, 50.));
        assert_eq!(n.navigation.page, page);
    }
    assert_eq!(n.navigation.selected, 2);
}
#[test]
fn a_long_swipe_right_goes_back_like_the_arrow() {
    let mut n = App::co2();
    n.navigation.page = Page::Language;
    // Too steep, then too short: neither leaves the page.
    drag(&mut n, (200., 300.), (400., 400.));
    drag(&mut n, (200., 500.), (290., 500.));
    assert_eq!(n.navigation.page, Page::Language);
    drag(&mut n, (200., 500.), (500., 520.));
    assert_eq!(n.navigation.page, Page::Menu);
    // The menu returns to the quick panel that opened it.
    drag(&mut n, (200., 500.), (500., 500.));
    assert_eq!(n.navigation.page, Page::Quick);
    // The brightness slider and keyboards keep sideways moves to themselves.
    n.navigation.page = Page::Screen;
    drag(&mut n, (150., 260.), (500., 260.));
    assert_eq!(n.navigation.page, Page::Screen);
    drag(&mut n, (150., 500.), (500., 500.));
    assert_eq!(n.navigation.page, Page::Menu);
    n.navigation.page = Page::Offset(crate::offset::View::Keyboard);
    drag(&mut n, (150., 600.), (500., 600.));
    assert_eq!(
        n.navigation.page,
        Page::Offset(crate::offset::View::Keyboard)
    );
}
#[test]
fn back_swipes_use_the_same_angle_on_charts_and_in_editors() {
    for (page, parent) in [
        (Page::History, Page::Sensors),
        (Page::Legend, Page::History),
        (Page::TvocHelp, Page::Sensors),
        (Page::Forecast, Page::Sensors),
        (Page::Location(crate::location::View::Main), Page::Menu),
        (Page::DateTime(crate::datetime::View::Main), Page::Menu),
        (
            Page::Weather(settings::weather::View::Kind),
            Page::Location(crate::location::View::Main),
        ),
        (Page::Wifi(crate::wifi::View::List), Page::Quick),
    ] {
        let mut n = App::co2();
        n.navigation.page = page;
        drag(&mut n, (200., 40.), (380., 101.));
        assert_eq!(n.navigation.page, page, "{page:?}");
        drag(&mut n, (200., 40.), (380., 100.));
        assert_eq!(n.navigation.page, parent, "{page:?}");
    }
}

#[test]
fn swiping_above_the_city_keyboard_keeps_the_search_open() {
    let mut n = App::co2();
    n.navigation.page = Page::Location(crate::location::View::Search);
    drag(&mut n, (200., 140.), (500., 140.));
    assert_eq!(
        n.navigation.page,
        Page::Location(crate::location::View::Search)
    );
}

#[test]
fn a_vertical_scroll_keeps_the_contact_when_the_finger_turns_right() {
    for page in [
        Page::Menu,
        Page::TvocHelp,
        Page::About,
        Page::Legend,
        Page::Diagnostics(Diagnostic::Overview),
        Page::Wifi(crate::wifi::View::List),
        Page::Location(crate::location::View::List),
        Page::Weather(settings::weather::View::Kind),
        Page::DateTime(crate::datetime::View::Zone),
    ] {
        let mut n = App::co2();
        n.navigation.page = page;
        n.input(Pointer::Down(point(200., 400.)));
        n.input(Pointer::Move(point(200., 360.)));
        n.input(Pointer::Up(point(500., 340.)));
        assert_eq!(n.navigation.page, page);
        assert!(!n.touching());
    }
}

#[test]
fn button_cancel_does_not_count_as_a_touch_before_night() {
    let mut nav = App::co2();
    let sec = Duration::from_secs;
    nav.screen.tick(sec(90), 23 * 3600 - 10, false);
    nav.power_key(true, sec(91));
    nav.power_key(false, sec(92));
    assert_eq!(nav.screen.mode, Mode::Off);
    nav.power_key(true, sec(94));
    nav.power_key(false, sec(95));
    assert_eq!(nav.screen.mode, Mode::Active);
    nav.screen.tick(sec(100), 23 * 3600, false);
    assert_eq!(nav.screen.mode, Mode::Off);

    let graph = point(650., 170.);
    nav.input_at(Pointer::Down(graph), sec(101));
    nav.input_at(Pointer::Up(graph), sec(102));
    assert_eq!(nav.navigation.page, Page::Sensors);
    nav.screen.tick(sec(161), 23 * 3600 + 61, false);
    assert_eq!(nav.screen.mode, Mode::Active);
    nav.screen.tick(sec(162), 23 * 3600 + 62, false);
    assert_eq!(nav.screen.mode, Mode::Off);
}

#[test]
fn wake_consumes_the_whole_touch_and_button_events() {
    let mut nav = App::co2();
    for mode in [Mode::Saver, Mode::Off] {
        nav.screen.mode = mode;
        drag(&mut nav, (650., 170.), (651., 171.));
        assert_eq!(nav.screen.mode, Mode::Active);
        assert_eq!(nav.navigation.page, Page::Sensors);
    }
    nav.input(Pointer::Down(point(650., 170.)));
    nav.power_key(true, Duration::from_secs(1));
    nav.power_key(false, Duration::from_millis(1180));
    nav.input(Pointer::Up(point(650., 170.)));
    assert_eq!(nav.screen.mode, Mode::Off);
    assert_eq!(nav.navigation.page, Page::Sensors);
}
#[test]
fn regrab_light_on_the_way_out_and_return_without_activating_a_control() {
    let mut n = App::co2();
    n.navigation.page = Page::Light;
    let prefs = n.screen.prefs;
    at(&mut n, 10, Pointer::Down(point(80., 290.)));
    at(&mut n, 90, Pointer::Up(point(320., 290.)));
    assert_eq!(n.navigation.page, Page::Sensors);
    n.tick_ui(Duration::from_millis(100));
    let current = n.navigation.motion.position(false);
    assert!(n.navigation.motion.sliding_light());
    at(&mut n, 100, Pointer::Down(point(550., 479.)));
    assert_eq!(n.navigation.motion.position(false), current);
    at(&mut n, 190, Pointer::Move(point(270., 479.)));
    assert!(n.navigation.motion.sliding_light());
    at(&mut n, 194, Pointer::Up(point(270., 479.)));
    n.tick_ui(Duration::from_secs(1));
    assert_eq!(n.navigation.page, Page::Light);
    assert!(!n.navigation.motion.sliding_light());
    assert_eq!(n.screen.prefs, prefs);
}

#[test]
fn both_brightness_controls_share_one_persistent_preference() {
    use crate::app::preferences::Preferences;
    let mut n = App::co2();
    n.navigation.page = Page::Quick;
    n.screen.prefs.automatic = true;
    let tap = |n: &mut App, x, y| drag(n, (x, y), (x, y));
    tap(&mut n, 355., 350.);
    tap(&mut n, 545., 380.);
    tap(&mut n, 354., 479.);
    assert_eq!(n.screen.brightness(), 510);
    tap(&mut n, 360., 645.);
    tap(&mut n, 550., 340.);
    tap(&mut n, 150., 170.);
    assert_eq!(n.navigation.page, Page::Screen);
    assert_eq!(n.screen.brightness(), 510);
    tap(&mut n, 465., 260.);
    assert_eq!(n.screen.brightness(), 755);
    tap(&mut n, 590., 160.);
    assert!(n.screen.prefs.automatic);
    let dir = std::env::temp_dir().join(format!("quick-light-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    n.screen.prefs.save(&dir).unwrap();
    let mut restored = App::co2();
    restored.screen = Screen::new(Preferences::load_station(&dir, "").unwrap(), 90);
    std::fs::remove_file(dir.join("display.json")).unwrap();
    std::fs::remove_dir(dir).unwrap();
    drag(&mut restored, (640., 245.), (80., 245.));
    tap(&mut restored, 355., 350.);
    assert_eq!(restored.navigation.page, Page::Light);
    assert_eq!(restored.screen.brightness(), 90);
    tap(&mut restored, 545., 380.);
    assert_eq!(restored.screen.brightness(), 755);
}

#[test]
fn swipe_out_of_light_keeps_selection_and_does_not_move_the_slider() {
    for automatic in [false, true] {
        let mut n = App::co2();
        n.navigation.page = Page::Light;
        n.screen.prefs.automatic = automatic;
        n.screen.prefs.manual = 470;
        let selected = n.navigation.selected;
        let prefs = n.screen.prefs;
        at(&mut n, 10, Pointer::Down(point(90., 330.)));
        at(&mut n, 65, Pointer::Move(point(450., 330.)));
        assert_eq!(n.navigation.page, Page::Light);
        assert_eq!(n.navigation.motion.position(true), 0.5);
        at(&mut n, 72, Pointer::Up(point(450., 330.)));
        assert_eq!(n.navigation.page, Page::Sensors);
        assert_eq!(n.navigation.motion.position(false), 0.5);
        n.tick_ui(Duration::from_millis(700));
        assert_eq!(n.navigation.motion.position(false), 0.);
        assert_eq!(n.navigation.selected, selected);
        assert_eq!(n.screen.prefs, prefs);
        drag(&mut n, (650., 300.), (100., 300.));
        assert_eq!(n.navigation.page, Page::Quick);
        assert_eq!(n.navigation.motion.light(false), (0., 0.));
    }
}

#[test]
fn light_drag_belongs_to_the_control_under_the_initial_touch() {
    let mut n = App::co2();
    n.navigation.page = Page::Light;
    n.screen.prefs.automatic = false;
    n.screen.prefs.manual = 600;
    at(&mut n, 1, Pointer::Down(point(200., 479.)));
    at(&mut n, 81, Pointer::Move(point(620., 315.)));
    assert_eq!(n.screen.prefs.manual, 1000);
    assert!(n.navigation.motion.drag.is_none());
    at(&mut n, 82, Pointer::Cancel);
    assert_eq!(n.screen.prefs.manual, 600);
    at(&mut n, 120, Pointer::Down(point(100., 320.)));
    at(&mut n, 230, Pointer::Move(point(460., 479.)));
    assert_eq!(n.navigation.motion.position(true), 0.5);
    at(&mut n, 240, Pointer::Cancel);
    assert_eq!(n.navigation.page, Page::Light);
    assert_eq!(n.screen.prefs.manual, 600);
    assert_eq!(n.navigation.motion.position(true), 1.);
    assert!(!n.touching());
}

#[test]
fn brightness_drag_is_bounded_and_cancel_does_not_save() {
    let mut nav = App::co2();
    drag(&mut nav, (620., 350.), (140., 350.));
    drag(&mut nav, (350., 350.), (350., 350.));
    assert_eq!(nav.navigation.page, Page::Light);
    drag(&mut nav, (170., 479.), (690., 479.));
    assert_eq!(nav.screen.prefs.manual, 20);
    drag(&mut nav, (540., 380.), (540., 380.));
    drag(&mut nav, (170., 479.), (690., 479.));
    assert_eq!(nav.screen.prefs.manual, 1000);
    nav.input(Pointer::Down(point(540., 479.)));
    nav.input(Pointer::Move(point(55., 479.)));
    assert_eq!(nav.screen.prefs.manual, 20);
    nav.input(Pointer::Cancel);
    assert_eq!(nav.screen.prefs.manual, 1000);
    drag(&mut nav, (354., 479.), (354., 479.));
    assert_eq!(nav.screen.prefs.manual, 510);
}
#[test]
fn night_wheel_requires_confirmation_and_adaptor_has_own_timeout() {
    let mut nav = App::co2();
    let tap = |n: &mut App, x, y| drag(n, (x, y), (x, y));
    nav.navigation.page = Page::AutoOff;
    tap(&mut nav, 100., 160.);
    tap(&mut nav, 100., 260.);
    drag(&mut nav, (200., 450.), (200., 366.));
    assert_eq!(nav.editors.datetime.night_minutes(), 0);
    tap(&mut nav, 55., 55.);
    assert_eq!(nav.screen.prefs.from, 1380);
    tap(&mut nav, 100., 260.);
    tap(&mut nav, 510., 504.);
    tap(&mut nav, 660., 60.);
    assert_eq!(nav.screen.prefs.from, 1381);
    tap(&mut nav, 55., 55.);
    tap(&mut nav, 100., 260.);
    tap(&mut nav, 170., 345.);
    tap(&mut nav, 450., 155.);
    tap(&mut nav, 180., 455.);
    assert_eq!(
        (nav.screen.prefs.adapter_min, nav.screen.prefs.battery_min),
        (15, 30)
    );
}
#[test]
fn navigate_and_scroll() {
    let mut n = App::default();
    drag(&mut n, (650., 300.), (100., 300.));
    assert_eq!(n.navigation.page, Page::Quick);
    drag(&mut n, (552., 340.), (554., 344.));
    assert_eq!(n.navigation.page, Page::Menu);
    drag(&mut n, (220., 680.), (220., 90.));
    assert_eq!(n.navigation.scroll, MAX_SCROLL);
    drag(&mut n, (200., 125.), (200., 710.));
    assert_eq!(n.navigation.scroll, 0.);
    drag(&mut n, (60., 62.), (60., 65.));
    assert_eq!(n.navigation.page, Page::Quick);
    drag(&mut n, (100., 300.), (650., 300.));
    assert_eq!(n.navigation.page, Page::Sensors);
}
#[test]
fn cancellation_and_gaps_do_not_switch_cards() {
    let mut n = App::default();
    n.input(Pointer::Down(point(125., 480.)));
    n.input(Pointer::Cancel);
    n.input(Pointer::Up(point(125., 480.)));
    drag(&mut n, (354., 470.), (355., 471.));
    drag(&mut n, (122., 445.), (122., 525.));
    assert_eq!(n.navigation.selected, 0);
}

#[test]
fn back_returns_to_the_screen_that_opened_a_section() {
    use crate::location::View as Place;
    let mut n = App::co2();
    n.navigation.page = Page::Summary;
    n.navigation.scroll = 40.;
    n.navigation.remember(Page::Summary, 40., Page::Forecast);
    n.open_forecast_chart(false, false);
    n.go_to(Page::Location(Place::Main));
    // Moving inside the section never uses the return.
    n.navigation.page = Page::Location(Place::List);
    n.navigation.go_back(Page::Location(Place::Main));
    assert_eq!(n.navigation.page, Page::Location(Place::Main));
    n.navigation.go_back(Page::Menu);
    assert_eq!(n.navigation.page, Page::Forecast);
    n.forecast_back();
    assert_eq!(
        (n.navigation.page, n.navigation.scroll),
        (Page::Summary, 40.)
    );
    // Without a return the usual parent is used.
    n.navigation.page = Page::Screen;
    n.navigation.go_back(Page::Menu);
    assert_eq!(n.navigation.page, Page::Menu);
    // A return for another section is kept for it.
    n.navigation.page = Page::About;
    n.go_to(Page::Web);
    n.navigation.page = Page::Screen;
    n.navigation.go_back(Page::Menu);
    assert_eq!(n.navigation.page, Page::Menu);
    n.navigation.page = Page::Web;
    n.navigation.go_back(Page::Menu);
    assert_eq!(n.navigation.page, Page::About);
    // The stack is bounded and empties at home.
    for _ in 0..20 {
        n.go_to(Page::Web);
    }
    assert_eq!(n.navigation.returns.len(), MAX_RETURNS);
    n.navigation.page = Page::Sensors;
    at(&mut n, 0, Pointer::Cancel);
    assert!(n.navigation.returns.is_empty());
}

#[test]
fn wrap_around_follows_the_finger_past_either_end_only_when_enabled() {
    let mut n = App::co2();
    let mut ms = 1_000;
    let mut swipe = |n: &mut App, from: f32, to: f32, release: bool| {
        ms += 1_000;
        let at = |x: f32| point(x, 400.);
        n.input_at(Pointer::Down(at(from).into()), Duration::from_millis(ms));
        n.input_at(
            Pointer::Move(at(to).into()),
            Duration::from_millis(ms + 100),
        );
        if release {
            n.input_at(Pointer::Up(at(to).into()), Duration::from_millis(ms + 150));
        }
        ms
    };
    swipe(&mut n, 80., 620., true);
    assert_eq!(n.navigation.page, Page::Sensors);
    n.screen.prefs.wrap = true;
    // Dragging right on the first page brings the last one in from the left.
    let at = swipe(&mut n, 80., 440., false);
    assert_eq!(n.navigation.motion.drag, Some(-0.5));
    n.input_at(
        Pointer::Up(point(440., 400.)),
        Duration::from_millis(at + 150),
    );
    assert_eq!(n.navigation.page, Page::Quick);
    assert!(n.navigation.motion.transition().is_none());
    // And dragging left on the last page brings the first one in from the right.
    swipe(&mut n, 620., 80., true);
    assert_eq!(n.navigation.page, Page::Sensors);
    swipe(&mut n, 620., 80., true);
    assert_eq!(n.navigation.page, Page::Quick);
}

#[test]
fn page_turn_settings_live_under_navigation_and_old_profiles_keep_the_slide() {
    use crate::app::preferences::{Effect, Preferences, EFFECTS};
    let mut n = App::co2();
    let tap = |n: &mut App, x, y| drag(n, (x, y), (x, y));
    n.navigation.page = Page::Menu;
    tap(&mut n, 535., 170.);
    assert_eq!(n.navigation.page, Page::Navigation);
    tap(&mut n, 600., 160.);
    assert!(n.screen.prefs.wrap);
    for (i, effect) in EFFECTS.into_iter().enumerate() {
        tap(&mut n, 300., 360. + 100. * i as f32);
        assert_eq!(n.screen.prefs.effect, effect);
    }
    tap(&mut n, 60., 60.);
    assert_eq!(n.navigation.page, Page::Menu);
    let stored = serde_json::to_value(n.screen.prefs).unwrap();
    assert_eq!(stored["effect"], "parallax");
    assert_eq!(
        serde_json::from_value::<Preferences>(stored).unwrap(),
        n.screen.prefs
    );
    let mut removed = serde_json::to_value(Preferences::default()).unwrap();
    removed["effect"] = "fade".into();
    let removed: Preferences = serde_json::from_value(removed).unwrap();
    assert_eq!(removed.effect, Effect::Slide);
    let mut old = serde_json::to_value(Preferences::default()).unwrap();
    let object = old.as_object_mut().unwrap();
    object.remove("wrap");
    object.remove("effect");
    let old: Preferences = serde_json::from_value(old).unwrap();
    assert_eq!((old.wrap, old.effect), (false, Effect::Slide));
}

#[test]
fn battery_percent_switch_lives_under_screen() {
    let mut n = App::co2();
    n.navigation.page = Page::Screen;
    assert!(!n.screen.prefs.percent);
    let automatic = n.screen.prefs.automatic;
    at(&mut n, 100, Pointer::Down(point(600., 560.)));
    at(&mut n, 150, Pointer::Up(point(600., 560.)));
    assert!(n.screen.prefs.percent);
    n.tick_ui(Duration::from_millis(206));
    assert!((n.navigation.motion.switch(560., true) - 0.5).abs() < 0.01);
    assert_eq!(
        n.navigation.motion.switch(160., automatic),
        f32::from(automatic)
    );
    assert_eq!(n.navigation.page, Page::Screen);
}

#[test]
fn every_back_button_slides_backwards() {
    use crate::{datetime, location, offset, settings::weather, units};
    let pages = [
        Page::Screen,
        Page::Navigation,
        Page::Saver,
        Page::SaverTimer,
        Page::SaverStyle,
        Page::AutoOff,
        Page::OffTimer(true),
        Page::Night,
        Page::Pm25,
        Page::Pm25Interval,
        Page::Pm25Window,
        Page::Pm25Time(true),
        Page::Language,
        Page::About,
        Page::Update,
        Page::Web,
        Page::PrivateCloud,
        Page::MqttInfo,
        Page::History,
        Page::TvocHelp,
        Page::Forecast,
        Page::DateTime(datetime::View::Main),
        Page::DateTime(datetime::View::Zone),
        Page::Location(location::View::Main),
        Page::Location(location::View::List),
        Page::Location(location::View::Search),
        Page::Weather(weather::View::Main),
        Page::Units(units::View::Main),
        Page::Units(units::View::Standard),
        Page::Offset(offset::View::Sensors),
        Page::Offset(offset::View::Visible),
        Page::Offset(offset::View::Main),
        Page::Offset(offset::View::Reset),
        Page::Location(location::View::Results),
        Page::Weather(weather::View::Kind),
        Page::Units(units::View::HistoryStandard),
        Page::Units(units::View::Temperature),
        Page::Units(units::View::Tvoc),
        Page::Offset(offset::View::Edit),
        Page::DateTime(datetime::View::Review),
        Page::NightTime(true),
        Page::Legend,
        Page::Diagnostics(crate::about::Diagnostic::Overview),
        Page::Diagnostics(crate::about::Diagnostic::Screen),
        Page::Wifi(crate::wifi::View::List),
        Page::Wifi(crate::wifi::View::Security),
        Page::Broker(crate::mqtt_settings::View::Main),
        Page::Broker(crate::mqtt_settings::View::Format),
        Page::Broker(crate::mqtt_settings::View::Auth),
    ];
    let mut wrong = Vec::new();
    for (i, page) in pages.into_iter().enumerate() {
        let mut n = App::co2();
        n.navigation.page = page;
        let t = Duration::from_secs(10 + i as u64);
        let p = point(60., 60.);
        n.input_at(Pointer::Down(p.into()), t);
        n.input_at(Pointer::Up(p.into()), t + Duration::from_millis(50));
        let back = n.navigation.motion.transition().map(|(_, _, back)| back);
        if n.navigation.page == page || back != Some(true) {
            wrong.push(format!("{page:?} -> {:?} back={back:?}", n.navigation.page));
        }
        if !page.keyboard() && page != Page::Diagnostics(Diagnostic::Screen) {
            let mut swipe = App::co2();
            swipe.navigation.page = page;
            swipe.input_at(Pointer::Down(point(180., 60.)), t);
            swipe.input_at(Pointer::Up(point(400., 60.)), t + Duration::from_millis(50));
            assert_eq!(swipe.navigation.page, n.navigation.page, "{page:?}");
            assert_eq!(
                swipe
                    .navigation
                    .motion
                    .transition()
                    .map(|(_, _, back)| back),
                back,
                "{page:?}"
            );
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_large_card_is_kept_in_the_profile() {
    use crate::app::preferences::Preferences;
    let mut n = App::co2();
    let (offset, x, y) = crate::app::grid::CARDS[0];
    drag(&mut n, (x + 100., y + 50.), (x + 100., y + 50.));
    assert_eq!(n.navigation.selected, (2 + offset) % 5);
    assert_eq!(n.screen.prefs.card, n.navigation.selected);
    let stored = serde_json::to_value(n.screen.prefs).unwrap();
    assert_eq!(
        serde_json::from_value::<Preferences>(stored).unwrap().card,
        n.navigation.selected
    );
    let mut old = serde_json::to_value(Preferences::default()).unwrap();
    old.as_object_mut().unwrap().remove("card");
    assert_eq!(serde_json::from_value::<Preferences>(old).unwrap().card, 2);
    let mut broken = n.screen.prefs;
    broken.card = 5;
    assert!(!broken.valid());
}

fn tap_page(n: &mut App, x: f32, y: f32, expected: Page, back: bool) {
    let old = n.navigation.page;
    let now = n.navigation.motion.now + Duration::from_secs(1);
    n.input_at(Pointer::Down(point(x, y)), now);
    n.input_at(Pointer::Up(point(x, y)), now + Duration::from_millis(40));
    assert_eq!(n.navigation.page, expected, "from {old:?}");
    assert_eq!(
        n.navigation.motion.transition().map(|t| t.2),
        Some(back),
        "{old:?} -> {expected:?}"
    );
}

#[test]
fn closing_a_confirmation_reverses_the_slide_for_either_button() {
    use crate::{
        mqtt_settings,
        offset::{self, View::*},
        reset,
    };
    for (parent, dialog) in [(ResetCo2, Co2Confirm), (ResetTvoc, TvocConfirm)] {
        for x in [195., 525.] {
            let mut n = App::co2();
            n.editors.offset.co2 = offset::calibration::Service::parse(&serde_json::json!({
                "co2_service":{"phase":"idle","abc_hours":180}
            }));
            n.editors.offset.tvoc = Some(0);
            n.navigation.page = Page::Offset(parent);
            tap_page(&mut n, 360., 660., Page::Offset(dialog), false);
            tap_page(&mut n, x, 660., Page::Offset(parent), true);
        }
    }
    let mut n = App::co2();
    n.navigation.page = Page::Reset(reset::View::Main);
    tap_page(&mut n, 525., 660., Page::Reset(reset::View::Confirm), false);
    tap_page(&mut n, 195., 660., Page::Reset(reset::View::Main), true);
    tap_page(&mut n, 195., 660., Page::Menu, true);
    n.navigation.page = Page::Broker(mqtt_settings::View::Confirm);
    tap_page(
        &mut n,
        195.,
        660.,
        Page::Broker(mqtt_settings::View::Main),
        true,
    );
}

#[test]
fn wifi_dialogs_return_to_their_opener_after_taps_and_replies() {
    use crate::wifi::{Command, Event, Failure, Network, Security, View::*};
    let mut n = App::co2();
    n.open_wifi();
    assert!(matches!(
        n.connectivity.wifi.take_request(),
        Some(Command::Scan)
    ));
    n.wifi_reply(Event::Networks(vec![
        Network {
            ssid: "Unsupported".into(),
            security: Security::Unsupported,
            ..Default::default()
        },
        Network {
            ssid: "Saved".into(),
            saved: true,
            ..Default::default()
        },
    ]));
    tap_page(&mut n, 200., 160., Page::Wifi(Error), false);
    tap_page(&mut n, 360., 660., Page::Wifi(List), true);
    let at = n.navigation.motion.now + Duration::from_secs(1);
    n.input_at(Pointer::Down(point(200., 260.)), at);
    n.input_at(Pointer::Up(point(200., 260.)), at);
    assert!(matches!(
        n.connectivity.wifi.take_request(),
        Some(Command::Saved { .. })
    ));
    n.wifi_reply(Event::Error(Failure::Timeout));
    assert_eq!(n.navigation.page, Page::Wifi(Error));
    assert!(n.navigation.motion.transition().is_some_and(|t| !t.2));
    tap_page(&mut n, 195., 660., Page::Wifi(Confirm), false);
    tap_page(&mut n, 195., 660., Page::Wifi(Error), true);
    tap_page(&mut n, 195., 660., Page::Wifi(Confirm), false);
    let at = n.navigation.motion.now + Duration::from_secs(1);
    n.input_at(Pointer::Down(point(525., 660.)), at);
    n.input_at(Pointer::Up(point(525., 660.)), at);
    assert!(matches!(
        n.connectivity.wifi.take_request(),
        Some(Command::Forget { .. })
    ));
    n.wifi_reply(Event::Forgotten);
    assert_eq!(n.navigation.page, Page::Wifi(List));
    assert!(n.navigation.motion.transition().is_some_and(|t| t.2));
}

#[test]
fn selecting_a_value_returns_but_opening_another_setting_advances() {
    use crate::location;
    let mut n = App::co2();
    n.navigation.page = Page::Screen;
    tap_page(&mut n, 180., 360., Page::Saver, false);
    tap_page(&mut n, 180., 160., Page::SaverTimer, false);
    tap_page(&mut n, 60., 60., Page::Saver, true);
    tap_page(&mut n, 60., 60., Page::Screen, true);
    n.navigation.page = Page::Location(location::View::Main);
    tap_page(
        &mut n,
        180.,
        160.,
        Page::Location(location::View::List),
        false,
    );
    tap_page(
        &mut n,
        180.,
        260.,
        Page::Location(location::View::Main),
        true,
    );
    n.navigation.page = Page::Night;
    n.screen.prefs.night = true;
    tap_page(&mut n, 180., 260., Page::NightTime(true), false);
    tap_page(&mut n, 660., 60., Page::Night, true);
}

#[test]
fn second_finger_cannot_zoom_a_chart_during_saver_dismissal() {
    let mut nav = App::co2();
    nav.navigation.page = Page::History;
    nav.screen.mode = Mode::Saver;
    let center = point(360., 420.);
    at(&mut nav, 100, Pointer::Down(center));
    assert!(!nav.begin_pinch(center, 100., Duration::from_millis(150)));
    nav.screen.visible_frame(Duration::from_millis(420));
    assert!(nav.begin_pinch(center, 100., Duration::from_millis(450)));
}

#[test]
fn reversing_night_rows_mid_animation_preserves_knob_position_and_restores_the_list() {
    let mut app = App::co2();
    app.navigation.page = Page::Night;
    app.screen.prefs.night = false;
    let tap = |app: &mut App, ms| {
        for down in [true, false] {
            at(app, ms, Pointer::button(600., 160., down));
        }
    };
    tap(&mut app, 100);
    assert!(app.screen.prefs.night);
    app.tick_ui(Duration::from_millis(156));
    let motion = &app.navigation.motion;
    let halfway = motion.switch(160., true);
    assert!((halfway - 0.5).abs() < 0.01);
    assert!(motion.rows().moving(motion.now));
    tap(&mut app, 156);
    assert!(!app.screen.prefs.night);
    assert_eq!(app.navigation.motion.switch(160., false), halfway);
    app.tick_ui(Duration::from_secs(1));
    let motion = &app.navigation.motion;
    assert!(!motion.rows().moving(motion.now));
    assert_eq!(motion.switch(160., false), 0.);
    tap(&mut app, 1100);
    app.tick_ui(Duration::from_secs(2));
    assert!(app.screen.prefs.night);
    assert_eq!(app.navigation.motion.switch(160., true), 1.);
}

#[test]
fn settings_shortcut_returns_to_menu_then_home_and_clears_nested_navigation() {
    use crate::{datetime, location, screen::options::View, settings::weather};
    for page in [
        Page::Screen,
        Page::SaverOptions(View::FullClock),
        Page::Offset(crate::offset::View::Sensors),
        Page::DateTime(datetime::View::Main),
        Page::DateTime(datetime::View::Zone),
        Page::Location(location::View::List),
        Page::Weather(weather::View::Kind),
        Page::Diagnostics(Diagnostic::Overview),
        Page::About,
    ] {
        let mut app = App::co2();
        app.navigation.page = Page::Menu;
        app.navigation.scroll = 125.;
        app.go_to(page);
        assert_eq!(app.settings_shortcut(), Some(Page::Menu), "{page:?}");
        let selected = app.navigation.selected;
        tap_page(&mut app, 660., 60., Page::Menu, true);
        assert_eq!(app.navigation.scroll, 0.);
        assert!(app.navigation.returns.is_empty());
        assert_eq!(app.settings_shortcut(), Some(Page::Sensors));
        tap_page(&mut app, 660., 60., Page::Sensors, true);
        assert_eq!(app.navigation.selected, selected);
    }
}

#[test]
fn settings_shortcut_does_not_claim_confirmation_or_dismiss_setup() {
    let mut app = App::co2();
    for page in [
        Page::DateTime(crate::datetime::View::Time),
        Page::NightTime(false),
        Page::Offset(crate::offset::View::Edit),
        Page::Broker(crate::mqtt_settings::View::Main),
        Page::Diagnostics(Diagnostic::Screen),
        Page::Diagnostics(Diagnostic::Processes),
        Page::Sensors,
    ] {
        app.navigation.page = page;
        assert!(app.settings_shortcut().is_none(), "{page:?}");
    }
    app.begin_guide();
    for down in [true, false] {
        app.input(Pointer::button(660., 60., down));
    }
    assert_eq!(app.navigation.page, Page::Language);
    assert!(app.guide_pending());
}

#[test]
fn settings_shortcut_requires_a_tap_inside_the_button() {
    let mut app = App::co2();
    app.navigation.page = Page::Saver;
    for event in [
        Pointer::Down(point(660., 60.)),
        Pointer::Move(point(620., 60.)),
        Pointer::Up(point(660., 60.)),
        Pointer::Down(point(660., 60.)),
        Pointer::Cancel,
        Pointer::Up(point(660., 60.)),
    ] {
        app.input(event);
    }
    assert_eq!(app.navigation.page, Page::Saver);
}
