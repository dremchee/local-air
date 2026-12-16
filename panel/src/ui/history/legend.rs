//! CGS1 QAboutPage: the current value is independent of the selected history slot.
use super::{Index, Metric};
use crate::ui::*;

impl Egui {
    pub(super) fn metric_legend(&self, p: &Painter, metric: Metric, key: &str, unit: &str) {
        let locale = self.nav.screen.prefs.locale;
        let units = self.nav.screen.prefs.units;
        let (number, color) = match metric {
            Metric::Index(index) => index.display(self.nav.indices.and_then(|v| v.get(index))),
            Metric::Sensor(i) => {
                let m = &self.values[i];
                match m.value {
                    Some(v) => (m.display.clone(), quality::grade(key, v, units.china).0),
                    None => ("--".to_string(), Color32::GRAY),
                }
            }
        };
        p.text(
            pos2(360., 160.),
            Align2::CENTER_CENTER,
            number,
            FontId::new(60., din()),
            color,
        );
        if !unit.is_empty() {
            p.text(
                pos2(360., 206.),
                Align2::CENTER_CENTER,
                unit,
                FontId::proportional(26.),
                Color32::GRAY,
            );
        }
        let bands = quality::bands(key, units.china);
        let pitch = 724. / bands.len() as f32;
        for (i, &(upper, rgb, name)) in bands.iter().enumerate() {
            let x = (i as f32 * pitch).round();
            let end = ((i + 1) as f32 * pitch).round() - 4.;
            p.rect_filled(
                Rect::from_min_size(pos2(x, 240.), vec2(end - x, 60.)),
                0.,
                quality::color(rgb),
            );
            let label = locale.text(name);
            let mut font = label.split_whitespace().fold(20_f32, |size, word| {
                widgets::fit_font(p, word, size, end - x - 10.).size
            });
            let ink = match rgb {
                0x7e0023 | 0xcc0065 => Color32::WHITE,
                _ => Color32::from_rgb(15, 17, 37),
            };
            let g = loop {
                let lines = p.layout(label.into(), FontId::proportional(font), ink, end - x - 10.);
                if lines.size().y <= 56. || font <= 12. {
                    break lines;
                }
                font -= 1.;
            };
            #[cfg(test)]
            assert!(g.size().y <= 60., "{locale:?}: {label}");
            p.galley(
                pos2((x + end - g.size().x) * 0.5, 270. - g.size().y * 0.5),
                g,
                ink,
            );
            if upper.is_finite() {
                p.text(
                    pos2(end + 2., 322.),
                    Align2::CENTER_CENTER,
                    match metric {
                        Metric::Sensor(i) => units.limit(i, upper),
                        Metric::Index(_) => upper.to_string(),
                    },
                    FontId::proportional(26.),
                    Color32::WHITE,
                );
            }
        }

        let (reference, info) = match metric {
            Metric::Index(Index::Poa) => ("T/CABEE 011-2021", Key::PoaInfo),
            Metric::Index(Index::Pmv) => ("GB/T 50785-2012", Key::PmvInfo),
            Metric::Sensor(0) => {
                let label = locale.text(if units.china {
                    Key::ChinaStandard
                } else {
                    Key::UsStandard
                });
                let bounds = p.text(
                    pos2(30., 391.),
                    Align2::LEFT_CENTER,
                    label,
                    widgets::fit_font(p, label, 30., 615.),
                    Color32::WHITE,
                );
                self.image(p, "enter", bounds.right() + 10., 378.);
                ("", Key::Pm25Info)
            }
            Metric::Sensor(1) => (locale.text(Key::TvocSource), Key::TvocInfo),
            Metric::Sensor(2) => ("GB/T 18883-2002", Key::Co2Info),
            Metric::Sensor(_) => return, // Separate combined temperature/RH screen.
        };
        if !reference.is_empty() {
            let text = format!("* {reference}");
            p.text(
                pos2(30., 391.),
                Align2::LEFT_CENTER,
                &text,
                widgets::fit_font(p, &text, 25., 660.),
                Color32::GRAY,
            );
        }
        let description = p.layout(
            locale.text(info).into(),
            FontId::proportional(28.),
            Color32::WHITE,
            660.,
        );
        #[cfg(test)]
        assert!(description.size().y < 265.);
        p.galley(pos2(30., 436.), description, Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        history::Window,
        locale::Locale,
        touch::Pointer,
        units::{View, VocUnit},
    };
    use serde_json::json;

    fn tap(nav: &mut Navigation, x: f32, y: f32) {
        nav.input(Pointer::Down(pos2(x, y)));
        nav.input(Pointer::Up(pos2(x, y)));
    }

    #[test]
    fn changing_pm_standard_preserves_nested_shortcut_and_selected_time() {
        let mut n = Navigation::co2();
        n.selected = 0;
        n.page = Page::Plus;
        n.scroll = 33.;
        tap(&mut n, 190., 560.);
        assert_eq!((n.page, n.window), (Page::History, Window::Month));
        n.focus_slot(8);
        let at = n.scroll;
        tap(&mut n, 665., 60.);
        assert_eq!(n.page, Page::Legend);
        tap(&mut n, 180., 390.);
        assert_eq!(n.page, Page::Units(View::HistoryStandard));
        tap(&mut n, 300., 160.);
        assert!(n.screen.prefs.units.china);
        for page in [Page::Legend, Page::History] {
            tap(&mut n, 60., 60.);
            assert_eq!(
                (n.page, n.scroll, n.cursor, n.window),
                (page, at, 8, Window::Month)
            );
        }
        tap(&mut n, 60., 60.);
        assert_eq!((n.page, n.scroll, n.selected), (Page::Plus, 33., 0));
        assert!(n.screen.prefs.units.china);
    }

    #[test]
    fn all_sensor_legends_fit_and_only_pm_links_to_standard() {
        let mut ui = Egui::new().unwrap();
        ui.update(&json!({"version":1,"now_ms":90000000,"sensors":{
            "pm25":{"status":"collecting","value":35.},
            "tvoc":{"status":"collecting","value":335.},
            "co2":{"status":"collecting","value":1075.}
        }}))
        .unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.nav.page = Page::Legend;
        for locale in Locale::ALL {
            ui.nav.screen.prefs.locale = locale;
            for (sensor, china, unit) in [
                (0, false, VocUnit::Ppb),
                (0, true, VocUnit::Ppb),
                (1, false, VocUnit::Ppb),
                (1, false, VocUnit::Ppm),
                (1, false, VocUnit::MgM3),
                (2, false, VocUnit::Ppb),
            ] {
                ui.nav.selected = sensor;
                ui.nav.screen.prefs.units.china = china;
                ui.nav.screen.prefs.units.tvoc = unit;
                ui.render(&mut pixels).unwrap();
                if sensor != 0 {
                    tap(&mut ui.nav, 160., 391.);
                    assert_eq!(ui.nav.page, Page::Legend);
                }
            }
        }
    }
}
