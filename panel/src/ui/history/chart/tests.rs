use super::*;
use crate::input::geometry::point;
use serde_json::json;
#[test]
fn history_negotiates_sample_corrections_and_never_reapplies_them() {
    let mut ui = Preview::new().unwrap();
    let mut state = json!({"version":1,"now_ms":90000000,"sensors":{}});
    let mut data = json!({"window":"24h","now_ms":90000000,"end_ms":90000000,"simulated":false,"step_ms":900000,"sensors":{"co2":vec![600.;96]}});
    ui.app.observe(&state).unwrap();
    ui.app.open_history(Window::Day);
    ui.app.set_history(&data).unwrap();
    ui.app.screen.prefs.offsets.0[2].milli = 50_000;
    assert_eq!(ui.app.history_request(), Some(Window::Day));
    ui.app.set_history(&data).unwrap();
    assert_eq!(ui.app.visible_series().unwrap().bounds.unwrap().min, 650.);
    state["history_display"] = json!(true);
    ui.app.observe(&state).unwrap();
    assert!(ui.app.visible_series().is_none());
    assert_eq!(ui.app.history_path(Window::Day), "v1/history/display/24h");
    assert_eq!(ui.app.history_path(Window::Month), "v1/history/display/30d");
    assert!(ui.app.set_history(&data).is_err());
    data["offsets_applied"] = json!(true);
    ui.app.set_history(&data).unwrap();
    ui.app.screen.prefs.offsets.0[2].milli = -40_000;
    assert_eq!(ui.app.history_request(), None);
    assert_eq!(ui.app.visible_series().unwrap().bounds.unwrap().min, 600.);
    state["history_display"] = json!(false);
    ui.app.observe(&state).unwrap();
    assert_eq!(ui.app.history_request(), Some(Window::Day));
    ui.app.set_history(&data).unwrap();
    assert_eq!(ui.app.visible_series().unwrap().bounds.unwrap().min, 600.);
}

#[test]
fn quarter_rollover_preserves_visible_position_and_keeps_empty_slots() {
    let mut ui = Preview::new().unwrap();
    let state = |now| json!({"version":1,"now_ms":now,"sensors":{}});
    let data = |now| {
        json!({"window":"24h","now_ms":now,"end_ms":now,
            "simulated":false,"step_ms":900000,"sensors":{"co2":vec![Value::Null;96]}})
    };
    for (index, scroll) in [
        (88, Window::Day.max_scroll()),
        (35, 680.5),
        (0, 0.),
        (95, Window::Day.max_scroll()),
    ] {
        ui.app.clear_history();
        ui.app.open_history(Window::Day);
        ui.app.observe(&state(90_000_000)).unwrap();
        let mut first = data(90_000_000);
        first["sensors"]["co2"][95] = json!(750);
        ui.app.set_history(&first).unwrap();
        ui.app.navigation.scroll = scroll;
        ui.app.focus_slot(index);
        let x = Window::Day.center(index, ui.app.navigation.scroll);
        let stamp = ui.app.visible_series().unwrap().time(index);
        ui.app.observe(&state(90_900_000)).unwrap();
        let mut next = data(90_900_000);
        next["sensors"]["co2"][94] = json!(750);
        ui.app.set_history(&next).unwrap();
        let series = ui.app.visible_series().unwrap();
        assert_eq!(series.slots.len(), 96);
        assert_eq!(
            Window::Day.center(ui.app.history.cursor, ui.app.navigation.scroll),
            x
        );
        assert!(series.slots[ui.app.history.cursor].is_none());
        if index == 95 || index == 0 {
            assert_eq!(ui.app.history.cursor, index);
        } else {
            assert_eq!(series.time(ui.app.history.cursor), stamp);
        }
    }
}

