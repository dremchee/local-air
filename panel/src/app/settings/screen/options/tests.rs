use super::*;
use crate::touch::Pointer;

fn tap(app: &mut App, x: f32, y: f32) {
    for down in [true, false] {
        app.input(Pointer::button(x, y, down));
    }
}

#[test]
fn settings_follow_the_selected_style_and_are_absent_for_plain_flip() {
    let mut app = App::default();
    app.navigation.page = Page::Saver;
    app.screen.prefs.select_saver(1);
    for (y, kind, view) in [
        (160., EYES, View::Eyes),
        (260., 0, View::Analog),
        (360., 2, View::Flip),
    ] {
        tap(&mut app, 648., 260.);
        assert_eq!(app.navigation.page, Page::SaverStyle);
        tap(&mut app, 648., y);
        assert_eq!(app.screen.prefs.saver_kind(), kind);
        tap(&mut app, 60., 60.);
        assert_eq!(app.navigation.page, Page::Saver);
        tap(&mut app, 180., 360.);
        assert_eq!(app.navigation.page, Page::SaverOptions(view));
        assert_eq!(app.screen.prefs.saver_kind(), kind);
        if view == View::Eyes {
            tap(&mut app, 610., 260.);
            assert!(!app.screen.prefs.saver_options.weather);
            tap(&mut app, 180., 360.);
            assert_eq!(app.navigation.page, Page::SaverOptions(View::Reading));
            tap(&mut app, 180., 660.);
            assert_eq!(app.screen.prefs.saver_options.reading, None);
            tap(&mut app, 60., 60.);
            assert_eq!(app.navigation.page, Page::SaverOptions(view));
        } else {
            tap(&mut app, 600., 160.);
            let options = app.screen.prefs.saver_options;
            assert!(options.analog.hide_weather);
            assert_eq!(options.flip.hide_weather, view == View::Flip);
        }
        tap(&mut app, 60., 60.);
        assert_eq!(app.navigation.page, Page::Saver);
    }
    tap(&mut app, 180., 260.);
    tap(&mut app, 648., 460.);
    tap(&mut app, 60., 60.);
    tap(&mut app, 180., 360.);
    assert_eq!(app.screen.prefs.saver_kind(), 1);
    assert_eq!(app.navigation.page, Page::Saver);
}

#[test]
fn eyes_grid_choices_persist_and_sleep_is_reachable_by_scrolling() {
    use crate::input::geometry::point;
    let mut app = App::default();
    app.screen.prefs.select_saver(EYES);
    app.navigation.page = Page::SaverOptions(View::Eyes);
    tap(&mut app, 180., 460.);
    assert_eq!(app.navigation.page, Page::SaverOptions(View::Grid));
    for (index, size) in GridSize::ALL.into_iter().enumerate() {
        tap(&mut app, 180., 160. + index as f32 * settings::PITCH);
        let raw = serde_json::to_value(app.screen.prefs).unwrap();
        let prefs: Preferences = serde_json::from_value(raw).unwrap();
        assert_eq!(prefs.saver_options.grid, size);
    }
    tap(&mut app, 60., 60.);
    assert_eq!(app.navigation.page, Page::SaverOptions(View::Eyes));
    let at = std::time::Duration::from_millis;
    app.input_at(Pointer::button(360., 600., true), at(1000));
    app.input_at(Pointer::Move(point(360., 200.)), at(1300));
    app.input_at(Pointer::button(360., 200., false), at(1600));
    app.tick_ui(at(4000));
    assert_eq!(app.navigation.scroll, settings::PITCH);
    tap(&mut app, 180., 660.);
    assert_eq!(app.navigation.page, Page::SaverOptions(View::Sleep));
    tap(&mut app, 60., 60.);
    assert_eq!(app.navigation.scroll, settings::PITCH);
    tap(&mut app, 60., 60.);
    assert_eq!(app.navigation.scroll, 0.);
}

#[test]
fn existing_profiles_keep_a_permanent_header_and_custom_settings_round_trip() {
    let mut prefs = Preferences::default();
    let original = serde_json::to_value(prefs).unwrap();
    assert!(original.get("saver_options").is_none());
    prefs = serde_json::from_value(original).unwrap();
    assert_eq!(prefs.saver_options.clock, Clock::Always);
    assert_eq!(prefs.saver_options.grid, GridSize::Medium);
    assert!(prefs.saver_options.weather);
    assert_eq!(prefs.saver_options.reading, Some(air_offsets::CO2));
    prefs.saver_options.clock = Clock::Never;
    prefs.saver_options.reading = None;
    prefs.saver_options.weather = false;
    prefs.saver_options.analog.hidden[2] = true;
    prefs.saver_options.sleep = Sleep::Two;
    let saved = serde_json::to_value(prefs).unwrap();
    assert_eq!(serde_json::from_value::<Preferences>(saved).unwrap(), prefs);
    prefs.saver_options.reading = Some(SENSORS.len());
    assert!(!prefs.valid());
}

#[test]
fn switch_animation_follows_the_visible_state_of_each_face() {
    use std::time::Duration;
    for (view, y) in [
        (View::Eyes, 560.),
        (View::Eyes, 660.),
        (View::Flip, 160.),
        (View::Analog, 660.),
    ] {
        let mut app = App::default();
        app.navigation.page = Page::SaverOptions(view);
        for down in [true, false] {
            app.input_at(Pointer::button(610., y, down), Duration::from_secs(1));
        }
        app.tick_ui(Duration::from_millis(1056));
        assert!((app.navigation.motion.switch(y, false) - 0.5).abs() < 0.01);
    }
}

