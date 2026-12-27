use super::*;
use crate::input::touch::Pointer;
use serde_json::json;

fn state(service: Value) -> Value {
    json!({"co2_service": service})
}

fn tap(nav: &mut App, x: f32, y: f32) {
    for down in [true, false] {
        nav.input(Pointer::button(x, y, down));
    }
}

#[test]
fn reports_parse_and_map_to_the_latest_request() {
    assert_eq!(Service::parse(&json!({})), None);
    assert_eq!(Service::parse(&state(json!({"phase":"other"}))), None);
    let s = Service::parse(&state(json!({
        "phase":"waiting","run":3,"remaining_ms":120000,"error":null,"abc_hours":180
    })))
    .unwrap();
    let mut prefs = Preferences::default();
    assert_eq!(s.abc(&prefs), Some(true));
    prefs.co2_abc = Some(false);
    assert_eq!(s.abc(&prefs), Some(false));
    assert_eq!(shown(&prefs, s), Shown::Idle, "another run");
    prefs.co2_calibrate = true;
    assert_eq!(shown(&prefs, s), Shown::Starting);
    prefs.co2_calibration_run = 3;
    assert_eq!(shown(&prefs, s), Shown::Waiting(120000));
    prefs.co2_calibrate = false;
    assert_eq!(shown(&prefs, s), Shown::Idle, "cancelled locally");
    let failed = Service::parse(&state(json!({
        "phase":"failed","run":3,"remaining_ms":0,"error":"not_fresh_air","abc_hours":null
    })))
    .unwrap();
    assert_eq!(shown(&prefs, failed), Shown::Failed(Key::Co2NotFreshAir));
    assert_eq!(failed.abc(&prefs), None);
}

#[test]
fn calibration_requires_confirmation_and_can_be_cancelled() {
    let mut nav = App::default();
    nav.navigation.page = Page::Offset(View::ResetCo2);
    // Without a station report the page stays informational.
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetCo2));
    nav.editors.offset.co2 = Service::parse(&state(json!({"phase":"idle","abc_hours":180})));
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::Co2Confirm));
    assert!(
        !nav.screen.prefs.co2_calibrate,
        "nothing saved before confirming"
    );
    let (cancel, confirm) = crate::settings::dialog_buttons();
    tap(&mut nav, cancel.center().x, cancel.center().y);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetCo2));
    assert!(!nav.screen.prefs.co2_calibrate);
    tap(&mut nav, 360., 660.);
    tap(&mut nav, confirm.center().x, confirm.center().y);
    let prefs = nav.screen.prefs;
    assert!(prefs.co2_calibrate);
    assert_eq!(prefs.co2_calibration_run, 1);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetCo2));
    // Starting: the button cancels.
    tap(&mut nav, 360., 660.);
    assert!(!nav.screen.prefs.co2_calibrate);
    assert_eq!(nav.screen.prefs.co2_calibration_run, 1);
}

#[test]
fn abc_switch_needs_a_known_sensor_state() {
    let mut nav = App::default();
    nav.navigation.page = Page::Offset(View::ResetCo2);
    let row = settings::row(0);
    let switch = (row.max.x - settings::INSET - 54., row.center().y);
    nav.editors.offset.co2 = Service::parse(&state(json!({"phase":"idle","abc_hours":null})));
    tap(&mut nav, switch.0, switch.1);
    assert_eq!(nav.screen.prefs.co2_abc, None);
    nav.editors.offset.co2 = Service::parse(&state(json!({"phase":"idle","abc_hours":180})));
    let at = std::time::Duration::from_secs(1);
    for down in [true, false] {
        nav.input_at(Pointer::button(switch.0, switch.1, down), at);
    }
    assert_eq!(nav.screen.prefs.co2_abc, Some(false));
    nav.tick_ui(at + std::time::Duration::from_millis(56));
    assert!((nav.navigation.motion.switch(switch.1, false) - 0.5).abs() < 0.01);
    tap(&mut nav, switch.0, switch.1);
    assert_eq!(nav.screen.prefs.co2_abc, Some(true));
}

#[test]
fn applying_cannot_be_cancelled_or_restarted() {
    let mut nav = App::default();
    nav.navigation.page = Page::Offset(View::ResetCo2);
    nav.screen.prefs.co2_calibrate = true;
    nav.screen.prefs.co2_calibration_run = 4;
    nav.editors.offset.co2 = Service::parse(&state(json!({
        "phase":"applying","run":4,"remaining_ms":3000,"abc_hours":0
    })));
    tap(&mut nav, 360., 660.);
    assert!(nav.screen.prefs.co2_calibrate);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetCo2));
}

#[test]
fn scd30_uses_405_ppm_in_every_language_and_never_toggles_s8_abc() {
    let report = Service::parse(&state(json!({
        "phase":"idle", "reference_ppm":405, "duration_ms":300000, "abc_hours":180
    })))
    .unwrap();
    let s8 = Service::parse(&state(json!({"phase":"idle"}))).unwrap();
    assert_eq!((report.duration_ms, s8.duration_ms), (300000, 246000));
    for locale in crate::locale::Locale::ALL {
        for key in [
            Key::Co2CalibrationAbout,
            Key::Co2Calibrate,
            Key::Co2CalibrateWarning,
            Key::Co2CalibrationDone,
        ] {
            assert!(report.label(locale, key).contains("405"));
            assert!(s8.label(locale, key).contains("400"));
        }
    }
    assert!(Service::parse(&state(json!({"phase":"idle","reference_ppm":410}))).is_none());
    let mut nav = App::default();
    nav.navigation.page = Page::Offset(View::ResetCo2);
    nav.editors.offset.co2 = Some(report);
    let row = settings::row(0);
    tap(&mut nav, row.max.x - settings::INSET - 54., row.center().y);
    assert_eq!(nav.screen.prefs.co2_abc, None);
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::Co2Confirm));
    let (_, confirm) = crate::settings::dialog_buttons();
    tap(&mut nav, confirm.center().x, confirm.center().y);
    assert!(nav.screen.prefs.co2_calibrate);
    assert_eq!(nav.screen.prefs.co2_calibration_run, 1);
}
