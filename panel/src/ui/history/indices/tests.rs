use super::*;
use crate::input::geometry::point;
use crate::Preview;
use crate::{
    history::{Metric, Range, Series, Window},
    locale::Locale,
    nav::Page,
    touch::Pointer,
    SIDE,
};
use serde_json::json;

fn state() -> Value {
    json!({"version":1,"now_ms":90000000,"indices":{"pmv":-1,"poa":85},"sensors":{
        "co2":{"status":"collecting","value":750},
        "temperature":{"status":"collecting","value":20.},
        "humidity":{"status":"collecting","value":30.}
    }})
}

fn tap(ui: &mut Preview, x: f32, y: f32) {
    ui.app.input(Pointer::Down(point(x, y)));
    ui.app.input(Pointer::Up(point(x, y)));
}

#[test]
fn both_pmv_shortcuts_and_poa_preserve_parent_and_chart_selection() {
    let mut ui = Preview::new().unwrap();
    ui.app.observe(&state()).unwrap();
    let mut offsets = vec![json!({"milli":0,"percent":false}); 5];
    for i in [2, 3, 4] {
        offsets[i]["milli"] = json!(1000);
    }
    ui.app.screen.prefs.offsets = serde_json::from_value(json!(offsets)).unwrap();
    ui.app.screen.prefs.units.fahrenheit = true;
    for (i, index, value) in [
        (2, Index::Poa, 85.),
        (3, Index::Pmv, -1.),
        (4, Index::Pmv, -1.),
    ] {
        ui.app.navigation.selected = i;
        tap(&mut ui, 630., 293.);
        let metric = Metric::Index(index);
        assert_eq!(ui.app.history_metric(), metric);
        assert_eq!(ui.app.history_request(), Some(Window::Day));
        let mut d = json!({"simulated":false,"now_ms":90000000,"end_ms":90000000,
                "step_ms":900000,"window":"24h","sensors":{},"indices":{}});
        d["indices"][index.key()] = json!(vec![Value::Null; 96]);
        d["indices"][index.key()][88] = json!(value);
        ui.app.set_history(&d).unwrap();
        assert_eq!(ui.app.history.cursor, 88);
        assert_eq!(
            ui.app.visible_series().unwrap().bounds,
            Some(Range {
                min: value,
                max: value
            })
        );
        assert_eq!(ui.app.history_request(), None);
        tap(&mut ui, 520., 650.);
        assert_eq!(ui.app.history_request(), Some(Window::Month));
        assert_eq!(ui.app.history_metric(), metric);
        let mut m = json!({"simulated":false,"now_ms":90000000,"end_ms":75600000,
                "step_ms":86400000,"window":"30d","sensors":{},"indices":{}});
        m["indices"][index.key()] = json!(vec![Value::Null; 30]);
        m["indices"][index.key()][26] = json!({"min":value,"max":value+1.});
        ui.app.set_history(&m).unwrap();
        assert_eq!(ui.app.history.cursor, 26);
        let scroll = ui.app.navigation.scroll;
        tap(&mut ui, 665., 60.);
        assert_eq!(ui.app.navigation.page, Page::Legend);
        assert_eq!(ui.app.history_metric(), metric);
        tap(&mut ui, 60., 60.);
        assert_eq!(
            (
                ui.app.navigation.page,
                ui.app.history.cursor,
                ui.app.navigation.scroll
            ),
            (Page::History, 26, scroll)
        );
        assert_eq!(ui.app.history_request(), None);
        tap(&mut ui, 60., 60.);
        assert_eq!(
            (ui.app.navigation.page, ui.app.navigation.selected),
            (Page::Sensors, i)
        );
        tap(&mut ui, 650., 180.);
        assert_eq!(ui.app.history_metric(), Metric::Sensor(crate::SENSORS[i]));
        assert_eq!(ui.app.history_request(), Some(Window::Day));
        tap(&mut ui, 60., 60.);
    }
}

