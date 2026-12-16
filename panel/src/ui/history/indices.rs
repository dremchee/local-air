//! Secondary readings belong to a primary card. They have their own history,
//! but never take a slot in the five-sensor carousel or its correction profile.
use crate::ui::{quality, widgets, Egui};
use crate::{locale::Key, Measurement};
use egui::{pos2, Align2, Color32, FontId, Painter};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Index {
    Poa,
    Pmv,
}

impl Index {
    pub fn for_card(sensor: usize) -> Option<Self> {
        match sensor {
            2 => Some(Self::Poa),
            3 | 4 => Some(Self::Pmv),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Poa => "poa",
            Self::Pmv => "pmv",
        }
    }

    pub(super) fn label(self) -> Key {
        match self {
            Self::Poa => Key::Poa,
            Self::Pmv => Key::Pmv,
        }
    }

    // Daily bounds can be serialized as floats, but both indices are integral.
    pub(super) fn number(self, value: &Value) -> Option<f64> {
        let n = value.as_f64()?;
        let valid = match self {
            Self::Poa => (0.0..=100.0).contains(&n),
            Self::Pmv => (-128.0..=127.0).contains(&n),
        };
        (valid && n.fract() == 0.).then_some(n)
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub(crate) struct Indices {
    poa: Option<f64>,
    pmv: Option<f64>,
}

impl Indices {
    pub fn read(data: &Value, sensors: &[Measurement; 5]) -> Option<Self> {
        // Old collectors lack this object. Don't offer a dead link in that case.
        let indices = data["indices"].as_object()?;
        if !indices.contains_key("poa") || !indices.contains_key("pmv") {
            return None;
        }
        let fresh = |i: usize| sensors[i].value.is_some();
        Some(Self {
            poa: Index::Poa.number(&indices["poa"]).filter(|_| fresh(2)),
            pmv: Index::Pmv
                .number(&indices["pmv"])
                .filter(|_| fresh(3) && fresh(4)),
        })
    }

    pub fn get(self, index: Index) -> Option<f64> {
        match index {
            Index::Poa => self.poa,
            Index::Pmv => self.pmv,
        }
    }
}

impl Index {
    pub(super) fn display(self, n: Option<f64>) -> (String, Color32) {
        match n {
            Some(n) => (format!("{n:.0}"), quality::grade(self.key(), n, false).0),
            None => ("--".to_owned(), Color32::GRAY),
        }
    }
}

impl Egui {
    pub(in crate::ui) fn secondary_reading(
        &self,
        p: &Painter,
        x: f32,
        index: Index,
        value: Option<f64>,
    ) {
        let locale = self.nav.screen.prefs.locale;
        let (number, color) = index.display(value);
        let right = x + 635.;
        let label = locale.text(index.label());
        let font = FontId::proportional(30.);
        let width = p
            .layout_no_wrap(number.clone(), font.clone(), color)
            .size()
            .x;
        let size = widgets::fit_font(p, label, 30., 115. - width);
        p.text(
            pos2(right - width - 10., 293.),
            Align2::RIGHT_CENTER,
            label,
            size,
            Color32::WHITE,
        );
        p.text(pos2(right, 293.), Align2::RIGHT_CENTER, number, font, color);
        let mut arrow = p.clone();
        arrow.multiply_opacity(0.5);
        self.image(&arrow, "enter", x + 645., 280.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn tap(ui: &mut Egui, x: f32, y: f32) {
        ui.nav.input(Pointer::Down(pos2(x, y)));
        ui.nav.input(Pointer::Up(pos2(x, y)));
    }

    #[test]
    fn both_pmv_shortcuts_and_poa_preserve_parent_and_chart_selection() {
        let mut ui = Egui::new().unwrap();
        ui.update(&state()).unwrap();
        let mut offsets = vec![json!({"milli":0,"percent":false}); 5];
        for i in [2, 3, 4] {
            offsets[i]["milli"] = json!(1000);
        }
        ui.nav.screen.prefs.offsets = serde_json::from_value(json!(offsets)).unwrap();
        ui.nav.screen.prefs.units.fahrenheit = true;
        for (i, index, value) in [
            (2, Index::Poa, 85.),
            (3, Index::Pmv, -1.),
            (4, Index::Pmv, -1.),
        ] {
            ui.nav.selected = i;
            tap(&mut ui, 630., 293.);
            let metric = Metric::Index(index);
            assert_eq!(ui.nav.history_metric(), metric);
            assert_eq!(ui.history_request(), Some(Window::Day));
            let mut d = json!({"simulated":false,"now_ms":90000000,"end_ms":90000000,
                "step_ms":900000,"window":"24h","sensors":{},"indices":{}});
            d["indices"][index.key()] = json!(vec![Value::Null; 96]);
            d["indices"][index.key()][88] = json!(value);
            ui.set_history(&d).unwrap();
            assert_eq!(ui.nav.cursor, 88);
            assert_eq!(
                ui.visible_series().unwrap().bounds,
                Some(Range {
                    min: value,
                    max: value
                })
            );
            assert_eq!(ui.history_request(), None);
            tap(&mut ui, 520., 650.);
            assert_eq!(ui.history_request(), Some(Window::Month));
            assert_eq!(ui.nav.history_metric(), metric);
            let mut m = json!({"simulated":false,"now_ms":90000000,"end_ms":75600000,
                "step_ms":86400000,"window":"30d","sensors":{},"indices":{}});
            m["indices"][index.key()] = json!(vec![Value::Null; 30]);
            m["indices"][index.key()][26] = json!({"min":value,"max":value+1.});
            ui.set_history(&m).unwrap();
            assert_eq!(ui.nav.cursor, 26);
            let scroll = ui.nav.scroll;
            tap(&mut ui, 665., 60.);
            assert_eq!(ui.nav.page, Page::Legend);
            assert_eq!(ui.nav.history_metric(), metric);
            tap(&mut ui, 60., 60.);
            assert_eq!(
                (ui.nav.page, ui.nav.cursor, ui.nav.scroll),
                (Page::History, 26, scroll)
            );
            assert_eq!(ui.history_request(), None);
            tap(&mut ui, 60., 60.);
            assert_eq!((ui.nav.page, ui.nav.selected), (Page::Sensors, i));
            tap(&mut ui, 650., 180.);
            assert_eq!(ui.nav.history_metric(), Metric::Sensor(i));
            assert_eq!(ui.history_request(), Some(Window::Day));
            tap(&mut ui, 60., 60.);
        }
    }

    #[test]
    fn older_collector_has_no_link_and_expired_inputs_mask_only_their_index() {
        let mut ui = Egui::new().unwrap();
        let mut old = state();
        old.as_object_mut().unwrap().remove("indices");
        ui.update(&old).unwrap();
        tap(&mut ui, 636., 180.);
        assert_eq!(ui.nav.page, Page::Sensors);
        // Without a secondary metric, the history button moves down.
        tap(&mut ui, 636., 260.);
        assert_eq!(ui.nav.page, Page::History);
        assert_eq!(ui.nav.history_metric(), Metric::Sensor(2));
        tap(&mut ui, 60., 60.);
        for key in ["co2", "temperature", "humidity"] {
            let mut s = state();
            s["sensors"][key]["status"] = json!("stale");
            ui.update(&s).unwrap();
            let indices = ui.nav.indices.unwrap();
            assert_eq!(indices.poa.is_none(), key == "co2");
            assert_eq!(indices.pmv.is_none(), key != "co2");
        }
        let mut s = state();
        s["indices"] = json!({"poa": null, "pmv":null});
        ui.update(&s).unwrap();
        tap(&mut ui, 636., 289.);
        assert_eq!(ui.nav.history_metric(), Metric::Index(Index::Poa));
        assert_eq!(ui.history_request(), Some(Window::Day));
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
        let mut ui = Egui::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for (i, index) in [(2, Index::Poa), (4, Index::Pmv)] {
            ui.update(&state()).unwrap();
            ui.nav.selected = i;
            tap(&mut ui, 620., 290.);
            tap(&mut ui, 660., 60.);
            for locale in Locale::ALL {
                ui.nav.screen.prefs.locale = locale;
                ui.render(&mut pixels).unwrap();
            }
            let previous = pixels.clone();
            let mut next = state();
            next["indices"][index.key()] = Value::Null;
            ui.update(&next).unwrap();
            ui.render(&mut pixels).unwrap();
            assert!(pixels[125 * SIDE..198 * SIDE] != previous[125 * SIDE..198 * SIDE]);
            assert!(pixels[220 * SIDE..] == previous[220 * SIDE..]);
            tap(&mut ui, 60., 60.);
            tap(&mut ui, 60., 60.);
        }
    }
}
