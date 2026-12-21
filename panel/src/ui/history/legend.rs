//! CGS1 QAboutPage: the current value is independent of the selected history slot.
use super::{Index, Metric};
use crate::ui::typography::baseline;
use crate::ui::*;
use air_ui::text::{aligned, fitting};

/// The scale runs between these edges.
const LEFT: f32 = 36.;
const RIGHT: f32 = 684.;
const BAR_Y: f32 = 388.;
const TEXT_Y: f32 = 480.;
/// Centre of the reference row when the reader reaches the end.
pub(crate) const STANDARD_Y: f32 = 668.;

const WHITE: Color32 = Color32::WHITE;
use crate::ui::settings::MUTED;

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
    pub(super) fn finish_legend(&self, app: &App, p: &Painter, bottom: f32, end: f32) {
        let scroll = app.visual_scroll();
        let limit = (bottom + scroll - end).max(0.);
        app.navigation.legend_limit.set(limit);
        self.fade_under_header(p, nav::MENU_TOP, scroll);
        self.scroll_indicator(app, p, end);
    }

    // Keep the live value and scale above, with the selected date clearly
    // separated from them. The standard link must remain the last row.
    pub(super) fn month_details(&self, app: &App, p: &Painter, mut y: f32) -> f32 {
        if !app.month_legend() {
            return y;
        }
        let Some(s) = app.visible_series() else {
            return y;
        };
        let prefs = &app.screen.prefs;
        let locale = prefs.locale;
        let day = app.history.cursor;
        let mut line = locale.date(s.label_time(day, prefs, app.station.simulated), true);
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
        if let (Metric::Sensor(sensor @ (Sensor::Pm25 | Sensor::Tvoc | Sensor::Co2)), Some(r)) =
            (s.metric, s.slots[day])
        {
            let units = prefs.units;
            row(
                y,
                &format!(
                    "{} {}   ·   {} {}  {}",
                    locale.text(Key::WebMin),
                    units.format(sensor, r.min),
                    locale.text(Key::WebMax),
                    units.format(sensor, r.max),
                    units.localized_label(sensor, locale)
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

    pub(super) fn metric_legend(
        &self,
        app: &App,
        p: &Painter,
        metric: Metric,
        key: &str,
        unit: &str,
    ) {
        let locale = app.screen.prefs.locale;
        let units = app.screen.prefs.units;
        let (number, value) = match metric {
            Metric::Index(index) => {
                let value = app.sensors.indices.and_then(|v| v.get(index));
                (index.display(value).0, value)
            }
            Metric::Sensor(sensor) => {
                let m = &app.station.values[crate::card(sensor)];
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

        let scroll = app.visual_scroll();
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
        let bands: Vec<_> = bands
            .iter()
            .map(|&(upper, rgb, name)| air_ui::widget::Band {
                color: quality::color(rgb),
                name: locale.text(name),
                limit: upper.is_finite().then(|| match metric {
                    Metric::Sensor(sensor) => units.limit(sensor, upper),
                    Metric::Index(_) => upper.to_string(),
                }),
            })
            .collect();
        air_ui::widget::Scale {
            left: LEFT,
            right: RIGHT,
            y: bar_y,
            bands: &bands,
            marker: value.map(|v| marker(quality::bands(key, china), v)),
        }
        .paint(p);

        let (reference, info) = match metric {
            Metric::Index(Index::Poa) => ("T/CABEE 011-2021", Key::PoaInfo),
            Metric::Index(Index::Pmv) => ("GB/T 50785-2012", Key::PmvInfo),
            Metric::Sensor(Sensor::Pm25) => (
                locale.text(if units.china {
                    Key::ChinaStandard
                } else {
                    Key::UsStandard
                }),
                Key::Pm25Info,
            ),
            Metric::Sensor(Sensor::Tvoc) => (locale.text(Key::TvocSource), Key::TvocInfo),
            Metric::Sensor(Sensor::Co2) => ("GB/T 18883-2002", Key::Co2Info),
            Metric::Sensor(_) => return, // Separate combined temperature/RH screen.
        };
        let info_y = self.month_details(app, p, TEXT_Y - scroll);
        let bottom = typography::BODY
            .layout(p, locale.text(info), RIGHT - LEFT, WHITE)
            .paint(p, pos2(LEFT, info_y));
        let standard_y = (bottom + 56.).max(STANDARD_Y - scroll);
        let clickable = metric == Metric::Sensor(Sensor::Pm25);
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
        self.finish_legend(app, p, standard_y + 40., STANDARD_Y + 40.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::geometry::point;
    use crate::{
        history::Window,
        locale::Locale,
        touch::Pointer,
        units::{View, VocUnit},
    };
    use serde_json::json;

    fn tap(nav: &mut App, x: f32, y: f32) {
        nav.input(Pointer::Down(point(x, y)));
        nav.input(Pointer::Up(point(x, y)));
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
        let mut ui = Preview::new().unwrap();
        ui.app.observe(&json!({"version":1,"now_ms":90000000,"indices":{"pmv":-1,"poa":85},"sensors":{"co2":{"status":"collecting","value":750}}})).unwrap();
        ui.app.navigation.page = Page::Sensors;
        ui.app.navigation.selected = 2;
        ui.app.screen.prefs.locale = Locale::Ru;
        tap(&mut ui.app, 630., 293.);
        tap(&mut ui.app, 665., 60.);
        assert_eq!(ui.app.history_metric(), Metric::Index(Index::Poa));
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut frame).unwrap();
        let bg = frame[0];
        for x in [100, 600] {
            assert_ne!(frame[393 * SIDE + x], bg);
            assert_eq!(frame[410 * SIDE + x], bg);
        }
        let limit = ui.app.vertical_limit();
        assert!(limit > 100.);
        ui.app.navigation.scroll = limit;
        ui.render(&mut frame).unwrap();
        let reference = frame[650 * SIDE..686 * SIDE].to_vec();
        assert!(reference.iter().any(|pixel| *pixel != bg));
        ui.app.input(Pointer::Down(point(350., 400.)));
        ui.app.input(Pointer::Up(point(350., 420.)));
        ui.render(&mut frame).unwrap();
        assert!(reference == frame[670 * SIDE..706 * SIDE]);
    }

    #[test]
    fn changing_pm_standard_preserves_history_and_selected_time() {
        let mut n = App::co2();
        n.navigation.selected = 0;
        n.open_history(Window::Month);
        assert_eq!(
            (n.navigation.page, n.history.window),
            (Page::History, Window::Month)
        );
        n.focus_slot(8);
        let at = n.navigation.scroll;
        tap(&mut n, 665., 60.);
        assert_eq!(n.navigation.page, Page::Legend);
        n.navigation.legend_limit.set(600.);
        n.input(Pointer::Down(point(300., 600.)));
        n.input(Pointer::Up(point(300., 450.)));
        assert_eq!(n.navigation.scroll, 150.);
        tap(&mut n, 180., STANDARD_Y);
        assert_eq!(n.navigation.page, Page::Legend);
        n.input(Pointer::Down(point(300., 650.)));
        n.input(Pointer::Up(point(300., 200.)));
        assert_eq!(n.navigation.scroll, 600.);
        tap(&mut n, 180., STANDARD_Y);
        assert_eq!(n.navigation.page, Page::Units(View::HistoryStandard));
        tap(&mut n, 300., 160.);
        assert!(n.screen.prefs.units.china);
        for page in [Page::Legend, Page::History] {
            tap(&mut n, 60., 60.);
            assert_eq!(
                (
                    n.navigation.page,
                    n.navigation.scroll,
                    n.history.cursor,
                    n.history.window
                ),
                (
                    page,
                    if page == Page::History { at } else { 600. },
                    8,
                    Window::Month
                )
            );
        }
        tap(&mut n, 60., 60.);
        assert_eq!(
            (n.navigation.page, n.navigation.selected),
            (Page::Sensors, 0)
        );
        assert!(n.screen.prefs.units.china);
    }

    #[test]
    fn all_sensor_legends_fit_and_only_pm_links_to_standard() {
        let mut ui = Preview::new().unwrap();
        ui.app
            .observe(&json!({"version":1,"now_ms":90000000,"sensors":{
                "pm25":{"status":"collecting","value":35.},
                "tvoc":{"status":"collecting","value":335.},
                "co2":{"status":"collecting","value":1075.}
            }}))
            .unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.app.navigation.page = Page::Legend;
        for locale in Locale::ALL {
            ui.app.screen.prefs.locale = locale;
            for (sensor, china, unit) in [
                (0, false, VocUnit::Ppb),
                (0, true, VocUnit::Ppb),
                (1, false, VocUnit::Ppb),
                (1, false, VocUnit::Ppm),
                (1, false, VocUnit::MgM3),
                (2, false, VocUnit::Ppb),
            ] {
                ui.app.navigation.selected = sensor;
                ui.app.screen.prefs.units.china = china;
                ui.app.screen.prefs.units.tvoc = unit;
                ui.app.navigation.scroll = 0.;
                ui.render(&mut pixels).unwrap();
                let limit = ui.app.vertical_limit();
                assert!(limit > 0., "{locale:?} {sensor}");
                ui.app.navigation.scroll = limit;
                ui.render(&mut pixels).unwrap();
                assert!((ui.app.vertical_limit() - limit).abs() < 1.);
                if sensor != 0 {
                    tap(&mut ui.app, 160., STANDARD_Y);
                    assert_eq!(ui.app.navigation.page, Page::Legend);
                }
            }
        }
    }
}
