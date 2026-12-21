use super::*;
use crate::{locale::Locale, offset::View, touch::Pointer};
use serde_json::json;

fn status(phase: &str, remaining_ms: u64, error: Option<&str>) -> Value {
    json!({"phase": phase, "remaining_ms": remaining_ms, "error": error})
}

fn snapshot(co2: Value, tvoc: Value) -> Value {
    json!({
        "version": 1,
        "now_ms": 1_800_000_000_000_i64,
        "simulated": true,
        "scenario": "reset",
        "sensors": {
            "co2": {"status": "collecting", "value": 750},
            "tvoc": {"status": "collecting", "value": 300}
        },
        "reset": {"co2": co2, "tvoc": tvoc}
    })
}

#[test]
fn parses_every_phase_and_keeps_the_error_independent_of_the_timer() {
    for (phase, error, initializing, expected) in [
        ("idle", None, false, Key::SensorResetIdle),
        ("confirm", None, false, Key::SensorResetConfirm),
        ("cancelled", None, false, Key::SensorResetCancelled),
        ("initializing", None, true, Key::SensorResetRunning),
        ("failed", None, true, Key::SensorResetError),
        ("failed", Some("timeout"), true, Key::SensorResetTimedOut),
        ("failed", Some("rejected"), true, Key::SensorResetRejected),
        (
            "failed",
            Some("baseline_save"),
            true,
            Key::SensorResetBaselineError,
        ),
        (
            "finished",
            Some("other_error"),
            false,
            Key::SensorResetError,
        ),
        ("finished", None, false, Key::SensorResetFinished),
    ] {
        let reset = SensorReset::parse(&status(phase, 1, error), ResetSensor::Co2).unwrap();
        assert_eq!(
            reset.initializing(&Measurement::default()),
            initializing,
            "{phase} {error:?}"
        );
        assert_eq!(reset.result().0, expected);
    }
    for invalid in [
        json!({}),
        json!({"phase": "initializing"}),
        status("unknown", 0, None),
    ] {
        assert!(SensorReset::parse(&invalid, ResetSensor::Co2).is_none());
    }
}

#[test]
fn countdown_rounds_up_and_each_progress_bar_uses_its_own_duration() {
    for (sensor, duration, start, halfway) in [
        (ResetSensor::Co2, 300_000, "05:00", "02:30"),
        (ResetSensor::Tvoc, 14_400_000, "04:00:00", "02:00:00"),
    ] {
        for (ms, label, progress) in [
            (duration + 1, start, 0.),
            (duration / 2, halfway, 0.5),
            (0, "00:00", 1.),
        ] {
            let reset = SensorReset::parse(&status("initializing", ms, None), sensor).unwrap();
            assert_eq!(reset.countdown(), label);
            assert_eq!(reset.progress(sensor), progress);
        }
        let reset = SensorReset::parse(&status("initializing", 1, None), sensor).unwrap();
        assert_eq!(reset.countdown(), "00:01");
        assert!(reset.progress(sensor) < 1.);
    }
}

#[test]
fn masks_only_the_initializing_sensor_and_clears_state_outside_the_scenario() {
    let mut ui = Preview::new().unwrap();
    let mut state = snapshot(
        status("initializing", 250_000, None),
        status("idle", 0, None),
    );
    ui.app.observe(&state).unwrap();
    assert!(ui.app.station.values[2].display.is_empty());
    assert_eq!(ui.app.station.originals[2], None);
    assert_eq!(ui.app.station.values[2].state, "initializing");
    assert_eq!(ui.app.station.values[1].value, Some(300.));

    for (simulated, scenario) in [(false, "reset"), (true, "default")] {
        state["simulated"] = json!(simulated);
        state["scenario"] = json!(scenario);
        ui.app.observe(&state).unwrap();
        assert_eq!(ui.app.station.values[2].value, Some(750.));
        assert!(ui.app.station.sensor_resets.iter().all(Option::is_none));
    }
}

#[test]
fn renders_progress_then_the_recovered_reading_with_the_same_timeout_message() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Offset(View::Reset);
    let prefs = ui.app.screen.prefs;
    let tap = |ui: &mut Preview, x, y| {
        let pos = pos2(x, y);
        ui.app.input(Pointer::Down(pos.into()));
        ui.app.input(Pointer::Up(pos.into()))
    };
    assert!(tap(&mut ui, 300., 260.));
    assert_eq!(ui.app.navigation.page, Page::Offset(View::ResetCo2));

    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut state = snapshot(
        status("failed", 150_000, Some("timeout")),
        status("idle", 0, None),
    );
    ui.app.observe(&state).unwrap();
    ui.render(&mut pixels).unwrap();
    let during = pixels.clone();
    assert_eq!(ui.app.station.values[2].value, None);
    assert_ne!(during[360 * SIDE + 200], during[360 * SIDE + 500]);

    state["reset"]["co2"]["remaining_ms"] = json!(0);
    ui.app.observe(&state).unwrap();
    ui.render(&mut pixels).unwrap();
    assert_eq!(ui.app.station.values[2].display, "750");
    assert_eq!(pixels[360 * SIDE + 200], pixels[360 * SIDE + 500]);
    assert_ne!(
        pixels[280 * SIDE..327 * SIDE],
        during[280 * SIDE..327 * SIDE]
    );
    assert_eq!(
        pixels[487 * SIDE..550 * SIDE],
        during[487 * SIDE..550 * SIDE]
    );

    state["reset"]["co2"] = status("finished", 0, None);
    ui.app.observe(&state).unwrap();
    ui.render(&mut pixels).unwrap();
    assert_ne!(
        pixels[487 * SIDE..550 * SIDE],
        during[487 * SIDE..550 * SIDE]
    );
    assert!(!tap(&mut ui, 360., 500.));
    assert_eq!(ui.app.screen.prefs, prefs);
    assert!(!ui.app.maintenance.reset_pending);
    assert!(tap(&mut ui, 60., 60.));
    assert_eq!(ui.app.navigation.page, Page::Offset(View::Reset));
}

#[test]
fn tvoc_baseline_error_renders_with_unavailable_reading_in_every_language() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Offset(View::ResetTvoc);
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut state = snapshot(
        status("idle", 0, None),
        status("failed", 0, Some("baseline_save")),
    );
    state["sensors"]["tvoc"]["status"] = json!("initializing");
    ui.app.observe(&state).unwrap();
    let reset = ui.app.station.sensor_resets[ResetSensor::Tvoc as usize].unwrap();
    assert!(reset.initializing(&ui.app.station.values[1]));
    assert_eq!(reset.countdown(), "00:00");
    for locale in Locale::ALL {
        ui.app.screen.prefs.locale = locale;
        ui.render(&mut pixels).unwrap();
        assert_eq!(pixels[360 * SIDE + 650], [255; 4]);
        assert!(pixels[487 * SIDE..575 * SIDE]
            .iter()
            .any(|pixel| pixel[2] == 255 && pixel[1] == 164));
    }
    assert_eq!(ui.app.station.values[1].value, None);
    assert_eq!(ui.app.station.values[2].value, Some(750.));
}
