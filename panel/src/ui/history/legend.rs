//! CGS1 QAboutPage: the current value is independent of the selected history slot.
use super::{Index, Metric};
use crate::ui::typography::baseline;
use crate::ui::*;

/// Scale geometry: segments run between these edges with a gap between them.
const LEFT: f32 = 36.;
const RIGHT: f32 = 684.;
const GAP: f32 = 6.;
const BAR_Y: f32 = 388.;
const TEXT_Y: f32 = 480.;
/// Centre of the reference row when the reader reaches the end.
pub(crate) const STANDARD_Y: f32 = 668.;

const WHITE: Color32 = Color32::WHITE;
use crate::ui::settings::MUTED;

/// Lays out wrapped text with the given horizontal alignment.
fn aligned(
    p: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    align: egui::Align,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.into(), font, color, width);
    job.halign = align;
    p.layout_job(job)
}

/// The largest font, up to `size`, at which the text wraps into `height` within
/// `width` without breaking a word. Chinese text may break between any glyphs.
fn fitting(p: &Painter, text: &str, size: f32, width: f32, height: f32) -> f32 {
    let mut size = if text.chars().any(|c| c >= '\u{2e80}') {
        size
    } else {
        text.split_whitespace().fold(size, |size, word| {
            widgets::fit_font(p, word, size, width).size
        })
    };
    while size > 12.
        && aligned(
            p,
            text,
            FontId::proportional(size),
            WHITE,
            width,
            egui::Align::LEFT,
        )
        .size()
        .y > height
    {
        size -= 1.;
    }
    size
}

/// Where a value sits on the scale, as a fraction of the whole width. Every band
/// gets an equal share; the open ends are as wide as their neighbours.
fn marker(bands: &[(f64, u32, Key)], value: f64) -> f32 {
    let n = bands.len();
    let Some(i) = bands.iter().position(|b| value <= b.0) else {
        return 1.;
    };
    if n < 2 {
        return 0.5;
    }
    let low = |i: usize| match i {
        0 if bands[0].0 > 0. => 0.,
        0 => 2. * bands[0].0 - bands[1].0,
        _ => bands[i - 1].0,
    };
    let high = if i + 1 < n {
        bands[i].0
    } else {
        2. * low(i) - low(i - 1)
    };
    let fraction = ((value - low(i)) / (high - low(i))).clamp(0., 1.);
    (i as f32 + fraction as f32) / n as f32
}

impl Egui {
    pub(super) fn finish_legend(&self, p: &Painter, bottom: f32, end: f32) {
        let scroll = self.nav.visual_scroll();
        let limit = (bottom + scroll - end).max(0.);
        self.nav.legend_limit.set(limit);
        self.fade_under_header(p, nav::MENU_TOP, scroll);
        self.scroll_indicator(p, end);
    }

    // Keep the live value and scale above, with the selected date clearly
    // separated from them. The standard link must remain the last row.
    pub(super) fn month_details(&self, p: &Painter, mut y: f32) -> f32 {
        if !self.nav.month_legend() {
            return y;
        }
        let Some(s) = self.visible_series() else {
            return y;
        };
        let prefs = &self.nav.screen.prefs;
        let locale = prefs.locale;
        let day = self.nav.cursor;
        let mut line = locale.date(s.label_time(day, prefs, self.simulated), true);
        let count = s.shares(day, prefs.units.china).total;
        if count > 0 {
            let caption = if count == 1 {
                Key::HistoryOneReading
            } else {
                Key::HistoryCount
            };
            line.push_str("   ·   ");
            line.push_str(&locale.text(caption).replace("{n}", &count.to_string()));
        } else if s.slots[day].is_none() {
            line.push_str("   ·   ");
            line.push_str(locale.text(Key::NoMeasurements));
        }
        let row = |y, text: &str| {
            p.text(
                pos2(LEFT, y),
                Align2::LEFT_TOP,
                text,
                widgets::fit_font(p, text, 26., RIGHT - LEFT),
                WHITE,
            );
        };
        row(y, &line);
        y += 40.;
        if let (Metric::Sensor(i @ 0..=2), Some(r)) = (s.metric, s.slots[day]) {
            let units = prefs.units;
            row(
                y,
                &format!(
                    "{} {}   ·   {} {}  {}",
                    locale.text(Key::WebMin),
                    units.format(i, r.min),
                    locale.text(Key::WebMax),
                    units.format(i, r.max),
                    units.localized_label(i, locale)
                ),
            );
            y += 40.;
        }
        let hint = match s.metric {
            Metric::Index(Index::Pmv) => Key::HistoryPmv,
            m if m.uses_shares() => Key::HistoryShare,
            _ => Key::HistoryRange,
        };
        typography::BODY
            .layout(p, locale.text(hint), RIGHT - LEFT, MUTED)
            .paint(p, pos2(LEFT, y))
            + typography::GAP
    }

