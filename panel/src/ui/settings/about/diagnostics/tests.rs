use super::*;
use crate::input::geometry::point;
use crate::touch::Pointer;
use serde_json::json;

fn tap(nav: &mut App, x: f32, y: f32) {
    let pos = pos2(x, y);
    nav.input(Pointer::Down(pos.into()));
    nav.input(Pointer::Up(pos.into()));
}

#[test]
fn grid_draws_contact_at_all_four_corners_and_preserves_colour_bars() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Diagnostics(Diagnostic::Overview);
    tap(&mut ui.app, 300., 660.);
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let bars = [
        [255, 255, 255],
        [255, 255, 0],
        [0, 255, 255],
        [0, 255, 0],
        [255, 0, 255],
        [255, 0, 0],
        [0, 0, 255],
        [0, 0, 0],
    ];
    ui.app.input(Pointer::Down(point(360., 450.)));
    for (x, y) in [(0, 270), (719, 270), (719, 719), (0, 719)] {
        let pos = pos2(x as f32, y as f32);
        assert!(ui.app.input(Pointer::Move(pos.into())));
        assert_eq!(ui.app.about.crosshair, Some(pos.into()));
        ui.render(&mut pixels).unwrap();
        let rgb = |x: usize, y: usize| {
            let [b, g, r, _] = pixels[y * SIDE + x];
            [r, g, b]
        };
        assert_eq!(rgb(x, y), [255; 3]);
        assert_eq!(rgb(360, y), [89, 206, 255]);
        assert_eq!(rgb(x, 450), [89, 206, 255]);
        for (i, color) in bars.iter().enumerate() {
            assert_eq!(rgb(45 + 90 * i, 170), *color);
        }
    }
    ui.app.input(Pointer::Up(point(0., 719.)));
    tap(&mut ui.app, 60., 60.);
    assert_eq!(
        ui.app.navigation.page,
        Page::Diagnostics(Diagnostic::Overview)
    );
    assert_eq!(ui.app.about.crosshair, None);
}

#[test]
fn snapshot_numbers_stay_in_native_units_and_expire_with_the_reading() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Diagnostics(Diagnostic::Sensor(4));
    ui.app.screen.prefs.units.fahrenheit = true;
    ui.app.screen.prefs.offsets.0[4].milli = 1000;
    let mut state = json!({"version":1,"now_ms":10000,"sensors":{"temperature":{
            "status":"collecting","raw":25.789,"value":25.3,"polls":380,
            "age_ms":1067,"failures":0,"error":"private text","unit":"private text"}}});
    ui.app.observe(&state).unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    let details = |ui: &Preview| {
        ui.egui
            .diagnostic_details(&ui.app, 4, Locale::Ru)
            .unwrap()
            .map(|(_, value)| value)
    };
    assert_eq!(
        details(&ui),
        ["Измерение", "25.789 °C", "25.3 °C", "1067 мс", "380", "0"]
    );
    assert_eq!(ui.app.station.values[4].value, Some(26.3));
    state["sensors"]["temperature"]["status"] = json!("stale");
    state["sensors"]["temperature"]["failures"] = json!(2);
    ui.app.observe(&state).unwrap();
    assert_eq!(
        details(&ui),
        ["Нет данных", "—", "—", "1067 мс", "380", "2"]
    );
    state["sensors"]["temperature"] = json!({"status":"disabled"});
    ui.app.observe(&state).unwrap();
    assert_eq!(details(&ui), ["Отключено", "—", "—", "—", "—", "—"]);
}