#[test]
fn history_caches_per_quarter_and_preserves_selected_time() {
    let mut ui = Preview::new().unwrap();
    let mut state = json!({"version":1,"now_ms":90000000,"sensors":{}});
    ui.app.observe(&state).unwrap();
    ui.app.open_history(Window::Day);
    let mut data = json!({"window":"24h","now_ms":90000000,"end_ms":90000000,"simulated":false,"step_ms":900000,"sensors":{"co2":vec![Value::Null;96]}});
    data["sensors"]["co2"][82] = json!(1060);
    ui.app.set_history(&data).unwrap();
    assert_eq!(ui.app.history.cursor, 82);
    assert_eq!(ui.app.history_request(), None);
    state["now_ms"] = json!(90900000);
    ui.app.observe(&state).unwrap();
    assert_eq!(ui.app.history_request(), Some(Window::Day));
    data["now_ms"] = state["now_ms"].clone();
    data["end_ms"] = state["now_ms"].clone();
    data["sensors"]["co2"][81] = json!(1060);
    ui.app.set_history(&data).unwrap();
    assert_eq!(ui.app.history.cursor, 81);
    ui.app.open_history(Window::Month);
    assert_eq!(ui.app.history_request(), Some(Window::Month));
    ui.app.navigation.page = Page::Sensors;
    assert_eq!(ui.app.history_request(), None);
}
#[test]
fn month_matches_panel_dates_and_reloads_when_local_midnight_is_between_slots() {
    let mut ui = Preview::new().unwrap();
    let midnight = 20_000_i64 * 86_400_000 - 20_700_000;
    let mut state = json!({"version":1,"now_ms":midnight,"sensors":{}});
    ui.app.observe(&state).unwrap();
    ui.app.open_history(Window::Month);
    ui.app.screen.prefs.clock.offset_min = 345;
    assert_eq!(ui.app.history_path(Window::Month), "v1/history/30d");
    state["history_day_offset"] = json!(true);
    ui.app.observe(&state).unwrap();
    assert_eq!(ui.app.history_path(Window::Day), "v1/history/24h");
    assert_eq!(
        ui.app.history_path(Window::Month),
        "v1/history/30d?day_offset_s=20700"
    );
    let mut month = json!({"window":"30d","day_offset_s":20700,"now_ms":midnight,
            "end_ms":midnight,"simulated":false,"step_ms":86400000,
            "sensors":{"co2":vec![Value::Null;30]}});
    month["sensors"]["co2"][29] = json!({"min":510.,"max":638.});
    ui.app.set_history(&month).unwrap();
    let t = ui
        .app
        .visible_series()
        .unwrap()
        .label_time(29, &ui.app.screen.prefs, false);
    assert_eq!(t.to_hms(), (0, 0, 0));
    assert_eq!(ui.app.history_request(), None);
    ui.app.screen.prefs.clock.offset_min = -480;
    assert_eq!(ui.app.history_request(), Some(Window::Month));
    assert!(ui.app.set_history(&month).is_err());
    assert_eq!(
        ui.app.history_path(Window::Month),
        "v1/history/30d?day_offset_s=-28800"
    );
    // Correct the date by a day plus one minute. Only the minute changes the boundary.
    ui.app.screen.prefs.clock.offset_min = 345;
    ui.app.screen.prefs.clock.automatic = false;
    ui.app.screen.prefs.correction = 86460;
    assert_eq!(
        ui.app.history_path(Window::Month),
        "v1/history/30d?day_offset_s=20760"
    );
    state["now_ms"] = json!(midnight - 60001);
    ui.app.observe(&state).unwrap();
    month["day_offset_s"] = json!(20760);
    month["now_ms"] = state["now_ms"].clone();
    month["end_ms"] = json!(midnight - 60000 - 86400000);
    ui.app.set_history(&month).unwrap();
    assert_eq!(ui.app.history_request(), None);
    state["now_ms"] = json!(midnight - 60000);
    ui.app.observe(&state).unwrap();
    assert_eq!(ui.app.history_request(), Some(Window::Month));
    month["now_ms"] = state["now_ms"].clone();
    month["end_ms"] = state["now_ms"].clone();
    ui.app.set_history(&month).unwrap();
    let today = ui
        .app
        .visible_series()
        .unwrap()
        .label_time(29, &ui.app.screen.prefs, false);
    assert_eq!(today.date(), t.date().next_day().unwrap());
    assert_eq!(today.to_hms(), (0, 0, 0));
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
}

