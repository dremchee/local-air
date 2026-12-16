//! Read-only service screens. Only the existing local snapshot supplies data.
use super::About;
use crate::locale::{Key, Locale};
use crate::ui::widgets::fit_label;
use crate::ui::*;
use egui::Stroke;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diagnostic {
    Overview,
    Sensor(usize),
    Screen,
}

// Same sensor indices as the main page. The overview keeps the two climate
// readings together even when another sensor is selected on the home screen.
const ORDER: [usize; 5] = [2, 0, 1, 4, 3];

#[derive(Default)]
pub(super) struct Sample {
    raw: Option<f64>,
    age_ms: Option<u64>,
    polls: Option<u64>,
    failures: Option<u64>,
}

impl About {
    pub(crate) fn web_samples(&self) -> Vec<Value> {
        self.samples
            .iter()
            .map(|s| {
                serde_json::json!({
                    "raw":s.raw, "age":s.age_ms, "polls":s.polls, "failures":s.failures
                })
            })
            .collect()
    }

    pub(crate) fn observe(&mut self, snapshot: &Value) {
        self.samples = KEYS.map(|key| {
            let item = &snapshot["sensors"][key];
            Sample {
                raw: item["raw"]
                    .as_f64()
                    .filter(|v| v.is_finite() && v.abs() < 99999.),
                age_ms: item["age_ms"].as_u64(),
                polls: item["polls"].as_u64(),
                failures: item["failures"].as_u64(),
            }
        });
    }

    pub(crate) fn tap_model(&mut self) -> bool {
        // AboutPage.qml opens the hidden page when the old count exceeds five.
        self.taps += 1;
        self.taps == 7
    }

    pub(crate) fn reset_taps(&mut self) {
        self.taps = 0;
    }
}

impl Navigation {
    pub(crate) fn diagnostic_input(&mut self, view: Diagnostic, start: Pos2, end: Pos2) -> bool {
        let back = Rect::from_min_size(Pos2::ZERO, vec2(120., 120.));
        if back.contains(start) && back.contains(end) {
            self.about.crosshair = None;
            self.page = match view {
                Diagnostic::Overview => Page::About,
                _ => Page::Diagnostics(Diagnostic::Overview),
            };
            return true;
        }
        if view != Diagnostic::Overview {
            return false;
        }
        let Some(row) = (0..6).find(|&r| settings::hit(r, start, end)) else {
            return false;
        };
        self.page = Page::Diagnostics(match ORDER.get(row) {
            Some(&i) => Diagnostic::Sensor(i),
            None => Diagnostic::Screen,
        });
        true
    }
}

fn status(m: &Measurement, locale: Locale) -> &'static str {
    let key = if m.state == "preparing" && m.remaining_ms.is_some() {
        Key::WarmingUp
    } else {
        m.message()
    };
    locale.text(key)
}

fn number(n: Option<f64>, unit: &str) -> String {
    let Some(n) = n else { return "—".into() };
    let value = format!("{n:.3}");
    format!(
        "{} {unit}",
        value.trim_end_matches('0').trim_end_matches('.')
    )
}

impl Egui {
    fn diagnostic_details(&self, i: usize, locale: Locale) -> Option<[(Key, String); 6]> {
        let t = |k| locale.text(k);
        let sample = self.nav.about.samples.get(i)?;
        // Both values refer to the same snapshot in the driver's native
        // units, before applying the panel's preferences for the cards.
        let unit = units::Units::default().localized_label(i, locale);
        let value = self.originals[i];
        let raw = value.and(sample.raw);
        let count = |n: Option<u64>| n.map_or_else(|| "—".into(), |x| x.to_string());
        let age = sample.age_ms.map_or_else(
            || "—".into(),
            |age| format!("{age} {}", t(Key::DiagnosticMs)),
        );
        Some([
            (
                Key::DiagnosticStatus,
                status(&self.values[i], locale).to_owned(),
            ),
            (Key::DiagnosticRaw, number(raw, unit)),
            (Key::DiagnosticValue, number(value, unit)),
            (Key::DiagnosticAge, age),
            (Key::DiagnosticPolls, count(sample.polls)),
            (Key::DiagnosticErrors, count(sample.failures)),
        ])
    }

