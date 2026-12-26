use super::*;
use crate::input::geometry::point;

#[test]
fn import_uses_sensor_ids_and_percentage_priority_only_in_sensors_section() {
    let p = crate::screen::Preferences::from_vendor(
        "[sensors]
percentage_offset_7=-10
value_offset_7=80
value_offset_4=-1.5
percentage_offset_4=20
value_offset_5=5
percentage_offset_5=0
percentage_offset_15=10
value_offset_10=-2
percentage_offset_10=101
value_offset_5=NaN
[other]
percentage_offset_15=-90",
    );
    assert!(p.valid());
    for (i, raw, expected) in [
        (0, 13., 11.),
        (1, 250., 275.),
        (2, 700., 630.),
        (3, 55., 60.),
        (4, 23.5, 22.),
    ] {
        assert_eq!(p.offsets.apply(i, raw), expected);
    }
}

#[test]
fn localized_humidity_hints_distinguish_points_and_percent() {
    let units = Units::default();
    let mut offsets = Offsets::default();
    offsets.0[3].milli = 1500;
    let mut editor = Editor::new(3, offsets.0[3], units);
    assert_eq!(offsets.describe(3, units, Locale::Ru), "+1.5 п. п.");
    assert_eq!(offsets.describe(3, units, Locale::De), "+1.5 Prozentpunkte");
    assert_eq!(editor.hint(Locale::En), "0 to 100 pp");
    editor.percent = true;
    assert_eq!(editor.hint(Locale::En), "0 to 100 %");
    for locale in Locale::ALL {
        assert!(!editor.hint(locale).contains('{'));
    }
}

fn tap(nav: &mut App, x: f32, y: f32) -> bool {
    nav.input(crate::touch::Pointer::Down(point(x, y)));
    nav.input(crate::touch::Pointer::Up(point(x, y)))
}

fn key(nav: &mut App, k: usize) {
    let center = key_area(k).center();
    assert!(tap(nav, center.x, center.y));
}

#[test]
fn corrections_are_exclusive_and_clamped_in_native_units() {
    let mut offsets = Offsets::default();
    for (sensor, milli, percent, input, expected) in [
        (0, -11_000, false, 3., 0.),
        (1, 100_000, false, 2150., 2187.),
        (2, -70_000, true, 550., 400.),
        (2, 50_000, true, 600., 900.),
        (2, 500_000, false, 9900., 9999.),
        (3, 10_000, false, 50., 60.),
        (3, 10_000, true, 50., 55.),
        (3, 100_000, true, 76., 100.),
        (4, -1500, false, 24., 22.5),
        (4, -50_000, false, 0., -20.),
    ] {
        offsets.0[sensor] = Adjustment { milli, percent };
        assert!(offsets.valid());
        assert_eq!(offsets.apply(sensor, input), expected);
        assert_eq!(offsets.apply(sensor, 99999.), 99999.);
        assert!(offsets.apply(sensor, f64::NAN).is_nan());
    }
    let json = serde_json::to_string(&offsets).unwrap();
    assert_eq!(serde_json::from_str::<Offsets>(&json).unwrap(), offsets);
}

#[test]
fn invalid_preferences_fail_closed() {
    for (i, milli, percent) in [
        (0, 1_000_000, false),
        (1, 100_001, true),
        (2, 100_001, true),
        (3, i32::MIN, false),
        (4, 1, true),
    ] {
        let mut offsets = Offsets::default();
        offsets.0[i] = Adjustment { milli, percent };
        assert!(!offsets.valid());
        assert_eq!(offsets.apply(i, 600.), 600.);
    }
}

#[test]
fn delta_conversion_has_no_fahrenheit_intercept_or_mg_floor() {
    let mut units = Units {
        fahrenheit: true,
        tvoc: VocUnit::MgM3,
        ..Units::default()
    };
    let none = Adjustment::default();
    let mut e = Editor::new(4, none, units);
    assert!(e.single());
    e.text = "1.8".into();
    e.negative = true;
    let temp = e.adjustment(none).unwrap();
    assert_eq!(temp.milli, -1000);
    assert_eq!(temp.magnitude(4, Units::default()), "1");
    e.text = "108.001".into();
    assert!(e.adjustment(none).is_none());
    assert_eq!(none.magnitude(TVOC, units), "0");
    e = Editor::new(
        TVOC,
        Adjustment {
            milli: 5000,
            percent: false,
        },
        units,
    );
    assert!(!e.percent);
    e.text = "1".into();
    let voc = e.adjustment(none).unwrap();
    assert_eq!(voc.milli, 218_770);
    e.text = "9.999".into();
    assert_eq!(e.adjustment(none).unwrap().milli, 2_187_000);
    e.text = "10".into();
    assert!(e.adjustment(none).is_none());
    units.tvoc = VocUnit::Ppm;
    e = Editor::new(1, voc, units);
    assert_eq!(e.text, "0.219");
    assert_eq!(e.adjustment(voc), Some(voc));
    e.text = "2.188".into();
    assert!(e.adjustment(voc).is_none());
}