#[test]
fn explicit_month_offsets_reject_unexpected_echoes_and_bad_utc_boundaries() {
    let mut month = json!({"simulated":false,"now_ms":172800000,"window":"30d",
            "step_ms":86400000,"end_ms":115200000,"day_offset_s":-28800,
            "sensors":{"co2":vec![Value::Null;30]}});
    let parse = |v: &Value| Series::parse(v, Window::Month, 2, false);
    let s = parse(&month).unwrap();
    assert_eq!(s.time(29).day(), 2);
    for wrong in [
        json!(-86400),
        json!(86400),
        json!("-28800"),
        json!(null),
        json!(10800),
    ] {
        month["day_offset_s"] = wrong;
        assert!(parse(&month).is_err());
    }
}

#[test]
fn selected_calendar_day_survives_a_23_or_25_hour_midnight_rollover() {
    use time::{Date, Month};
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs.clock =
        crate::datetime::Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
    let state = |now| json!({"version":1,"now_ms":now,"sensors":{},"history_day_offset":true,"history_day_starts":true});
    let response = |starts: [i64; 31], now| {
        json!({"window":"30d","day_starts_s":starts,
            "now_ms":now,"end_ms":starts[29]*1000,"start_ms":starts[0]*1000,"step_ms":null,
            "simulated":false,"sensors":{"co2":vec![json!({"min":570.,"max":1046.});30]}})
    };
    for (month, day, hours) in [(Month::March, 29, 23), (Month::October, 25, 25)] {
        ui.app.clear_history();
        let noon = Date::from_calendar_date(2026, month, day)
            .unwrap()
            .with_hms(12, 0, 0)
            .unwrap()
            .assume_utc()
            .unix_timestamp();
        ui.app.observe(&state(noon * 1000)).unwrap();
        ui.app.open_history(Window::Month);
        let request = ui.app.history_path(Window::Month);
        ui.app.station.history_display = true;
        assert_eq!(
            ui.app.history_path(Window::Month),
            request.replace("/30d", "/display/30d")
        );
        ui.app.station.history_display = false;
        let starts: [i64; 31] = request
            .strip_prefix("v1/history/30d?day_starts_s=")
            .unwrap()
            .split(',')
            .map(|s| s.parse().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert_eq!(starts[30] - starts[29], hours * 3600);
        let data = response(starts, noon * 1000);
        ui.app.set_history(&data).unwrap();
        ui.app.navigation.scroll = Window::Month.center(18, 0.) - 360.;
        ui.app.focus_slot(18);
        let selected = ui.app.visible_series().unwrap().time(18);
        assert_eq!(ui.app.history_request(), None);
        let next = starts[30] * 1000;
        ui.app.observe(&state(next)).unwrap();
        assert_eq!(ui.app.history_request(), Some(Window::Month));
        assert!(ui.app.set_history(&data).is_err());
        let tomorrow = ui.app.archive_query().day_starts(Window::Month).unwrap();
        let mut wrong = tomorrow;
        wrong[16] += 60;
        assert!(ui.app.set_history(&response(wrong, next)).is_err());
        ui.app.set_history(&response(tomorrow, next)).unwrap();
        assert_eq!(ui.app.history.cursor, 17);
        assert_eq!(
            Window::Month.center(ui.app.history.cursor, ui.app.navigation.scroll),
            360.
        );
        assert_eq!(
            ui.app.visible_series().unwrap().time(ui.app.history.cursor),
            selected
        );
        assert_eq!(ui.app.history_request(), None);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels).unwrap();
    }
}