    pub(super) fn diagnostic_page(&self, p: &Painter, view: Diagnostic) {
        let prefs = self.nav.screen.prefs;
        let locale = prefs.locale;
        let t = |k| locale.text(k);
        let title = match view {
            Diagnostic::Screen => t(Key::DiagnosticScreen),
            Diagnostic::Sensor(i) if i < KEYS.len() => t(NAMES[i]),
            _ => t(Key::Diagnostics),
        };
        self.image(p, "back", 30., 30.);
        fit_label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            title,
            Color32::WHITE,
            550.,
        );
        if view == Diagnostic::Sensor(2) {
            subscript(p, pos2(130., 60.));
        }
        match view {
            Diagnostic::Overview => {
                for (row, i) in ORDER.into_iter().enumerate() {
                    let m = &self.values[i];
                    let text = if m.value.is_some() {
                        format!("{} {}", m.display, prefs.units.localized_label(i, locale))
                    } else {
                        status(m, locale).into()
                    };
                    let y = settings::top(row);
                    self.option(p, y, t(NAMES[i]), &text, None);
                    if i == 2 {
                        subscript(p, pos2(60., y + 40.));
                    }
                }
                self.option(p, settings::top(5), t(Key::DiagnosticScreen), "", None);
            }
            Diagnostic::Sensor(i) => {
                let Some(rows) = self.diagnostic_details(i, locale) else {
                    return;
                };
                for (index, (key, text)) in rows.into_iter().enumerate() {
                    p.rect_filled(settings::row(index), settings::RADIUS, settings::TILE);
                    self.plain_row(p, index, t(key), &text);
                }
            }
            Diagnostic::Screen => test_pattern(p, self.nav.about.crosshair, locale),
        }
    }
}

// Roboto on this device lacks a subscript two.
fn subscript(p: &Painter, origin: Pos2) {
    let width = p
        .layout_no_wrap("CO".into(), FontId::proportional(30.), Color32::WHITE)
        .size()
        .x;
    p.text(
        origin + vec2(width + 1., 5.),
        Align2::LEFT_CENTER,
        "2",
        FontId::proportional(22.),
        Color32::WHITE,
    );
}