#[test]
fn saver_style_scrolls_to_addons_and_hides_builtin_controls() {
    use crate::input::geometry::point;
    use std::time::Duration;
    let mut app = App::default();
    app.screen.prefs.select_saver(0);
    for id in ["first", "second", "third"] {
        app.addons.entry(id).manifest = Some(air_addon::Manifest {
            name: id.into(),
            saver: true,
            ..Default::default()
        });
    }
    app.navigation.page = Page::Saver;
    tap(&mut app, 360., 260.);
    let at = Duration::from_millis;
    app.input_at(Pointer::button(360., 600., true), at(1000));
    app.input_at(Pointer::Move(point(360., 200.)), at(1300));
    app.input_at(Pointer::button(360., 200., false), at(1600));
    app.tick_ui(at(4000));
    assert_eq!(app.navigation.scroll, settings::PITCH);
    tap(&mut app, 360., 660.);
    assert_eq!(app.addon_saver().unwrap().saver_name(), Some("third"));
    tap(&mut app, 60., 60.);
    assert_eq!(app.navigation.scroll, 0.);
    let savers: Vec<_> = app.addons.savers().collect();
    let rows = crate::screen::pages::list(Page::Saver, &app.screen.prefs, &savers).unwrap();
    assert!(matches!(&rows.items[1].line, Line::Link { value, .. } if value == "third"));
    assert!(matches!(rows.items[2].line, Line::Blank));
    tap(&mut app, 360., 360.);
    assert_eq!(app.navigation.page, Page::Saver);
}

#[test]
fn date_follows_clock_visibility_and_survives_profile_reload() {
    let mut app = App::default();
    app.navigation.page = Page::SaverOptions(View::Clock);
    assert!(!app.screen.prefs.saver_options.date);
    for (sec, y, count) in [(1, 460., 6), (2, 360., 3), (3, 260., 4)] {
        let now = std::time::Duration::from_secs(sec);
        for down in [true, false] {
            app.input_at(Pointer::button(610., y, down), now);
        }
        assert!(app.screen.prefs.saver_options.date);
        assert_eq!(list(View::Clock, &app.screen.prefs).items.len(), count);
        if sec > 1 {
            assert!(app.navigation.motion.rows().moving(now));
        }
    }
    let saved = serde_json::to_value(app.screen.prefs).unwrap();
    let prefs: Preferences = serde_json::from_value(saved).unwrap();
    assert!(prefs.saver_options.date);
    assert_eq!(prefs.saver_options.clock, Clock::Wake);
}

#[test]
fn full_clock_timer_returns_to_clock_and_keeps_its_choice_when_hidden() {
    let mut app = App::default();
    let clock = Page::SaverOptions(View::Clock);
    app.navigation.page = clock;
    let visible = |app: &App| {
        list(View::Clock, &app.screen.prefs)
            .items
            .iter()
            .any(|row| row.action == Some(Action::Open(View::FullClock)))
    };
    assert!(visible(&app));
    assert_eq!(
        app.screen.prefs.saver_options.full_clock_delay.seconds(),
        Some(15)
    );
    tap(&mut app, 180., 560.);
    assert_eq!(app.navigation.page, Page::SaverOptions(View::FullClock));
    for (y, seconds) in [
        (160., Some(5)),
        (260., Some(15)),
        (360., Some(30)),
        (460., Some(60)),
        (560., None),
    ] {
        tap(&mut app, 180., y);
        let prefs = app.screen.prefs;
        let saved = serde_json::to_value(prefs).unwrap();
        let restored: Preferences = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.saver_options.full_clock_delay.seconds(), seconds);
        assert_eq!(restored.saver_options.clock, Clock::Always);
    }
    tap(&mut app, 60., 60.);
    assert_eq!(app.navigation.page, clock);
    assert!(visible(&app));
    for (y, enabled) in [(260., false), (360., false), (160., true)] {
        tap(&mut app, 180., y);
        assert_eq!(visible(&app), enabled);
    }
    assert_eq!(
        app.screen.prefs.saver_options.full_clock_delay,
        FullClockDelay::Never
    );
    app.screen.prefs.saver_options.sleep = Sleep::Never;
    assert!(!visible(&app));
}

#[test]
fn full_clock_hint_follows_the_link_and_reflects_the_selected_delay() {
    let mut prefs = Preferences::default();
    for (delay, key) in [
        (FullClockDelay::FifteenSeconds, Key::SaverAfterSleep),
        (FullClockDelay::Never, Key::SaverSmallClock),
    ] {
        prefs.saver_options.full_clock_delay = delay;
        let rows = list(View::Clock, &prefs).items;
        assert_eq!(rows[4].action, Some(Action::Open(View::FullClock)));
        assert_eq!(rows[5].action, None);
        assert!(
            matches!(&rows[5].line, Line::Paragraph { text, .. } if text == prefs.locale.text(key))
        );
    }
    prefs.saver_options.sleep = Sleep::Never;
    assert_eq!(list(View::Clock, &prefs).items.len(), 4);
    assert!(list(View::FullClock, &prefs)
        .items
        .iter()
        .all(|item| matches!(item.line, Line::Choice { .. })));
}