#[test]
fn small_fixed_tvoc_offset_is_visible_and_can_be_cleared_by_typing_zero() {
    for tvoc in [VocUnit::Ppm, VocUnit::MgM3] {
        let mut nav = App::co2();
        nav.navigation.page = Page::Offset(View::Main);
        nav.screen.prefs.units.tvoc = tvoc;
        let old = Adjustment {
            milli: -75,
            percent: false,
        };
        nav.screen.prefs.offsets.0[TVOC] = old;
        let prefs = nav.screen.prefs;
        assert_eq!(
            prefs.offsets.describe(TVOC, prefs.units, Locale::En),
            "−0.075 ppb"
        );
        let row = settings::row(TVOC).center();
        assert!(tap(&mut nav, row.x, row.y));
        assert_eq!(nav.editors.offset.text, "0.075");
        assert_eq!(nav.editors.offset.unit(Locale::En), "ppb");
        assert_eq!(nav.editors.offset.hint(Locale::En), "0 to 2187 ppb");
        assert!(tap(&mut nav, 660., 60.));
        assert_eq!(nav.screen.prefs, prefs);
        assert!(tap(&mut nav, row.x, row.y));
        assert!(tap(&mut nav, 300., 260.));
        for _ in 0..4 {
            key(&mut nav, 11);
        }
        assert_eq!(nav.editors.offset.text, "0");
        assert!(tap(&mut nav, 60., 60.));
        assert_eq!(nav.screen.prefs, prefs);
        assert!(tap(&mut nav, 660., 60.));
        assert_eq!(nav.screen.prefs.offsets.0[TVOC], Adjustment::default());
        assert_eq!(nav.screen.prefs.units.tvoc, tvoc);
        assert!(tap(&mut nav, row.x, row.y));
        assert!(nav.editors.offset.percent);
    }
}

#[test]
fn legacy_tvoc_editor_keeps_its_unit_through_cancel_sign_and_profile_reload() {
    for (tvoc, milli, label, unit) in [
        (VocUnit::Ppb, 1, "0.001", "ppb"),
        (VocUnit::Ppm, 999, "0.999", "ppb"),
        (VocUnit::Ppm, 1000, "0.001", "ppm"),
        (VocUnit::MgM3, 218, "0.218", "ppb"),
        (VocUnit::MgM3, 219, "0.001", "mg/m³"),
    ] {
        let mut nav = App::co2();
        nav.navigation.page = Page::Offset(View::Main);
        nav.screen.prefs.units.tvoc = tvoc;
        nav.screen.prefs.offsets.0[TVOC].milli = milli;
        let initial = nav.screen.prefs;
        let row = settings::row(TVOC).center();
        assert!(tap(&mut nav, row.x, row.y));
        assert_eq!(nav.editors.offset.text, label);
        assert_eq!(nav.editors.offset.unit(Locale::En), unit);
        assert!(tap(&mut nav, 300., 260.));
        key(&mut nav, 11);
        assert_eq!(nav.editors.offset.unit(Locale::En), unit);
        assert!(tap(&mut nav, 60., 60.));
        assert!(tap(&mut nav, 60., 60.));
        assert_eq!(nav.screen.prefs, initial);
        assert!(tap(&mut nav, row.x, row.y));
        assert!(tap(&mut nav, 480., 160.));
        assert!(tap(&mut nav, 660., 60.));
        let stored = serde_json::to_vec(&nav.screen.prefs).unwrap();
        let saved: crate::screen::Preferences = serde_json::from_slice(&stored).unwrap();
        assert_eq!(saved.offsets.0[TVOC].milli, -milli);
        assert_eq!(saved.units.tvoc, tvoc);
        assert_eq!(
            saved.offsets.describe(TVOC, saved.units, Locale::En),
            format!("−{label} {unit}")
        );
    }
}