#[test]
fn half_unit_offset_matches_integer_reference_on_card_legend_and_both_charts() {
    fn panel(raw: u32, milli: i32) -> Preview {
        let mut ui = Preview::new().unwrap();
        ui.app.screen.prefs.offsets.0[2].milli = milli;
        ui.app
            .observe(
                &json!({"version":1,"now_ms":90000000,"history_display":true,
                "sensors":{"co2":{"status":"collecting","value":raw}}}),
            )
            .unwrap();
        ui
    }
    let mut corrected = panel(800, 500);
    let mut reference = panel(801, 0);
    let mut left = vec![[0; 4]; SIDE * SIDE];
    let mut right = left.clone();
    for page in [Page::Sensors, Page::Legend] {
        corrected.app.navigation.page = page;
        reference.app.navigation.page = page;
        corrected.render(&mut left).unwrap();
        reference.render(&mut right).unwrap();
        assert!(left == right, "{page:?}");
        assert_eq!(corrected.app.station.values[2].display, "801");
        assert_eq!(corrected.app.station.values[2].value, Some(800.5));
        assert_eq!(corrected.app.station.originals[2], Some(800.));
    }
    for window in [Window::Day, Window::Month] {
        for (ui, value) in [(&mut corrected, 800.5), (&mut reference, 801.)] {
            ui.app.open_history(window);
            let mut column = vec![Value::Null; window.count()];
            let (end, point) = match window {
                Window::Day => (90_000_000, json!(value)),
                Window::Month => (75_600_000, json!({"min":value,"max":value})),
            };
            column[window.count() - 1] = point;
            ui.app
                .set_history(&json!({"window":window.name(),"now_ms":90000000,
                    "end_ms":end,"step_ms":window.step(),"offsets_applied":true,
                    "simulated":false,"sensors":{"co2":column}}))
                .unwrap();
            assert_eq!(ui.app.visible_series().unwrap().bounds.unwrap().min, value);
        }
        corrected.render(&mut left).unwrap();
        reference.render(&mut right).unwrap();
        assert!(left == right, "{window:?}");
    }
}

#[test]
fn live_and_selected_bar_use_same_grade_and_disabled_is_grey() {
    let mut ui = Preview::new().unwrap();
    ui.app.observe(&json!({"version":1,"now_ms":90000000,"sensors":{"co2":{"status":"collecting","value":1055},"pm25":{"status":"disabled","value":90}}})).unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    assert_eq!(&pixels[397 * SIDE + 300][..3], &[0, 214, 255]);
    assert_eq!(&pixels[684 * SIDE + 500][..3], &[121, 105, 102]);
    ui.app.open_history(Window::Day);
    let mut data = json!({"window":"24h","now_ms":90000000,"end_ms":90000000,"simulated":false,"step_ms":900000,"sensors":{"co2":vec![Value::Null;96]}});
    data["sensors"]["co2"][95] = json!(1055);
    ui.app.set_history(&data).unwrap();
    ui.render(&mut pixels).unwrap();
    let x = ui.app.history.window.center(95, ui.app.navigation.scroll) as usize;
    assert_eq!(&pixels[400 * SIDE + x][..3], &[0, 214, 255]);
    assert_eq!(
        &pixels[400 * SIDE + x - 26][..3],
        &crate::ui::PANEL_BACKGROUND[..3]
    );
}
#[test]
fn sparse_history_keeps_both_empty_ends_scrollable_and_selectable() {
    use crate::touch::Pointer;
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let now = 30_i64 * 86_400_000;
    ui.app
        .observe(&json!({"version":1,"simulated":true,"now_ms":now,"sensors":{}}))
        .unwrap();
    for win in [Window::Day, Window::Month] {
        ui.app.open_history(win);
        let mut slots = vec![Value::Null; win.count()];
        slots[win.count() / 2] = match win {
            Window::Day => json!(800),
            Window::Month => json!({"min":700,"max":800}),
        };
        ui.app
            .set_history(&json!({"window":win.name(),"now_ms":now,"end_ms":now,
                "simulated":true,"step_ms":win.step(),"sensors":{"co2":slots}}))
            .unwrap();
        ui.render(&mut pixels).unwrap();
        let header = pixels[..100 * SIDE].to_owned();
        let footer = pixels[620 * SIDE..].to_owned();
        for (from, to, edge, slot) in [
            (40., 680., 0., 0),
            (680., 40., win.max_scroll(), win.count() - 1),
        ] {
            for _ in 0..5 {
                ui.app.input(Pointer::Down(point(from, 407.)));
                ui.app.input(Pointer::Move(point(to, 407.)));
                ui.app.input(Pointer::Up(point(to, 407.)));
            }
            assert_eq!(ui.app.navigation.scroll, edge);
            let x = win.center(slot, edge);
            ui.app.input(Pointer::Down(point(x, 511.)));
            ui.app.input(Pointer::Up(point(x, 511.)));
            assert_eq!(ui.app.history.cursor, slot);
            ui.render(&mut pixels).unwrap();
            assert_eq!(pixels[511 * SIDE + x as usize], [255; 4]);
            assert_eq!(
                pixels[511 * SIDE + win.center(slot.abs_diff(1), edge) as usize],
                [102, 88, 86, 255]
            );
            assert!(pixels[..100 * SIDE] == header);
            assert!(pixels[620 * SIDE..] == footer);
        }
        ui.app.clear_history();
        ui.render(&mut pixels).unwrap();
        assert!(pixels[500 * SIDE..522 * SIDE]
            .iter()
            .all(|p| *p == crate::ui::PANEL_BACKGROUND));
    }
}

