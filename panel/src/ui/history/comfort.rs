//! Shared temperature/humidity detail from the two history pages.
use super::advice::advice;
use crate::ui::*;

const DIM: Color32 = Color32::from_rgb(145, 146, 156);
const BLUE: Color32 = Color32::from_rgb(35, 166, 222);
const TABLE: Pos2 = pos2(106., 180.);
const WHITE: Color32 = Color32::WHITE;
use crate::ui::settings::MUTED;

// TempRHTable uses non-linear axes. Its humidity branches accidentally
// reference the item's x coordinate. Use RH to follow the printed ticks.
fn marker(temp: f64, rh: f64) -> Pos2 {
    let x = if temp <= 20. {
        temp * 157. / 20.
    } else if temp <= 26.5 {
        157. + (temp - 20.) * 246. / 6.5
    } else {
        405. + (temp - 26.5) * 136. / 23.5
    };
    let y = if rh >= 85. {
        (100. - rh) * 38. / 15.
    } else if rh >= 50. {
        38. + (85. - rh) * 93. / 35.
    } else if rh >= 30. {
        131. + (50. - rh) * 49. / 20.
    } else if rh >= 20. {
        183. + (30. - rh) * 26. / 10.
    } else {
        210. + (20. - rh) * 51. / 20.
    };
    // Top-left of the 16 px point, with the original right/bottom inset.
    TABLE
        + vec2(
            (x - 8.).clamp(0., 520.) as f32,
            (y - 8.).clamp(0., 242.) as f32,
        )
}

/// Horizontal grid rows inside `background_table`, at the printed RH ticks.
const GRID: [(&str, f32); 4] = [("85", 39.), ("50", 132.), ("30", 185.), ("20", 211.)];
/// The table's own dashes: 4 px on, 2 px off, starting 1 px into the image.
const DASH: Color32 = Color32::from_rgba_premultiplied(51, 51, 51, 51);

impl Egui {
    pub(super) fn comfort_page(&self, p: &Painter) {
        let prefs = &self.nav.screen.prefs;
        let tr = |key| prefs.locale.text(key);
        let text = |x, y, align, s: &str, size, width, color| {
            p.text(
                pos2(x, y),
                align,
                s,
                widgets::fit_font(p, s, size, width),
                color,
            );
        };
        let title = tr(Key::TempRhTitle);
        p.text(
            pos2(130., 60.),
            Align2::LEFT_CENTER,
            title,
            widgets::fit_font(p, title, 31., 560.),
            Color32::WHITE,
        );
        for (icon, y, name) in [
            ("point", 118., Key::TempRhNow),
            ("icon_area", 152., Key::ComfortZone),
        ] {
            self.image(p, icon, 36., y - 8.);
            text(64., y, Align2::LEFT_CENTER, tr(name), 22., 300., WHITE);
        }
        // Readings: a large value with its unit on the baseline, a caption below.
        for (i, x, full, short) in [
            (4, 420., Key::Temperature, Key::TemperatureShort),
            (3, 568., Key::Humidity, Key::HumidityShort),
        ] {
            let m = &self.values[i];
            let value = if m.value.is_some() {
                m.display.as_str()
            } else {
                "--"
            };
            // The full name where it fits the column, else the short one.
            let caption = FontId::proportional(18.);
            let fits = |key| {
                p.layout_no_wrap(tr(key).into(), caption.clone(), DIM)
                    .size()
                    .x
                    <= 112.
            };
            let key = if fits(full) { full } else { short };
            text(x, 162., Align2::LEFT_CENTER, tr(key), 18., 112., DIM);
            let unit = prefs.units.label(i);
            let small = FontId::proportional(20.);
            let unit_w = p.layout_no_wrap(unit.into(), small.clone(), BLUE).size().x;
            let font = FontId::new(46., din());
            let w = p.layout_no_wrap(value.into(), font.clone(), BLUE).size().x;
            let font = FontId::new(46. * ((112. - unit_w) / w).min(1.), font.family);
            let base = 140.;
            let g = p.layout_no_wrap(value.into(), font, BLUE);
            let right = x + g.size().x + 4.;
            p.galley(pos2(x, base - baseline(&g)), g, BLUE);
            let g = p.layout_no_wrap(unit.into(), small, BLUE);
            p.galley(pos2(right, base - baseline(&g)), g, BLUE);
        }

        // Chart: the vendor table without its frame; its dashed rows run on
        // across the page.
        let table = &self.icons["background_table"];
        let [w, h] = table.size().map(|v| v as f32);
        p.image(
            table.id(),
            Rect::from_min_max(TABLE + vec2(1., 1.), TABLE + vec2(w - 1., h - 2.)),
            Rect::from_min_max(pos2(1. / w, 1. / h), pos2(1. - 1. / w, 1. - 2. / h)),
            Color32::WHITE,
        );
        let dashes = |from: f32, to: f32, y: f32| {
            let mut x = from;
            while x < to {
                // Phase of the image's own pattern at this pixel.
                let phase = (x - TABLE.x).rem_euclid(6.);
                if !(3. ..5.).contains(&phase) {
                    let end = if phase >= 5. { x + 1. } else { x + 3. - phase };
                    p.rect_filled(
                        Rect::from_min_max(pos2(x, y), pos2(end.min(to), y + 1.)),
                        0.,
                        DASH,
                    );
                    x = end;
                } else {
                    x += 5. - phase;
                }
            }
        };
        text(
            36.,
            189.,
            Align2::LEFT_CENTER,
            &format!("{} %", tr(Key::HumidityShort)),
            22.,
            200.,
            DIM,
        );
        for (rh, y) in GRID {
            let y = TABLE.y + y;
            text(36., y, Align2::LEFT_CENTER, rh, 24., 50., DIM);
            dashes(84., TABLE.x + 1., y);
            dashes(TABLE.x + w - 1., 684., y);
        }
        let marks = if prefs.units.fahrenheit {
            ["68", "80"]
        } else {
            ["20", "26.5"]
        };
        for (x, label) in [158., 406.].into_iter().zip(marks) {
            text(
                TABLE.x + x,
                463.,
                Align2::CENTER_CENTER,
                label,
                24.,
                74.,
                DIM,
            );
        }
        let axis = format!("{} {}", tr(Key::TemperatureShort), prefs.units.label(4));
        text(684., 463., Align2::RIGHT_CENTER, &axis, 24., 150., DIM);
        let message = match (self.values[4].value, self.values[3].value) {
            (Some(t), Some(h)) => {
                let point = marker(t, h);
                self.image(p, "point", point.x.round(), point.y.round());
                advice(t, h)
            }
            _ => Key::TempRhMissing,
        };
        let mut y = 482.;
        for (key, size, color) in [(message, 26., Color32::WHITE), (Key::TempRhInfo, 23., DIM)] {
            let lines = p.layout(tr(key).into(), FontId::proportional(size), color, 648.);
            let height = lines.size().y;
            p.galley(pos2(36., y), lines, color);
            y += height + 6.;
        }
        #[cfg(test)]
        assert!(
            y <= 610.,
            "Overlapping text: {:?} {message:?} at {y}",
            prefs.locale
        );
        // These are the rounded seasonal ranges printed in the CGS1 help.
        let [winter, summer] = if prefs.units.fahrenheit {
            ["68–75 °F", "73–79 °F"]
        } else {
            ["20–24 °C", "23–26 °C"]
        };
        for (x, season, range, rh) in [
            (36., Key::Winter, winter, "30–60%"),
            (380., Key::Summer, summer, "25–60%"),
        ] {
            text(x, 622., Align2::LEFT_CENTER, tr(season), 22., 300., DIM);
            let range = format!("{range}  ·  {rh}");
            text(x, 652., Align2::LEFT_CENTER, &range, 26., 300., WHITE);
        }
        text(
            36.,
            692.,
            Align2::LEFT_CENTER,
            "ASHRAE-55",
            22.,
            300.,
            MUTED,
        );
    }
}