#[test]
fn tvoc_uses_percent_after_clearing_a_legacy_absolute_offset() {
    let mut nav = App::co2();
    nav.navigation.page = Page::Offset(View::Main);
    nav.screen.prefs.units.tvoc = VocUnit::Ppm;
    let old = Adjustment {
        milli: -20_000,
        percent: false,
    };
    nav.screen.prefs.offsets.0[TVOC] = old;
    let row = settings::row(TVOC).center();
    assert!(tap(&mut nav, row.x, row.y));
    assert_eq!(nav.editors.offset.text, "0.02");
    assert!(!nav.editors.offset.percent);
    assert!(tap(&mut nav, 660., 60.));
    assert_eq!(nav.screen.prefs.offsets.0[TVOC], old);
    assert!(tap(&mut nav, row.x, row.y));
    assert!(tap(&mut nav, 570., 60.));
    assert!(tap(&mut nav, row.x, row.y));
    assert!(nav.editors.offset.single() && nav.editors.offset.percent);
    assert_eq!(nav.editors.offset.unit(Locale::En), "%");
    assert!(tap(&mut nav, 480., 185.));
    assert!(tap(&mut nav, 480., 260.));
    for k in [0, 10, 0] {
        key(&mut nav, k);
    }
    assert!(tap(&mut nav, 60., 60.));
    assert!(nav.editors.offset.error);
    key(&mut nav, 11);
    assert!(tap(&mut nav, 60., 60.));
    assert!(tap(&mut nav, 660., 60.));
    assert_eq!(nav.screen.prefs.offsets.apply(TVOC, 250.), 225.);
    assert!(tap(&mut nav, row.x, row.y));
    assert!(nav.editors.offset.negative && nav.editors.offset.percent);
    assert_eq!(nav.editors.offset.text, "10");
}

#[test]
fn touch_during_slide_cannot_type_or_save_on_release() {
    use crate::touch::Pointer;
    let mut n = App::co2();
    n.navigation.page = Page::Offset(View::Main);
    let row = settings::row(2).center();
    assert!(tap(&mut n, row.x, row.y));
    let ms = Duration::from_millis;
    let touch = |n: &mut App, p, down, up| {
        n.input_at(Pointer::Down(p), ms(down));
        n.input_at(Pointer::Up(p), ms(up));
    };
    touch(&mut n, row.into(), 1, 15);
    assert_eq!(n.navigation.page, Page::Offset(View::Keyboard));
    let key = key_area(0).center();
    touch(&mut n, key.into(), 40, 350);
    assert_eq!(n.editors.offset.text, "0");
    touch(&mut n, key.into(), 351, 390);
    assert_eq!(n.editors.offset.text, "1");
    touch(&mut n, point(60., 60.), 410, 440);
    assert_eq!(n.navigation.page, Page::Offset(View::Edit));
    touch(&mut n, point(660., 60.), 455, 820);
    assert_eq!(n.navigation.page, Page::Offset(View::Edit));
    assert_eq!(n.screen.prefs.offsets, Offsets::default());
}

#[test]
fn numeric_keyboard_confirms_to_draft_then_saves_or_discards() {
    let mut nav = App::co2();
    nav.navigation.page = Page::Offset(View::Main);
    let co2 = settings::row(2).center();
    assert!(!tap(&mut nav, co2.x, settings::top(2) - settings::GAP / 2.));
    assert!(tap(&mut nav, co2.x, co2.y));
    assert!(tap(&mut nav, 480., 185.));
    assert!(tap(&mut nav, 480., 260.));
    assert!(tap(&mut nav, 480., 360.));
    for k in [0, 10, 0] {
        key(&mut nav, k)
    }
    assert_eq!(nav.editors.offset.text, "101");
    assert!(tap(&mut nav, 60., 60.));
    assert!(nav.editors.offset.error);
    assert_eq!(nav.navigation.page, Page::Offset(View::Keyboard));
    key(&mut nav, 11);
    assert!(!nav.editors.offset.error);
    assert!(tap(&mut nav, 60., 60.));
    assert_eq!(nav.navigation.page, Page::Offset(View::Edit));
    assert_eq!(nav.screen.prefs.offsets, Offsets::default());
    assert!(tap(&mut nav, 660., 60.));
    assert_eq!(nav.screen.prefs.offsets.apply(2, 700.), 630.);
    assert!(tap(&mut nav, co2.x, co2.y));
    assert!(tap(&mut nav, 160., 185.));
    assert!(tap(&mut nav, 60., 60.));
    assert_eq!(nav.screen.prefs.offsets.apply(2, 700.), 630.);
    assert!(tap(&mut nav, co2.x, co2.y));
    assert!(tap(&mut nav, 570., 60.));
    assert_eq!(nav.screen.prefs.offsets, Offsets::default());
}

#[test]
fn vertical_slide_and_invalid_hint_stop_requesting_frames() {
    let mut e = Editor::default();
    let t = Duration::from_secs(5);
    e.transition(t, true);
    assert_eq!(e.progress(t, true), 0.);
    assert_eq!(e.progress(t + Duration::from_millis(150), true), 0.875);
    assert!(e.tick(t + Duration::from_millis(300)));
    assert_eq!(e.progress(t + Duration::from_millis(300), true), 1.);
    assert!(!e.tick(t + Duration::from_millis(310)));
    e.transition(t, false);
    assert_eq!(e.progress(t + Duration::from_millis(150), false), 0.125);
    e.tick(t + Duration::from_millis(300));
    e.shake = Some(t);
    assert_eq!(e.shake(t), -9.);
    assert!(e.tick(t + Duration::from_millis(200)));
    assert!(!e.tick(t + Duration::from_millis(210)));
}

