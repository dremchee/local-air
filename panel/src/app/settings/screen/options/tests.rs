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
fn existing_profiles_keep_a_permanent_header_and_custom_settings_round_trip() {
    let mut prefs = Preferences::default();
    let original = serde_json::to_value(prefs).unwrap();
    assert!(original.get("saver_options").is_none());
    prefs = serde_json::from_value(original).unwrap();
    assert_eq!(prefs.saver_options.clock, Clock::Always);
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
        (View::Eyes, 460.),
        (View::Eyes, 560.),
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