#[test]
fn history_layer_tracks_metric_language_and_switch_animation() {
    use crate::locale::Locale;
    use std::time::Duration;
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.app.open_history(Window::Day);
    ui.render(&mut pixels).unwrap();
    let day = pixels.clone();
    ui.app.navigation.selected = 0;
    ui.render(&mut pixels).unwrap();
    assert!(pixels[..100 * SIDE] != day[..100 * SIDE]);
    let pm = pixels.clone();
    ui.app.screen.prefs.locale = Locale::Ru;
    ui.render(&mut pixels).unwrap();
    assert!(pixels[..100 * SIDE] != pm[..100 * SIDE]);
    assert!(pixels[620 * SIDE..] != pm[620 * SIDE..]);
    let day = pixels[650 * SIDE + 65];
    ui.app
        .navigation
        .motion
        .select_segment(Segments::History, true);
    ui.app.open_history(Window::Month);
    ui.app.tick_ui(Duration::from_millis(70));
    ui.render(&mut pixels).unwrap();
    assert!(!ui.egui.use_history_controls(&ui.app));
    assert_eq!(pixels[650 * SIDE + 350], day);
    // The cached header and the composed switch match a frame drawn from
    // scratch. Labels change colour where the selection covers them.
    assert!(ui.egui.history_header(&ui.app).is_some());
    ui.egui.layer = None;
    ui.egui.previous_layer = None;
    let mut fresh = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut fresh).unwrap();
    let switch = 620 * SIDE..700 * SIDE;
    assert!(fresh[..switch.start] == pixels[..switch.start]);
    assert!(fresh[switch.end..] == pixels[switch.end..]);
    for y in [628, 640, 690] {
        let blue = |px: &[crate::Pixel]| {
            let row = &px[y * SIDE..(y + 1) * SIDE];
            let first = row.iter().position(|p| p[0] > 150).unwrap();
            let last = row.iter().rposition(|p| p[0] > 150).unwrap();
            (first, last)
        };
        let (a, b) = (blue(&fresh), blue(&pixels));
        assert!(
            a.0.abs_diff(b.0) <= 1 && a.1.abs_diff(b.1) <= 1,
            "{y}: {a:?} {b:?}"
        );
    }
    ui.app.tick_ui(Duration::from_millis(250));
    ui.render(&mut pixels).unwrap();
    assert!(ui.egui.use_history_controls(&ui.app));
    assert_ne!(pixels[650 * SIDE + 350], day);
    assert_eq!(pixels[650 * SIDE + 650], day);
}

