use super::*;
use crate::touch::Pointer;
use serde_json::json;
use std::sync::mpsc;

const T: i64 = 90_000_000;
fn state(now: i64) -> Value {
    json!({"version":1,"now_ms":now,"sensors":{},"history_day_offset":true})
}
fn day(now: i64, slot: usize) -> Value {
    let mut data = json!({"window":"24h","now_ms":now,"end_ms":now,"step_ms":900000,
            "simulated":false,"sensors":{"co2":vec![Value::Null;96]}});
    data["sensors"]["co2"][slot] = json!(710);
    data
}
fn frame() -> Egui {
    let mut ui = Egui::new().unwrap();
    ui.app.observe(&state(T)).unwrap();
    ui.app.open_history(Window::Day);
    ui
}
fn unexpected(_: &str) -> Result<Value> {
    panic!("unexpected fetch")
}
fn done(loader: &Loader) {
    let until = Instant::now() + Duration::from_secs(3);
    while !loader.job.as_ref().unwrap().worker.is_finished() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn pending_quarter_is_retried_without_caching_a_temporary_gap() {
    let mut ui = frame();
    let mut loader = Loader::default();
    let now = Instant::now();
    let next = T + 900_000;
    ui.set_history(&day(T, 95)).unwrap();
    ui.app.observe(&state(next)).unwrap();
    loader.poll(&mut ui, now, move |_| {
        let mut response = day(next, 94);
        response["history_pending"] = json!(true);
        Ok(response)
    });
    done(&loader);
    loader.poll(&mut ui, now, unexpected);
    assert_eq!(ui.history_request(), Some(Window::Day));
    loader.poll(&mut ui, now + Duration::from_millis(100), unexpected);
    assert!(loader.job.is_none());
    assert!(ui.app.history.loading);
    loader.poll(&mut ui, now + Duration::from_secs(2), move |_| {
        Ok(day(next, 95))
    });
    done(&loader);
    loader.poll(&mut ui, now + Duration::from_secs(2), unexpected);
    assert_eq!(ui.history_request(), None);
    assert_eq!(ui.app.history.cursor, 95);
    assert!(!ui.app.history.loading);
}

#[test]
fn pending_month_retries_but_a_confirmed_gap_is_cached() {
    let mut ui = frame();
    ui.app.open_history(Window::Month);
    let mut loader = Loader::default();
    let now = Instant::now();
    let mut response = json!({"window":"30d","now_ms":T,"end_ms":75_600_000,
            "step_ms":86_400_000,"simulated":false,"sensors":{"co2":vec![Value::Null;30]}});
    let confirmed = response.clone();
    response["history_pending"] = json!(true);
    loader.poll(&mut ui, now, move |_| Ok(response));
    done(&loader);
    loader.poll(&mut ui, now, unexpected);
    assert_eq!(ui.history_request(), Some(Window::Month));
    let later = now + Duration::from_secs(2);
    loader.poll(&mut ui, later, move |_| Ok(confirmed));
    done(&loader);
    loader.poll(&mut ui, later, unexpected);
    assert_eq!(ui.history_request(), None);
    assert!(!ui.app.history.loading);
}

#[test]
fn tab_roundtrip_preserves_both_positions_and_refreshes_the_hidden_quarter() {
    let mut ui = frame();
    let tap = |ui: &mut Egui, x, y| {
        for down in [true, false] {
            ui.app.input(Pointer::button(x, y, down));
        }
    };
    ui.set_history(&day(T, 83)).unwrap();
    ui.app.navigation.scroll = 680.5;
    tap(&mut ui, 302., 415.);
    let selected = (ui.app.history.cursor, ui.app.navigation.scroll);
    assert_eq!(selected.0, 35); // Intentionally select a gap.
    tap(&mut ui, 525., 660.);
    assert_eq!(ui.history_request(), Some(Window::Month));
    ui.set_history(&json!({"window":"30d","now_ms":T,"end_ms":75_600_000,
            "step_ms":86_400_000,"simulated":false,"sensors":{"co2":vec![Value::Null;30]}}))
        .unwrap();
    ui.app.navigation.scroll = 1100.25;
    tap(&mut ui, 330., 415.);
    let monthly = (ui.app.history.cursor, ui.app.navigation.scroll);
    tap(&mut ui, 660., 60.);
    assert_eq!(ui.app.navigation.page, Page::Legend);
    tap(&mut ui, 60., 60.);
    tap(&mut ui, 180., 660.);
    assert_eq!((ui.app.history.cursor, ui.app.navigation.scroll), selected);
    assert_eq!(ui.history_request(), None);
    tap(&mut ui, 525., 660.);
    assert_eq!((ui.app.history.cursor, ui.app.navigation.scroll), monthly);
    assert_eq!(ui.history_request(), None);
    ui.app.observe(&state(T + 900_000)).unwrap();
    tap(&mut ui, 180., 660.);
    assert_eq!(ui.history_request(), Some(Window::Day));
    ui.set_history(&day(T + 900_000, 82)).unwrap();
    assert_eq!(
        (ui.app.history.cursor, ui.app.navigation.scroll),
        (34, 654.5)
    );
    tap(&mut ui, 60., 60.);
    ui.app.open_history(Window::Day);
    assert_eq!(ui.history_request(), Some(Window::Day));
    ui.set_history(&day(T + 900_000, 82)).unwrap();
    assert_eq!(ui.app.history.cursor, 82);
    tap(&mut ui, 525., 660.);
    assert_eq!(
        (ui.app.history.cursor, ui.app.navigation.scroll),
        (29, Window::Month.max_scroll())
    );
}

#[test]
fn reopening_the_same_metric_before_polling_rejects_the_previous_session() {
    let mut ui = frame();
    let mut loader = Loader::default();
    let now = Instant::now();
    loader.poll(&mut ui, now, |_| Ok(day(T, 83)));
    done(&loader);
    ui.app.open_history(Window::Day);
    loader.poll(&mut ui, now, |_| Ok(day(T, 71)));
    assert_eq!(ui.app.history.cursor, 95);
    done(&loader);
    loader.poll(&mut ui, now, unexpected);
    assert_eq!(ui.app.history.cursor, 71);
}

#[test]
fn failed_month_request_leaves_the_day_intact() {
    let mut ui = frame();
    let mut loader = Loader::default();
    let now = Instant::now();
    ui.set_history(&day(T, 70)).unwrap();
    for down in [true, false] {
        ui.app.input(Pointer::button(525., 660., down));
    }
    loader.poll(&mut ui, now, |_| Err("offline".into()));
    done(&loader);
    assert!(loader.poll(&mut ui, now, unexpected));
    for down in [true, false] {
        ui.app.input(Pointer::button(180., 660., down));
    }
    assert_eq!(ui.history_request(), None);
    assert_eq!(ui.app.history.cursor, 70);
}

#[test]
fn slow_archive_does_not_block_touch_and_old_reply_cannot_win_a_tab_roundtrip() {
    let mut ui = frame();
    let now = Instant::now();
    let (send, wait) = mpsc::channel();
    let mut loader = Loader::default();
    assert!(loader.poll(&mut ui, now, move |path| {
        assert_eq!(path, "v1/history/24h");
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        Ok(day(T, 81))
    }));
    let mut pixels = vec![[0; 4]; crate::SIDE * crate::SIDE];
    for (x, expected) in [(525., Window::Month), (180., Window::Day)] {
        for down in [true, false] {
            ui.app.input(Pointer::button(x, 660., down));
        }
        loader.poll(&mut ui, now, unexpected);
        ui.render(&mut pixels).unwrap();
        assert!(ui.app.history.loading);
        assert_eq!(ui.history_request(), Some(expected));
        assert_eq!(ui.app.history.cursor, expected.count() - 1);
    }
    send.send(()).unwrap();
    done(&loader);
    loader.poll(&mut ui, now, |_| Ok(day(T, 87)));
    assert_eq!(ui.app.history.cursor, 95);
    done(&loader);
    assert!(loader.poll(&mut ui, now, unexpected));
    assert_eq!(ui.app.history.cursor, 87);
    assert!(!ui.app.history.loading);
    assert_eq!(ui.history_request(), None);
    assert!(!loader.poll(&mut ui, now, unexpected));
}

#[test]
fn received_quarter_waits_for_both_finger_and_coast_to_stop() {
    let mut ui = frame();
    ui.set_history(&day(T, 88)).unwrap();
    ui.app.observe(&state(T + 900_000)).unwrap();
    let mut loader = Loader::default();
    let now = Instant::now();
    loader.poll(&mut ui, now, |_| Ok(day(T + 900_000, 87)));
    done(&loader);
    ui.app
        .input_at(Pointer::button(290., 340., true), Duration::from_millis(10));
    assert!(!loader.poll(&mut ui, now, unexpected));
    ui.app.input_at(
        Pointer::button(365., 340., false),
        Duration::from_millis(110),
    );
    assert!(ui.app.navigation.motion.coasting());
    assert!(!loader.poll(&mut ui, now, unexpected));
    ui.app.tick_ui(Duration::from_millis(1500));
    assert!(!ui.app.navigation.motion.coasting());
    let index = ui.app.history.cursor;
    let x = Window::Day.center(index, ui.app.navigation.scroll);
    assert!(loader.poll(&mut ui, now, unexpected));
    assert_eq!(ui.app.history.cursor, index - 1);
    assert_eq!(
        Window::Day.center(ui.app.history.cursor, ui.app.navigation.scroll),
        x
    );
    assert_eq!(ui.history_request(), None);
}

#[test]
fn failure_has_a_backoff_and_closing_or_losing_time_discards_the_reply() {
    let mut ui = frame();
    let mut loader = Loader::default();
    let now = Instant::now();
    loader.poll(&mut ui, now, |_| Err("no service".into()));
    done(&loader);
    assert!(loader.poll(&mut ui, now, unexpected));
    assert!(!ui.app.history.loading);
    assert!(!loader.poll(&mut ui, now + Duration::from_millis(1999), unexpected));
    let next = now + Duration::from_secs(2);
    for exit in [false, true] {
        assert!(loader.poll(&mut ui, next, |_| Ok(day(T, 82))));
        done(&loader);
        if exit {
            ui.app.navigation.page = Page::Sensors;
        } else {
            ui.app.sync_display_time(None);
        }
        assert!(loader.poll(&mut ui, next, unexpected));
        assert!(!ui.app.history.loading);
        assert_eq!(ui.app.history.cursor, 95);
        ui.app.observe(&state(T)).unwrap();
        ui.app.open_history(Window::Day);
        assert_eq!(ui.history_request(), Some(Window::Day));
    }
}

#[test]
fn a_changed_calendar_and_quarter_invalidate_pending_requests() {
    let mut ui = frame();
    let mut loader = Loader::default();
    let now = Instant::now();
    loader.poll(&mut ui, now, |_| Ok(day(T, 80)));
    done(&loader);
    ui.app.observe(&state(T + 900_000)).unwrap();
    loader.poll(&mut ui, now, |_| Ok(day(T + 900_000, 85)));
    done(&loader);
    assert_eq!(ui.app.history.cursor, 95);
    loader.poll(&mut ui, now, unexpected);
    assert_eq!(ui.app.history.cursor, 85);
    ui.app.open_history(Window::Month);
    loader.poll(&mut ui, now, |_| Err("old zone".into()));
    done(&loader);
    ui.app.screen.prefs.clock.offset_min = 345;
    loader.poll(&mut ui, now, |path| {
        assert_eq!(path, "v1/history/30d?day_offset_s=20700");
        Ok(
            json!({"window":"30d","day_offset_s":20700,"now_ms":T+900_000,
                "end_ms":65_700_000,"simulated":false,"step_ms":86400000,
                "sensors":{"co2":vec![Value::Null;30]}}),
        )
    });
    done(&loader);
    assert!(loader.poll(&mut ui, now, unexpected));
    assert_eq!(ui.history_request(), None);
}