fn test_pattern(p: &Painter, contact: Option<Pos2>, locale: Locale) {
    // All coordinates are in the same 720 px space as the live input driver.
    let colors = [
        Color32::WHITE,
        Color32::YELLOW,
        Color32::from_rgb(0, 255, 255),
        Color32::GREEN,
        Color32::from_rgb(255, 0, 255),
        Color32::RED,
        Color32::BLUE,
        Color32::BLACK,
    ];
    for (i, c) in colors.into_iter().enumerate() {
        p.rect_filled(
            Rect::from_min_size(pos2(90. * i as f32, 120.), vec2(90., 100.)),
            0.,
            c,
        );
    }
    for i in 0..=8 {
        let d = 90. * i as f32;
        let grid = Stroke::new(2_f32, settings::TILE);
        p.line_segment([pos2(d, 270.), pos2(d, 720.)], grid);
        if d >= 270. {
            p.line_segment([pos2(0., d), pos2(720., d)], grid);
        }
    }
    let text = if let Some(pos) = contact {
        let accent = Color32::from_rgb(89, 206, 255);
        // Keep the colour reference and the readout clear, including when
        // the contact itself lies on top of them.
        let stroke = Stroke::new(2_f32, accent);
        p.line_segment([pos2(pos.x, 270.), pos2(pos.x, 720.)], stroke);
        if pos.y >= 270. {
            p.line_segment([pos2(0., pos.y), pos2(720., pos.y)], stroke);
            p.circle_filled(pos, 12., accent);
            p.circle_filled(pos, 5., Color32::WHITE);
        }
        format!("X  {:.0}      Y  {:.0}", pos.x, pos.y)
    } else {
        locale.text(Key::DiagnosticTouch).to_owned()
    };
    fit_label(
        p,
        360.,
        245.,
        Align2::CENTER_CENTER,
        &text,
        Color32::WHITE,
        650.,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{system::Power, touch::Pointer};
    use serde_json::json;

    fn tap(nav: &mut Navigation, x: f32, y: f32) {
        let pos = pos2(x, y);
        nav.input(Pointer::Down(pos));
        nav.input(Pointer::Up(pos));
    }

    #[test]
    fn seven_model_taps_open_only_the_local_view_and_back_keeps_menu_position() {
        let mut nav = Navigation::co2();
        nav.page = Page::Menu;
        nav.scroll = 420.;
        let prefs = nav.screen.prefs;
        tap(&mut nav, 490., 570.);
        for _ in 0..6 {
            tap(&mut nav, 360., 150.);
        }
        assert_eq!(nav.page, Page::About);
        tap(&mut nav, 60., 60.);
        tap(&mut nav, 490., 570.);
        for _ in 0..7 {
            tap(&mut nav, 360., 210.);
        }
        nav.input(Pointer::Down(pos2(80., 150.)));
        nav.input(Pointer::Up(pos2(330., 150.)));
        for _ in 0..6 {
            tap(&mut nav, 360., 150.);
        }
        assert_eq!(nav.page, Page::About);
        nav.input(Pointer::Cancel);
        for _ in 0..6 {
            tap(&mut nav, 360., 150.);
        }
        assert_eq!(nav.page, Page::About);
        tap(&mut nav, 360., 150.);
        for (row, i) in [2, 0, 1, 4, 3].into_iter().enumerate() {
            assert_eq!(nav.page, Page::Diagnostics(Diagnostic::Overview));
            tap(&mut nav, 300., settings::top(row) + 40.);
            assert_eq!(nav.page, Page::Diagnostics(Diagnostic::Sensor(i)));
            tap(&mut nav, 625., 160.);
            assert_eq!(nav.page, Page::Diagnostics(Diagnostic::Sensor(i)));
            tap(&mut nav, 60., 60.);
        }
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.page, Page::About);
        tap(&mut nav, 60., 60.);
        assert_eq!((nav.page, nav.scroll, nav.selected), (Page::Menu, 420., 2));
        assert_eq!(nav.screen.prefs, prefs);
        assert_eq!(nav.power, Power::Closed);
        assert!(!nav.reset_pending && !nav.mqtt_refresh && nav.wifi.take_request().is_none());
    }

    #[test]
    fn grid_tracks_drag_but_cancel_wake_and_power_cannot_activate_a_row() {
        let mut nav = Navigation::co2();
        nav.page = Page::Diagnostics(Diagnostic::Overview);
        tap(&mut nav, 300., 660.);
        let screen = Page::Diagnostics(Diagnostic::Screen);
        assert_eq!(nav.page, screen);
        for event in [
            Pointer::Down(pos2(135., 705.)),
            Pointer::Move(pos2(655., 450.)),
        ] {
            assert!(nav.input(event));
        }
        assert_eq!(nav.about.crosshair, Some(pos2(655., 450.)));
        nav.input(Pointer::Up(pos2(60., 60.)));
        assert_eq!(nav.page, screen);
        assert!(!nav.touching());
        nav.input(Pointer::Down(pos2(455., 420.)));
        nav.input(Pointer::Cancel);
        nav.input(Pointer::Up(pos2(430., 430.)));
        assert_eq!(nav.about.crosshair, None);
        nav.screen.mode = screen::Mode::Off;
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.page, screen);
        nav.power = Power::Menu;
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.power, Power::Closed);
        assert_eq!(nav.page, screen);
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.page, Page::Diagnostics(Diagnostic::Overview));
        assert_eq!(nav.about.crosshair, None);
    }

    #[test]
    fn grid_draws_contact_at_all_four_corners_and_preserves_colour_bars() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Diagnostics(Diagnostic::Overview);
        tap(&mut ui.nav, 300., 660.);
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
        ui.nav.input(Pointer::Down(pos2(360., 450.)));
        for (x, y) in [(0, 270), (719, 270), (719, 719), (0, 719)] {
            let pos = pos2(x as f32, y as f32);
            assert!(ui.nav.input(Pointer::Move(pos)));
            assert_eq!(ui.nav.about.crosshair, Some(pos));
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
        ui.nav.input(Pointer::Up(pos2(0., 719.)));
        tap(&mut ui.nav, 60., 60.);
        assert_eq!(ui.nav.page, Page::Diagnostics(Diagnostic::Overview));
        assert_eq!(ui.nav.about.crosshair, None);
    }

    #[test]
    fn snapshot_numbers_stay_in_native_units_and_expire_with_the_reading() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Diagnostics(Diagnostic::Sensor(4));
        ui.nav.screen.prefs.units.fahrenheit = true;
        ui.nav.screen.prefs.offsets.0[4].milli = 1000;
        let mut state = json!({"version":1,"now_ms":10000,"sensors":{"temperature":{
            "status":"collecting","raw":25.789,"value":25.3,"polls":380,
            "age_ms":1067,"failures":0,"error":"private text","unit":"private text"}}});
        ui.update(&state).unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels).unwrap();
        let details = |ui: &Egui| {
            ui.diagnostic_details(4, Locale::Ru)
                .unwrap()
                .map(|(_, value)| value)
        };
        assert_eq!(
            details(&ui),
            ["Измерение", "25.789 °C", "25.3 °C", "1067 мс", "380", "0"]
        );
        assert_eq!(ui.values[4].value, Some(26.3));
        state["sensors"]["temperature"]["status"] = json!("stale");
        state["sensors"]["temperature"]["failures"] = json!(2);
        ui.update(&state).unwrap();
        assert_eq!(
            details(&ui),
            ["Нет данных", "—", "—", "1067 мс", "380", "2"]
        );
        state["sensors"]["temperature"] = json!({"status":"disabled"});
        ui.update(&state).unwrap();
        assert_eq!(details(&ui), ["Отключено", "—", "—", "—", "—", "—"]);
    }
}