#[test]
fn full_and_flat_months_render_on_both_ends() {
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.app
        .observe(&json!({"version":1,"now_ms":90000000,"sensors":{}}))
        .unwrap();
    ui.app.open_history(Window::Month);
    for (min, max) in [(800, 800), (800, 2150)] {
        let data = json!({"window":"30d","now_ms":90000000,"end_ms":75600000,"simulated":false,"step_ms":86400000,"sensors":{"co2":vec![json!({"min":min,"max":max});30]}});
        ui.app.set_history(&data).unwrap();
        for n in [0, 15, 29] {
            ui.app.focus_slot(n);
            ui.render(&mut pixels).unwrap();
            let x = ui.app.history.window.center(n, ui.app.navigation.scroll) as usize;
            let top = if min == max { [0, 228, 0] } else { [0, 0, 255] };
            assert_eq!(pixels[333 * SIDE + x][..3], top);
            let y = if min == max { 337 } else { 513 };
            assert_eq!(&pixels[y * SIDE + x][..3], &[0, 228, 0]);
        }
    }
}

#[test]
fn monthly_taps_move_only_the_outline_and_keep_seven_days_in_view() {
    use crate::touch::Pointer;
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let now = 30 * 86_400_000_i64;
    ui.app
        .observe(&json!({"version":1,"simulated":true,"now_ms":now,"sensors":{}}))
        .unwrap();
    ui.app.open_history(Window::Month);
    ui.app
        .set_history(&json!({
            "window":"30d", "now_ms":now, "end_ms":now, "step_ms":86400000, "simulated":true,
            "sensors":{"co2":vec![json!({"min":460,"max":1269});30]},
            "band_counts":{"co2":vec![[7,29,0,0,0,0,0];30]}
        }))
        .unwrap();
    for cursor in [29, 26, 23] {
        let x = 84. + 92. * (cursor - 23) as f32;
        ui.app.input(Pointer::Down(point(x, 415.)));
        ui.app.input(Pointer::Up(point(x, 415.)));
        assert_eq!(ui.app.history.cursor, cursor);
        ui.render(&mut pixels).unwrap();
        for day in 23..30 {
            let x = 84 + 92 * (day - 23);
            assert_eq!(pixels[375 * SIDE + x], [0, 214, 255, 255]);
            assert_eq!(pixels[480 * SIDE + x], PANEL_BACKGROUND);
            assert_eq!(pixels[505 * SIDE + x], [0, 228, 0, 255]);
            assert_eq!(pixels[415 * SIDE + x + 18] == [255; 4], day == cursor);
        }
    }
}

#[test]
fn pinch_renders_every_slot_at_fit_and_selected_capsule_at_max_zoom() {
    use std::time::Duration;
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let now = 30 * 86_400_000_i64;
    ui.app
        .observe(&json!({"version":1,"simulated":true,"now_ms":now,"sensors":{}}))
        .unwrap();
    for w in [Window::Day, Window::Month] {
        ui.app.open_history(w);
        let column = match w {
            Window::Day => json!(vec![500; 96]),
            Window::Month => json!(vec![json!({"min":460,"max":1269}); 30]),
        };
        ui.app
            .set_history(&json!({
                "window":w.name(), "now_ms":now, "end_ms":now, "step_ms":w.step(), "simulated":true,
                "sensors":{"co2":column}, "band_counts":{"co2":vec![[7,29,0,0,0,0,0];30]}
            }))
            .unwrap();
        for factor in [0.1, 25.] {
            assert!(ui
                .app
                .begin_pinch(pos2(360., 410.).into(), 1., Duration::ZERO));
            assert!(ui.app.pinch_to(360., factor, Duration::ZERO));
            ui.app.end_pinch();
            let layout = ui.app.history.layout();
            ui.app.focus_slot(w.count() / 2);
            ui.render(&mut pixels).unwrap();
            let row = &pixels[370 * SIDE..371 * SIDE];
            let mut visible = 0;
            for i in 0..w.count() {
                let x = layout.center(i, ui.app.visual_scroll()).round();
                if (0.0..720.).contains(&x) {
                    visible += 1;
                    assert_ne!(row[x as usize], PANEL_BACKGROUND);
                }
            }
            assert_eq!(visible == w.count(), factor < 1.);
            assert_eq!(
                row.iter().filter(|&&px| px == [255; 4]).count(),
                match w {
                    Window::Day if factor < 1. => 2,
                    _ => 4,
                }
            );
        }
    }
}
