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

/// Copy the clock and display policy once so an HTTP worker can read an archive
/// without borrowing the live UI or changing the LCD's selected graph.
#[derive(Clone, Copy)]
pub(crate) struct Query {
    pub prefs: crate::screen::Preferences,
    pub now_ms: i64,
    history_display: bool,
    history_day_offset: bool,
    history_day_starts: bool,
    simulated: bool,
}

impl Query {
    // Rendering a swipe only checks this cheap key and today's endpoints.
    // Calculate all 31 midnight instants once per request and validate the echo.
    fn calendar(&self, window: Window) -> Option<(u8, i64)> {
        let p = &self.prefs;
        (window == Window::Month
            && self.history_day_starts
            && p.clock.valid()
            && (p.clock.zone != crate::datetime::Clock::default().zone || p.correction != 0))
            .then_some((p.clock.zone, p.correction))
    }

    fn day_starts(&self, window: Window) -> Option<[i64; 31]> {
        let (_, correction) = self.calendar(window)?;
        self.prefs.clock.day_starts(self.now_ms / 1000, correction)
    }

    fn day_offset_s(&self, window: Window) -> Option<i64> {
        if window != Window::Month || !self.history_day_offset || self.calendar(window).is_some() {
            return None;
        }
        let p = &self.prefs;
        let shift =
            i64::from(p.clock.offset_seconds(self.now_ms / 1000 + p.correction)) + p.correction;
        // A date-only correction changes the label, but not the UTC boundary.
        // Leave the original Moscow request unchanged for the default profile.
        (shift != 10800).then_some(shift % 86400)
    }

    pub fn history_path(&self, window: Window) -> String {
        let base = if self.history_display {
            "v1/history/display"
        } else {
            "v1/history"
        };
        if let Some(starts) = self.day_starts(window) {
            let seconds = starts.map(|t| t.to_string()).join(",");
            return format!("{base}/30d?day_starts_s={seconds}");
        }
        match self.day_offset_s(window) {
            Some(offset) => format!("{base}/30d?day_offset_s={offset}"),
            None => format!("{base}/{}", window.name()),
        }
    }

    pub(crate) fn series(&self, data: &Value, window: Window, metric: Metric) -> Result<Series> {
        if self.history_display && data["offsets_applied"] != true {
            return Err("expected measurement-time history".into());
        }
        let mut series = Series::for_metric(data, window, metric, self.simulated)?;
        series.calendar = self.calendar(series.window);
        if series.day_offset_s != self.day_offset_s(series.window)
            || series.day_starts_s != self.day_starts(series.window)
            || series.calendar.is_some() != series.day_starts_s.is_some()
        {
            return Err("history uses a different calendar".into());
        }
        let offsets = self.prefs.offsets;
        if matches!(metric, Metric::Sensor(_)) && data["offsets_applied"] != true {
            series.legacy_offsets = Some(offsets);
        }
        let correction = match metric {
            Metric::Sensor(sensor)
                if series.legacy_offsets.is_some() && offsets.set_for(crate::card(sensor)) =>
            {
                Some(crate::card(sensor))
            }
            _ => None,
        };
        if let Some(i) = correction {
            if let Some(averages) = &mut series.averages {
                for value in averages.iter_mut().flatten() {
                    *value = offsets.apply(i, *value);
                }
            }
            for range in series
                .slots
                .iter_mut()
                .flatten()
                .chain(series.bounds.iter_mut())
            {
                range.min = offsets.apply(i, range.min);
                range.max = offsets.apply(i, range.max);
            }
        }
        Ok(series)
    }
}

impl Egui {
    pub(crate) fn archive_query(&self) -> Query {
        Query {
            prefs: self.app.screen.prefs,
            now_ms: self.now_ms,
            history_display: self.history_display,
            history_day_offset: self.history_day_offset,
            history_day_starts: self.history_day_starts,
            simulated: self.simulated,
        }
    }

    pub fn history_path(&self, window: Window) -> String {
        self.archive_query().history_path(window)
    }