    pub(super) fn metric_legend(&self, p: &Painter, metric: Metric, key: &str, unit: &str) {
        let locale = self.nav.screen.prefs.locale;
        let units = self.nav.screen.prefs.units;
        let (number, value) = match metric {
            Metric::Index(index) => {
                let value = self.nav.indices.and_then(|v| v.get(index));
                (index.display(value).0, value)
            }
            Metric::Sensor(i) => {
                let m = &self.values[i];
                match m.value {
                    Some(_) => (m.display.clone(), m.value),
                    None => ("--".to_string(), None),
                }
            }
        };
        let china = units.china && matches!(metric, Metric::Sensor(_));
        let (color, level) = match value {
            Some(v) => quality::grade(key, v, china),
            None => (Color32::GRAY, Key::NoData),
        };

        let scroll = self.nav.visual_scroll();
        // Reading: large value with its unit on the same baseline, level on the right.
        let base = 252. - scroll;
        let bar_y = BAR_Y - scroll;
        let digits = p.layout_no_wrap(number, FontId::new(160., din()), color);
        let mut right = LEFT + digits.size().x;
        p.galley(pos2(LEFT, base - baseline(&digits)), digits, color);
        if !unit.is_empty() {
            let g = p.layout_no_wrap(unit.into(), FontId::proportional(36.), color);
            let x = right + 12.;
            right = x + g.size().x;
            p.galley(pos2(x, base - baseline(&g)), g, color);
        }
        if value.is_some() {
            let width = (RIGHT - right - 24.).max(160.);
            let text = locale.text(level);
            let size = fitting(p, text, 36., width, 100.);
            let font = FontId::proportional(size);
            let g = aligned(p, text, font, color, width, egui::Align::RIGHT);
            #[cfg(test)]
            assert!(g.size().y <= 100., "{locale:?}: {level:?}");
            p.galley(
                pos2(RIGHT - g.rect.max.x, 136. - scroll - g.rect.min.y),
                g,
                color,
            );
        }

        // Scale: labels over thin rounded segments, thresholds at their joints.
        let bands = quality::bands(key, china);
        let n = bands.len() as f32;
        let width = (RIGHT - LEFT - GAP * (n - 1.)) / n;
        // One size for the row, up to three lines between reading and scale; a long
        // word may still shrink its own label below the row's floor.
        let label = |b: &(f64, u32, Key)| fitting(p, locale.text(b.2), 24., width + GAP - 4., 66.);
        let row = bands.iter().map(label).fold(24_f32, f32::min).max(18.);
        for (i, &(upper, rgb, name)) in bands.iter().enumerate() {
            let x = LEFT + i as f32 * (width + GAP);
            p.rect_filled(
                Rect::from_min_size(pos2(x, bar_y), vec2(width, 10.)),
                5.,
                quality::color(rgb),
            );
            let font = FontId::proportional(row.min(label(&bands[i])));
            let label = locale.text(name);
            let g = aligned(p, label, font, WHITE, width + GAP - 4., egui::Align::Center);
            #[cfg(test)]
            assert!(g.size().y <= 66., "{locale:?}: {label}");
            let center = x + width * 0.5;
            p.galley(
                pos2(center - g.rect.center().x, bar_y - 58. - g.rect.center().y),
                g,
                Color32::WHITE,
            );
            if upper.is_finite() {
                p.text(
                    pos2(x + width + GAP * 0.5, bar_y + 36.),
                    Align2::CENTER_CENTER,
                    match metric {
                        Metric::Sensor(i) => units.limit(i, upper),
                        Metric::Index(_) => upper.to_string(),
                    },
                    FontId::proportional(26.),
                    WHITE,
                );
            }
        }
        if let Some(v) = value {
            let fraction = marker(bands, v);
            let i = ((fraction * n) as usize).min(bands.len() - 1);
            let x = LEFT + i as f32 * (width + GAP) + (fraction * n - i as f32) * width;
            // Whole pixels keep a sub-unit correction from moving the marker.
            let x = x.clamp(LEFT + 8., RIGHT - 8.).round();
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(x - 8., bar_y - 20.),
                    pos2(x + 8., bar_y - 20.),
                    pos2(x, bar_y - 7.),
                ],
                Color32::WHITE,
                egui::Stroke::NONE,
            ));
        }

        let (reference, info) = match metric {
            Metric::Index(Index::Poa) => ("T/CABEE 011-2021", Key::PoaInfo),
            Metric::Index(Index::Pmv) => ("GB/T 50785-2012", Key::PmvInfo),
            Metric::Sensor(0) => (
                locale.text(if units.china {
                    Key::ChinaStandard
                } else {
                    Key::UsStandard
                }),
                Key::Pm25Info,
            ),
            Metric::Sensor(1) => (locale.text(Key::TvocSource), Key::TvocInfo),
            Metric::Sensor(2) => ("GB/T 18883-2002", Key::Co2Info),
            Metric::Sensor(_) => return, // Separate combined temperature/RH screen.
        };
        let info_y = self.month_details(p, TEXT_Y - scroll);
        let bottom = typography::BODY
            .layout(p, locale.text(info), RIGHT - LEFT, WHITE)
            .paint(p, pos2(LEFT, info_y));
        let standard_y = (bottom + 56.).max(STANDARD_Y - scroll);
        let clickable = metric == Metric::Sensor(0);
        let bounds = p.text(
            pos2(LEFT, standard_y),
            Align2::LEFT_CENTER,
            reference,
            widgets::fit_font(
                p,
                reference,
                28.,
                if clickable { 600. } else { RIGHT - LEFT },
            ),
            MUTED,
        );
        if clickable {
            self.image(p, "enter", bounds.right() + 10., standard_y - 13.);
        }
        self.finish_legend(p, standard_y + 40., STANDARD_Y + 40.);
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
    fn marker_sits_within_its_band() {
        let at = |key, v| marker(quality::bands(key, false), v);
        assert_eq!(at("co2", 500.), 0.125);
        assert_eq!(at("co2", 1000.), 0.25);
        assert_eq!(at("co2", 3500.), 0.875);
        assert_eq!(at("co2", 99999.), 1.);
        assert_eq!(at("pmv", -1.), 2.5 / 7.);
        assert_eq!(at("pmv", -9.), 0.);
        assert_eq!(at("poa", 40.), 0.25);
    }

    #[test]
    fn poa_scale_and_reference_scroll_with_the_full_explanation() {
        let mut ui = Egui::new().unwrap();
        ui.update(&json!({"version":1,"now_ms":90000000,"indices":{"pmv":-1,"poa":85},"sensors":{"co2":{"status":"collecting","value":750}}})).unwrap();
        ui.nav.page = Page::Sensors;
        ui.nav.selected = 2;
        ui.nav.screen.prefs.locale = Locale::Ru;
        tap(&mut ui.nav, 630., 293.);
        tap(&mut ui.nav, 665., 60.);
        assert_eq!(ui.nav.history_metric(), Metric::Index(Index::Poa));
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut frame).unwrap();
        let bg = frame[0];
        for x in [100, 600] {
            assert_ne!(frame[393 * SIDE + x], bg);
            assert_eq!(frame[410 * SIDE + x], bg);
        }
        let limit = ui.nav.vertical_limit();
        assert!(limit > 100.);
        ui.nav.scroll = limit;
        ui.render(&mut frame).unwrap();
        let reference = frame[650 * SIDE..686 * SIDE].to_vec();
        assert!(reference.iter().any(|pixel| *pixel != bg));
        ui.nav.input(Pointer::Down(pos2(350., 400.)));
        ui.nav.input(Pointer::Up(pos2(350., 420.)));
        ui.render(&mut frame).unwrap();
        assert!(reference == frame[670 * SIDE..706 * SIDE]);
    }

    #[test]
    fn changing_pm_standard_preserves_history_and_selected_time() {
        let mut n = Navigation::co2();
        n.selected = 0;
        n.open_history(Window::Month);
        assert_eq!((n.page, n.window), (Page::History, Window::Month));
        n.focus_slot(8);
        let at = n.scroll;
        tap(&mut n, 665., 60.);
        assert_eq!(n.page, Page::Legend);
        n.legend_limit.set(600.);
        n.input(Pointer::Down(pos2(300., 600.)));
        n.input(Pointer::Up(pos2(300., 450.)));
        assert_eq!(n.scroll, 150.);
        tap(&mut n, 180., STANDARD_Y);
        assert_eq!(n.page, Page::Legend);
        n.input(Pointer::Down(pos2(300., 650.)));
        n.input(Pointer::Up(pos2(300., 200.)));
        assert_eq!(n.scroll, 600.);
        tap(&mut n, 180., STANDARD_Y);
        assert_eq!(n.page, Page::Units(View::HistoryStandard));
        tap(&mut n, 300., 160.);
        assert!(n.screen.prefs.units.china);
        for page in [Page::Legend, Page::History] {
            tap(&mut n, 60., 60.);
            assert_eq!(
                (n.page, n.scroll, n.cursor, n.window),
                (
                    page,
                    if page == Page::History { at } else { 600. },
                    8,
                    Window::Month
                )
            );
        }
        tap(&mut n, 60., 60.);
        assert_eq!((n.page, n.selected), (Page::Sensors, 0));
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
                ui.nav.scroll = 0.;
                ui.render(&mut pixels).unwrap();
                let limit = ui.nav.vertical_limit();
                assert!(limit > 0., "{locale:?} {sensor}");
                ui.nav.scroll = limit;
                ui.render(&mut pixels).unwrap();
                assert!((ui.nav.vertical_limit() - limit).abs() < 1.);
                if sensor != 0 {
                    tap(&mut ui.nav, 160., STANDARD_Y);
                    assert_eq!(ui.nav.page, Page::Legend);
                }
            }
        }
    }
}