#[test]
fn older_collector_has_no_link_and_expired_inputs_mask_only_their_index() {
    let mut ui = Preview::new().unwrap();
    let mut old = state();
    old.as_object_mut().unwrap().remove("indices");
    ui.app.observe(&old).unwrap();
    tap(&mut ui, 636., 180.);
    assert_eq!(ui.app.navigation.page, Page::Sensors);
    // Without a secondary metric, the history button moves down.
    tap(&mut ui, 636., 260.);
    assert_eq!(ui.app.navigation.page, Page::History);
    assert_eq!(ui.app.history_metric(), Metric::Sensor(crate::Sensor::Co2));
    tap(&mut ui, 60., 60.);
    for key in ["co2", "temperature", "humidity"] {
        let mut s = state();
        s["sensors"][key]["status"] = json!("stale");
        ui.app.observe(&s).unwrap();
        let indices = ui.app.sensors.indices.unwrap();
        assert_eq!(indices.poa.is_none(), key == "co2");
        assert_eq!(indices.pmv.is_none(), key != "co2");
    }
    let mut s = state();
    s["indices"] = json!({"poa": null, "pmv":null});
    ui.app.observe(&s).unwrap();
    tap(&mut ui, 636., 289.);
    assert_eq!(ui.app.history_metric(), Metric::Index(Index::Poa));
    assert_eq!(ui.app.history_request(), Some(Window::Day));
}

#[test]
fn invalid_or_missing_index_is_never_replaced_by_a_physical_value() {
    let mut data = json!({"simulated":true,"window":"24h","now_ms":90000000,
            "end_ms":90000000,"step_ms":900000,"sensors":{"co2":vec![800;96]}});
    let parse =
        |data: &Value| Series::for_metric(data, Window::Day, Metric::Index(Index::Poa), true);
    assert!(parse(&data).is_err());
    data["indices"] = json!({"poa":[1,2]});
    assert!(parse(&data).is_err());
    data["indices"]["poa"] = json!(vec![Value::Null; 96]);
    for (i, v) in [-1., 101., 80.5, 99999., 0., 100.].into_iter().enumerate() {
        data["indices"]["poa"][i] = json!(v);
    }
    let s = parse(&data).unwrap();
    assert_eq!(s.slots.iter().flatten().count(), 2);
    assert_eq!(s.bounds, Some(Range { min: 0., max: 100. }));
    assert_eq!(Index::Pmv.number(&json!(-2)), Some(-2.));
    assert!(Index::Pmv.number(&json!(99999)).is_none());
}

#[test]
fn index_legends_render_in_all_locales_and_are_live_during_history() {
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    for (i, index) in [(2, Index::Poa), (4, Index::Pmv)] {
        ui.app.observe(&state()).unwrap();
        ui.app.navigation.selected = i;
        tap(&mut ui, 620., 290.);
        tap(&mut ui, 660., 60.);
        for locale in Locale::ALL {
            ui.app.screen.prefs.locale = locale;
            ui.render(&mut pixels).unwrap();
        }
        let previous = pixels.clone();
        let mut next = state();
        next["indices"][index.key()] = Value::Null;
        ui.app.observe(&next).unwrap();
        ui.render(&mut pixels).unwrap();
        // The reading, its level and the scale marker follow the live value.
        assert!(pixels[100 * SIDE..384 * SIDE] != previous[100 * SIDE..384 * SIDE]);
        assert!(pixels[384 * SIDE..] == previous[384 * SIDE..]);
        tap(&mut ui, 60., 60.);
        tap(&mut ui, 60., 60.);
    }
}

#[test]
fn returning_from_the_usb_offer_keeps_the_selected_index() {
    use crate::web::installation::{Phase, ENTRY};

    let mut ui = Preview::new().unwrap();
    ui.app.observe(&state()).unwrap();
    ui.app.maintenance.installation.phase = Phase::Offer;
    tap(&mut ui, 630., 293.);
    assert_eq!(ui.app.history_metric(), Metric::Index(Index::Poa));
    tap(&mut ui, ENTRY.center().x, ENTRY.center().y);
    assert_eq!(ui.app.navigation.page, Page::Installation);
    tap(&mut ui, 60., 60.);
    assert_eq!(ui.app.navigation.page, Page::History);
    assert_eq!(ui.app.history_metric(), Metric::Index(Index::Poa));
}
