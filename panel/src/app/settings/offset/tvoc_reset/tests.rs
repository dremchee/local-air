use super::*;
use crate::input::touch::Pointer;
use serde_json::json;

fn tap(nav: &mut App, x: f32, y: f32) {
    for down in [true, false] {
        nav.input(Pointer::button(x, y, down));
    }
}

#[test]
fn report_is_the_run_the_station_acted_on() {
    let run = |value| {
        air_sensors::state::StationState::decode(
            &json!({"version":1,"now_ms":0,"sensors":{},"tvoc_reset_run":value}),
        )
        .unwrap()
        .tvoc_reset_run
    };
    assert_eq!(run(serde_json::Value::Null), None);
    assert_eq!(run(json!("1")), None);
    assert_eq!(run(json!(4)), Some(4));
    let mut prefs = Preferences::default();
    assert!(!starting(&prefs, 4), "lost preferences are not a request");
    prefs.tvoc_reset_run = 5;
    assert!(starting(&prefs, 4));
    assert!(!starting(&prefs, 5));
}

#[test]
fn reset_requires_confirmation_and_continues_above_the_station_run() {
    let mut nav = App::default();
    nav.navigation.page = Page::Offset(View::ResetTvoc);
    // Without a station report the page stays informational.
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetTvoc));
    nav.editors.offset.tvoc = Some(7);
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::TvocConfirm));
    assert_eq!(
        nav.screen.prefs.tvoc_reset_run, 0,
        "nothing before confirming"
    );
    let (cancel, confirm) = crate::settings::dialog_buttons();
    tap(&mut nav, cancel.center().x, cancel.center().y);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetTvoc));
    assert_eq!(nav.screen.prefs.tvoc_reset_run, 0);
    tap(&mut nav, 360., 660.);
    tap(&mut nav, confirm.center().x, confirm.center().y);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetTvoc));
    assert_eq!(nav.screen.prefs.tvoc_reset_run, 8);
    // Waiting for the station: no second request.
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetTvoc));
    // The countdown page covers the button.
    nav.editors.offset.tvoc = Some(8);
    nav.editors.offset.tvoc_warming = true;
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetTvoc));
    nav.editors.offset.tvoc_warming = false;
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::TvocConfirm));
    // The corner is not a back button on the dialog; Cancel keeps the report.
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Offset(View::TvocConfirm));
    tap(&mut nav, 195., 660.);
    assert_eq!(nav.navigation.page, Page::Offset(View::ResetTvoc));
    assert_eq!(nav.editors.offset.tvoc, Some(8));
}