#[test]
fn reset_information_has_no_command_or_settings_side_effects() {
    let mut n = App::co2();
    let prefs = n.screen.prefs;
    n.navigation.page = Page::Offset(View::Reset);
    for (y, view) in [(160., View::ResetTvoc), (260., View::ResetCo2)] {
        assert!(tap(&mut n, 320., y));
        assert_eq!(n.navigation.page, Page::Offset(view));
        assert!(!tap(&mut n, 360., 660.));
        assert_eq!(n.navigation.page, Page::Offset(view));
        assert_eq!(n.screen.prefs, prefs);
        assert!(tap(&mut n, 60., 60.));
    }
}

#[test]
fn sensors_opens_all_four_sections_and_returns_to_the_menu() {
    let mut app = App::co2();
    app.navigation.page = Page::Menu;
    let group = Page::Offset(View::Sensors);
    let (scroll, at) = crate::nav::menu_tap(group).unwrap();
    app.navigation.scroll = scroll;
    assert!(tap(&mut app, at.x, at.y));
    for (row, page) in [
        Page::Offset(View::Visible),
        Page::Offset(View::Main),
        Page::Offset(View::Reset),
        Page::Pm25,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(app.navigation.page, group);
        assert!(tap(&mut app, 330., settings::row(row).center().y));
        assert_eq!(app.navigation.page, page);
        assert!(tap(&mut app, 60., 60.));
        assert_eq!(app.navigation.page, group);
    }
    assert!(tap(&mut app, 60., 60.));
    assert_eq!(
        (app.navigation.page, app.navigation.scroll),
        (Page::Menu, scroll)
    );
}

#[test]
fn hidden_cards_keep_one_reading_and_follow_the_saved_selection() {
    let mut app = App::co2();
    app.navigation.page = Page::Offset(View::Visible);
    let toggle = |app: &mut App, i| tap(app, 605., settings::row(i).center().y);
    for i in [2, 0, 1, 3] {
        assert!(toggle(&mut app, i));
        assert!(app.screen.prefs.valid());
        assert_eq!(app.screen.prefs.card, app.navigation.selected);
        assert!(!app.screen.prefs.hidden_cards[app.navigation.selected]);
    }
    assert!(!toggle(&mut app, 4));
    assert_eq!(app.navigation.selected, 4);
    let encoded = serde_json::to_value(app.screen.prefs).unwrap();
    let mut saved: crate::screen::Preferences = serde_json::from_value(encoded.clone()).unwrap();
    assert_eq!(saved.hidden_cards, [true, true, true, true, false]);
    saved.hidden_cards[4] = true;
    assert!(!saved.valid());
    let mut legacy = encoded;
    legacy.as_object_mut().unwrap().remove("hidden_cards");
    let old: crate::screen::Preferences = serde_json::from_value(legacy).unwrap();
    assert_eq!(old.visible_count(), 5);
    assert!(toggle(&mut app, 2));
    app.navigation.page = Page::Sensors;
    assert!(!tap(&mut app, 450., 550.));
    assert!(tap(&mut app, 120., 550.));
    assert_eq!(app.navigation.selected, 2);
    assert_eq!(app.screen.prefs.card, 2);
    let y = app.history_button_y();
    assert!(tap(&mut app, 650., y + 40.));
    assert_eq!(app.navigation.page, Page::History);
}

#[test]
fn every_home_layout_opens_only_the_visible_readings() {
    for bits in 1u32..32 {
        for selected in 0..SENSORS.len() {
            if bits & (1 << selected) == 0 {
                continue;
            }
            let mut app = App::co2();
            app.screen.prefs.hidden_cards = std::array::from_fn(|i| bits & (1 << i) == 0);
            let mut seen = 1 << selected;
            let prefs = app.screen.prefs;
            for (slot, (i, x, y)) in prefs.small_cards(selected).enumerate() {
                let cell = crate::app::grid::CARD_GRID.cell(slot);
                assert_eq!((x, y), (cell.min.x, cell.min.y + prefs.cards_shift()));
                app.navigation.selected = selected;
                assert_eq!(seen & (1 << i), 0);
                assert!(tap(&mut app, x + 150., y + 50.));
                assert_eq!(app.navigation.selected, i);
                seen |= 1 << i;
            }
            assert_eq!(seen, bits);
        }
    }
}