/// Distance from the top of a galley to the baseline of its first row.
fn baseline(g: &egui::Galley) -> f32 {
    g.rows
        .first()
        .and_then(|r| r.glyphs.first().map(|glyph| r.pos.y + glyph.pos.y))
        .unwrap_or(g.size().y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{locale::Locale, touch::Pointer};
    use serde_json::json;

    #[test]
    fn point_follows_non_linear_ticks_and_stays_inside_table() {
        for (t, h, x, y) in [
            (-20., 100., 0., 0.),
            (20., 85., 149., 30.),
            (23.25, 50., 272., 123.),
            (26.5, 30., 395., 172.),
            (50., 20., 520., 201.),
            (60., 0., 520., 242.),
        ] {
            assert_eq!(marker(t, h), TABLE + vec2(x, y));
        }
    }

    #[test]
    fn both_histories_show_the_same_live_pair_and_keep_their_selection() {
        let mut ui = Egui::new().unwrap();
        let mut state = json!({"version":1,"now_ms":1797340186700_i64,"sensors":{
            "temperature":{"status":"collecting","value":23.25},
            "humidity":{"status":"collecting","value":50.}
        }});
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        let tap = |nav: &mut Navigation, x, y| {
            nav.input(Pointer::Down(pos2(x, y)));
            nav.input(Pointer::Up(pos2(x, y)));
        };
        ui.update(&state).unwrap();
        let mut reference = None;
        for i in [3, 4] {
            ui.nav.selected = i;
            tap(&mut ui.nav, 650., 260.);
            tap(&mut ui.nav, 510., 659.);
            tap(&mut ui.nav, 665., 60.);
            assert_eq!(ui.nav.page, Page::Legend);
            ui.render(&mut frame).unwrap();
            assert!(&frame == reference.get_or_insert_with(|| frame.clone()));
            tap(&mut ui.nav, 55., 60.);
            assert_eq!(
                (ui.nav.page, ui.nav.window, ui.nav.selected),
                (Page::History, history::Window::Month, i)
            );
            tap(&mut ui.nav, 55., 60.);
            assert_eq!(ui.nav.page, Page::Sensors);
        }
        ui.nav.page = Page::Legend;
        let dot = (180 + 131) * SIDE + 106 + 280;
        let lit = frame[dot];
        ui.nav.screen.prefs.units.fahrenheit = true;
        ui.render(&mut frame).unwrap();
        assert_eq!(frame[dot], lit);
        for key in ["humidity", "temperature"] {
            state["sensors"][key]["status"] = json!("stale");
            ui.update(&state).unwrap();
            ui.render(&mut frame).unwrap();
            assert_ne!(frame[dot], lit);
            state["sensors"][key]["status"] = json!("collecting");
        }
    }

    #[test]
    fn translated_advice_fits_above_seasonal_ranges() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Legend;
        ui.nav.selected = 4;
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for locale in Locale::ALL {
            ui.nav.screen.prefs.locale = locale;
            for (temp, humidity) in [
                (-20., 100.),
                (28., 85.),
                (23., 85.),
                (26.5, 35.),
                (26.5, 50.),
                (26.5, 74.),
                (22., 32.),
                (22., 50.),
                (22., 65.),
                (23., 38.),
                (23., 50.),
                (23., 61.),
                (25., 50.),
                (25., 65.),
            ] {
                ui.originals[4] = Some(temp);
                ui.originals[3] = Some(humidity);
                ui.render(&mut pixels).unwrap();
            }
        }
    }
}
