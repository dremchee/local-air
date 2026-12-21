mod month;
use crate::locale::Key;
use crate::ui::segments::Segments;
use crate::ui::*;
use history::{Metric, Series, Window};

const SHADE_TOP: usize = 285;
const SHADE_BOTTOM: usize = 590;
const WHITE: Color32 = Color32::WHITE;

fn center(p: &Painter, x: f32, y: f32, size: f32, text: &str, color: Color32) {
    p.text(
        pos2(x, y),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}
fn pill(p: &Painter, x: f32, top: f32, bottom: f32, width: f32, corner: f32, color: Color32) {
    air_ui::widget::chart::Capsule {
        x,
        top,
        bottom,
        radius: width / 2.,
        corner,
    }
    .paint(p, color);
}

impl Egui {
    pub(in crate::ui) fn history_controls(&self, p: &Painter) {
        let metric = self.app.history_metric();
        let locale = self.app.screen.prefs.locale;
        let legend = self.app.navigation.page == Page::Legend;
        let units = self.app.screen.prefs.units;
        let header = if legend { &self.fixed_header() } else { p };
        if legend
            && matches!(
                metric,
                Metric::Sensor(Sensor::Humidity | Sensor::Temperature)
            )
        {
            self.comfort_page(p, header);
            return;
        }
        let (key, name, unit) = match metric {
            Metric::Sensor(sensor) => (
                sensor.key(),
                crate::sensor::name(sensor),
                units.localized_label(sensor, locale),
            ),
            Metric::Index(index) => (index.key(), index.label(), ""),
        };
        let title = if legend {
            Key::MetricHelp
        } else {
            Key::History
        };
        let title = format!("{} · {}", locale.text(title), locale.text(name));
        let label = air_ui::widget::Header::new(&title, self.icon("back"))
            .large()
            .width(if legend { 540. } else { 470. })
            .paint(header);
        if metric == Metric::Sensor(Sensor::Co2) {
            header.text(
                pos2(label.right(), 67.),
                Align2::LEFT_CENTER,
                "2",
                FontId::proportional(20.),
                WHITE,
            );
        }
        if legend {
            self.metric_legend(p, metric, key, unit);
            return;
        }
        air_ui::widget::InfoButton::paint(p);
        let win = self.app.history.window;
        self.segments(p, Segments::History, win == Window::Month, 0.);
    }

    /// Scrolled columns and their times sink into a shadow at the left edge.
    pub(in crate::ui) fn shade_history(&self, frame: &mut [crate::Pixel]) {
        #[cfg(feature = "gpu-bench")]
        if self.engine.gpu_history() {
            return;
        }
        if self.app.navigation.page != Page::History
            || self.app.history.window == Window::Month
            || self.app.screen.mode != crate::screen::Mode::Active
            || self.app.power != crate::system::Power::Closed
            || self.app.visible_series().is_none_or(|s| s.bounds.is_none())
        {
            return;
        }
        let strength = self.app.visual_scroll() / crate::ui::strip::SHADE as f32;
        crate::ui::strip::shade_left_edge(
            frame,
            SHADE_TOP,
            SHADE_BOTTOM - SHADE_TOP,
            strength,
            crate::ui::layers::PANEL_BACKGROUND,
        );
    }

    pub(in crate::ui) fn history_page(&self, p: &Painter) {
        // A moving period switch is composed from cached pixels.
        if self.gpu_active() || (self.history_header().is_none() && !self.use_history_controls()) {
            self.history_controls(p);
        }
        if self.app.navigation.page == Page::Legend {
            return;
        }
        let prefs = &self.app.screen.prefs;
        let locale = prefs.locale;
        let Some(s) = self.app.visible_series() else {
            center(
                p,
                360.,
                330.,
                30.,
                locale.text(if self.app.history.loading {
                    Key::HistoryLoading
                } else {
                    Key::HistoryUnavailable
                }),
                color::variant::MUTED_CHART,
            );
            return;
        };
        if s.bounds.is_none() {
            center(
                p,
                360.,
                329.,
                32.,
                locale.text(Key::NoMeasurements),
                color::variant::MUTED_CHART,
            );
            return;
        };
        let layout = self.app.history.layout();
        if self.gpu_history() {
            s.column_parts(
                layout,
                self.app.visual_scroll(),
                self.app.history.cursor,
                prefs.units,
                |x, top, bottom, radius, corner, [b, g, r, _]| {
                    pill(
                        p,
                        x as f32,
                        top as f32,
                        bottom as f32,
                        (radius * 2) as f32,
                        corner as f32,
                        Color32::from_rgb(r, g, b),
                    );
                },
            );
        }
        let current = self.app.history.cursor;
        let win = s.window;
        let metric = s.metric;
        let key = metric.key().expect("verified history metric");
        let units = prefs.units;
        let t = s.label_time(current, prefs, self.app.station.simulated);
        let daily = win == Window::Month;
        let date = locale.date(t, true);
        let when = if daily {
            date
        } else {
            let time = prefs.clock.localized_time(locale, t.hour(), t.minute());
            if !self.app.station.simulated && prefs.clock.repeated(t) {
                format!(
                    "{date}   {time}   {}",
                    crate::datetime::gmt(t.offset().whole_minutes())
                )
            } else {
                format!("{date}   {time}")
            }
        };
        if daily {
            self.month_chart(p, s, &when);
        } else {
            let muted = color::variant::MUTED_CHART;
            center(p, 360., 139., 28., &when, muted);
            let value = s.slots[current].map(|r| r.max);
            let text = match (value, metric) {
                (Some(n), Metric::Sensor(sensor)) => units.format(sensor, n),
                (Some(n), Metric::Index(_)) => format!("{n:.0}"),
                _ => "--".to_owned(),
            };
            p.text(
                pos2(360., 192.),
                Align2::CENTER_CENTER,
                text,
                FontId::new(60., din()),
                value
                    .map(|v| quality::grade(key, v, units.china).0)
                    .unwrap_or(muted),
            );
            if let Metric::Sensor(sensor) = metric {
                center(
                    p,
                    360.,
                    242.,
                    27.,
                    units.localized_label(sensor, locale),
                    muted,
                );
            }
        }
        let scroll = self.app.visual_scroll();
        // Leave room for translated dates, the selected day and 12-hour labels.
        let day_stride = (90. / layout.width).ceil() as usize;
        let hour_stride = [1, 2, 3, 4]
            .into_iter()
            .find(|&hours| hours as f32 * 4. * layout.width >= 94.)
            .unwrap_or(4);
        for n in 0..s.slots.len() {
            let x = layout.center(n, scroll);
            if !(43.0..=677.0).contains(&x) {
                continue;
            }
            let selected = n == current;
            if daily
                && !selected
                && (!(s.slots.len() - 1 - n).is_multiple_of(day_stride)
                    || n.abs_diff(current) as f32 * layout.width < 80.)
            {
                continue;
            }
            let t = s.label_time(n, prefs, self.app.station.simulated);
            let half_hour =
                prefs.clock.h24 && layout.width >= 47. && (30..45).contains(&t.minute());
            if daily || half_hour || (t.minute() < 15 && t.hour().is_multiple_of(hour_stride)) {
                let tick = if daily {
                    if n == 29 {
                        let today = locale.text(Key::Today);
                        p.text(
                            pos2(x, 570.),
                            Align2::CENTER_CENTER,
                            today,
                            widgets::fit_font(p, today, 24., 84.),
                            if selected {
                                WHITE
                            } else {
                                color::variant::MUTED_CHART
                            },
                        );
                        continue;
                    } else {
                        locale.date(t, false)
                    }
                } else {
                    if prefs.clock.h24 {
                        format!("{:02}:{:02}", t.hour(), t.minute())
                    } else {
                        let period = locale.text(if t.hour() < 12 { Key::Am } else { Key::Pm });
                        let hour = (t.hour() + 11) % 12 + 1;
                        if locale.chinese() {
                            format!("{period} {hour}")
                        } else {
                            format!("{hour} {period}")
                        }
                    }
                };
                center(
                    p,
                    x,
                    if daily { 570. } else { 567. },
                    if daily { 24. } else { 25. },
                    &tick,
                    if selected {
                        WHITE
                    } else {
                        color::variant::MUTED_CHART
                    },
                );
            }
        }
        if daily {
            // Keep the first full day readable while hinting at adjacent days.
            if metric.uses_shares() {
                strip::paint_edge_shade(p, scroll, 305, SHADE_BOTTOM, 0., layout.width.min(40.));
            }
            strip::paint_edge_shade(
                p,
                layout.max_scroll() - scroll,
                305,
                SHADE_BOTTOM,
                SIDE as f32,
                -layout.width.min(40.),
            );
        } else if self.gpu_history() {
            strip::paint_left_shade(p, scroll, SHADE_TOP, SHADE_BOTTOM);
        }
    }
}

#[cfg(test)]
mod tests;