    /// Both tabs derive from 15-minute archive slots, including today's range.
    pub fn history_request(&self) -> Option<Window> {
        if self.app.navigation.page != Page::History || self.app.screen.clock_unavailable {
            return None;
        }
        let query = self.archive_query();
        if self.visible_series().is_some_and(|s| {
            s.day_offset_s == query.day_offset_s(s.window)
                // A manual clock correction can put midnight between two quarters.
                && s.calendar == query.calendar(s.window)
                && match &s.day_starts_s {
                    Some(starts) => (starts[29]..starts[30]).contains(&(self.now_ms / 1000)),
                    None => s.window != Window::Month
                        || (self.now_ms + s.offset).div_euclid(s.window.step())
                            == (s.end + s.offset).div_euclid(s.window.step())
                }
                && self.history_quarter() == s.loaded_ms.div_euclid(Window::Day.step())
        }) {
            return None;
        }
        Some(self.app.history.window)
    }

    /// The station and panel identify the same UTC quarter, regardless of zone.
    pub fn history_quarter(&self) -> i64 {
        self.now_ms.div_euclid(Window::Day.step())
    }

    pub fn set_history(&mut self, data: &Value) -> Result<()> {
        let metric = self.app.history_metric();
        let series = self
            .archive_query()
            .series(data, self.app.history.window, metric)?;
        if self.series_session != self.app.history.session() {
            self.clear_history();
        }
        let current = &mut self.series[self.app.history.window as usize];
        if let Some(prev) = current.as_ref().filter(|s| {
            s.window == series.window
                && s.metric == series.metric
                && s.day_offset_s == series.day_offset_s
                && s.calendar == series.calendar
        }) {
            // Retain the physical timestamp under the user's finger across a slot change.
            if self.app.history.cursor + 1 < series.slots.len() {
                let index = if let (Some(new), Some(old)) =
                    (&series.day_starts_s, &prev.day_starts_s)
                {
                    new[..30]
                        .partition_point(|&start| start <= old[self.app.history.cursor])
                        .saturating_sub(1) as i64
                } else {
                    let shift = (series.end - prev.end) / series.window.step();
                    (self.app.history.cursor as i64 - shift).clamp(0, series.slots.len() as i64 - 1)
                };
                // Keep the selected instant at its screen X as slots age out.
                // The device applies updates between gestures, so neither the
                // finger origin nor a running coast can undo this translation.
                let shift = index as f32 - self.app.history.cursor as f32;
                let layout = self.app.history.layout();
                self.app.navigation.scroll = (self.app.navigation.scroll + shift * layout.width)
                    .clamp(0., layout.max_scroll());
                self.app.focus_slot(index as usize);
            }
        } else if let Some(last) = series.slots.iter().rposition(Option::is_some) {
            self.app.focus_slot(last);
        }
        *current = Some(series);
        Ok(())
    }

    pub fn clear_history(&mut self) {
        self.series = [None, None];
        self.series_session = self.app.history.session();
    }

    pub fn clear_history_window(&mut self) {
        self.series[self.app.history.window as usize] = None;
    }

    pub(in crate::ui) fn visible_series(&self) -> Option<&Series> {
        if self.series_session != self.app.history.session() {
            return None;
        }
        self.series[self.app.history.window as usize]
            .as_ref()
            .filter(|s| {
                s.metric == self.app.history_metric()
                    && s.window == self.app.history.window
                    && s.legacy_offsets
                        .is_none_or(|o| o == self.app.screen.prefs.offsets)
            })
    }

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
            || self.visible_series().is_none_or(|s| s.bounds.is_none())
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
        let Some(s) = self.visible_series() else {
            center(
                p,
                360.,
                330.,
                30.,
                locale.text(if self.history_loading {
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
        let t = s.label_time(current, prefs, self.simulated);
        let daily = win == Window::Month;
        let date = locale.date(t, true);
        let when = if daily {
            date
        } else {
            let time = prefs.clock.localized_time(locale, t.hour(), t.minute());
            if !self.simulated && prefs.clock.repeated(t) {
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
            let t = s.label_time(n, prefs, self.simulated);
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
