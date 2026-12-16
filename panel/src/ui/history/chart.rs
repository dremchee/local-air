use crate::locale::Key;
use crate::ui::segments::Segments;
use crate::ui::*;
use history::{Metric, Series, Window};

const WHITE: Color32 = Color32::WHITE;
const GREY: Color32 = Color32::from_rgb(155, 156, 170);

fn center(p: &Painter, x: f32, y: f32, size: f32, text: &str, color: Color32) {
    p.text(
        pos2(x, y),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}
fn pill(p: &Painter, x: f32, top: f32, bottom: f32, width: f32, color: Color32) {
    p.rect_filled(
        Rect::from_min_max(pos2(x - width / 2., top), pos2(x + width / 2., bottom)),
        width / 2.,
        color,
    );
}

impl Egui {
    // Rendering a swipe only checks this cheap key and today's endpoints.
    // Calculate all 31 midnight instants once per request and validate the echo.
    fn calendar(&self, window: Window) -> Option<(u8, i64)> {
        let p = &self.nav.screen.prefs;
        (window == Window::Month
            && self.history_day_starts
            && p.clock.valid()
            && (p.clock.zone != crate::datetime::Clock::default().zone || p.correction != 0))
            .then_some((p.clock.zone, p.correction))
    }

    fn day_starts(&self, window: Window) -> Option<[i64; 31]> {
        let (_, correction) = self.calendar(window)?;
        self.nav
            .screen
            .prefs
            .clock
            .day_starts(self.now_ms / 1000, correction)
    }

    fn day_offset_s(&self, window: Window) -> Option<i64> {
        if window != Window::Month || !self.history_day_offset || self.calendar(window).is_some() {
            return None;
        }
        let p = &self.nav.screen.prefs;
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

    /// Both tabs derive from 15-minute archive slots, including today's range.
    pub fn history_request(&self) -> Option<Window> {
        if self.nav.page != Page::History || self.nav.screen.clock_unavailable {
            return None;
        }
        if self.visible_series().is_some_and(|s| {
            s.day_offset_s == self.day_offset_s(s.window)
                // A manual clock correction can put midnight between two quarters.
                && s.calendar == self.calendar(s.window)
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
        Some(self.nav.window)
    }

    /// The station and panel identify the same UTC quarter, regardless of zone.
    pub fn history_quarter(&self) -> i64 {
        self.now_ms.div_euclid(Window::Day.step())
    }

    pub fn set_history(&mut self, data: &Value) -> Result<()> {
        let metric = self.nav.history_metric();
        if self.history_display && data["offsets_applied"] != true {
            return Err("expected measurement-time history".into());
        }
        let mut series = Series::for_metric(data, self.nav.window, metric, self.simulated)?;
        series.calendar = self.calendar(series.window);
        if series.day_offset_s != self.day_offset_s(series.window)
            || series.day_starts_s != self.day_starts(series.window)
            || series.calendar.is_some() != series.day_starts_s.is_some()
        {
            return Err("history uses a different calendar".into());
        }
        let offsets = self.nav.screen.prefs.offsets;
        if matches!(metric, Metric::Sensor(_)) && data["offsets_applied"] != true {
            series.legacy_offsets = Some(offsets);
        }
        let correction = match metric {
            Metric::Sensor(i) if series.legacy_offsets.is_some() && offsets.set_for(i) => Some(i),
            _ => None,
        };
        if let Some(i) = correction {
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
        if self.series_session != self.nav.history_session() {
            self.clear_history();
        }
        let current = &mut self.series[self.nav.window as usize];
        if let Some(prev) = current.as_ref().filter(|s| {
            s.window == series.window
                && s.metric == series.metric
                && s.day_offset_s == series.day_offset_s
                && s.calendar == series.calendar
        }) {
            // Retain the physical timestamp under the user's finger across a slot change.
            if self.nav.cursor + 1 < series.slots.len() {
                let index =
                    if let (Some(new), Some(old)) = (&series.day_starts_s, &prev.day_starts_s) {
                        new[..30]
                            .partition_point(|&start| start <= old[self.nav.cursor])
                            .saturating_sub(1) as i64
                    } else {
                        let shift = (series.end - prev.end) / series.window.step();
                        (self.nav.cursor as i64 - shift).clamp(0, series.slots.len() as i64 - 1)
                    };
                // Keep the selected instant at its screen X as slots age out.
                // The device applies updates between gestures, so neither the
                // finger origin nor a running coast can undo this translation.
                let shift = index as f32 - self.nav.cursor as f32;
                self.nav.scroll = (self.nav.scroll + shift * series.window.width())
                    .clamp(0., series.window.max_scroll());
                self.nav.focus_slot(index as usize);
            }
        } else if let Some(last) = series.slots.iter().rposition(Option::is_some) {
            self.nav.focus_slot(last);
        }
        *current = Some(series);
        Ok(())
    }

    pub fn clear_history(&mut self) {
        self.series = [None, None];
        self.series_session = self.nav.history_session();
    }

    pub fn clear_history_window(&mut self) {
        self.series[self.nav.window as usize] = None;
    }

    pub(in crate::ui) fn visible_series(&self) -> Option<&Series> {
        if self.series_session != self.nav.history_session() {
            return None;
        }
        self.series[self.nav.window as usize].as_ref().filter(|s| {
            s.metric == self.nav.history_metric()
                && s.window == self.nav.window
                && s.legacy_offsets
                    .is_none_or(|o| o == self.nav.screen.prefs.offsets)
        })
    }

    pub(in crate::ui) fn history_controls(&self, p: &Painter) {
        let metric = self.nav.history_metric();
        let locale = self.nav.screen.prefs.locale;
        let legend = self.nav.page == Page::Legend;
        let units = self.nav.screen.prefs.units;
        self.image(p, "back", 30., 30.);
        if legend && matches!(metric, Metric::Sensor(3 | 4)) {
            self.comfort_page(p);
            return;
        }
        let (key, name, unit) = match metric {
            Metric::Sensor(i) => (KEYS[i], NAMES[i], units.localized_label(i, locale)),
            Metric::Index(index) => (index.key(), index.label(), ""),
        };
        let title = if legend {
            Key::MetricHelp
        } else {
            Key::History
        };
        let title = format!("{} · {}", locale.text(title), locale.text(name));
        let label = p.text(
            pos2(130., 60.),
            Align2::LEFT_CENTER,
            &title,
            widgets::fit_font(p, &title, 31., if legend { 540. } else { 470. }),
            WHITE,
        );
        if metric == Metric::Sensor(2) {
            p.text(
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
        p.circle_filled(pos2(665., 60.), 20., WHITE);
        p.circle_filled(pos2(665., 60.), 17., Color32::from_rgb(15, 17, 37));
        center(p, 665., 60., 28., "i", WHITE);
        let win = self.nav.window;
        self.segments(p, Segments::History, win == Window::Month, 0.);
    }

    pub(in crate::ui) fn history_page(&self, p: &Painter) {
        if !self.use_history_controls() {
            self.history_controls(p);
        }
        if self.nav.page == Page::Legend {
            return;
        }
        let prefs = &self.nav.screen.prefs;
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
                GREY,
            );
            return;
        };
        if s.bounds.is_none() {
            center(p, 360., 329., 32., locale.text(Key::NoMeasurements), GREY);
            return;
        };
        let current = self.nav.cursor;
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
        center(p, 360., 139., 28., &when, GREY);
        if let Metric::Sensor(i) = metric {
            center(p, 360., 242., 27., units.localized_label(i, locale), GREY);
        }
        let color = |n| quality::grade(key, n, units.china).0;
        let number = |x, align, v: Option<f64>| {
            let text = match v {
                Some(n) => match metric {
                    Metric::Sensor(i) => units.format(i, n),
                    Metric::Index(_) => format!("{n:.0}"),
                },
                None => "--".to_string(),
            };
            p.text(
                pos2(x, 192.),
                align,
                text,
                FontId::new(60., din()),
                v.map(color).unwrap_or(GREY),
            );
        };
        let sample = s.slots[current];
        if daily {
            number(333., Align2::RIGHT_CENTER, sample.map(|r| r.max));
            pill(p, 360., 174., 210., 2., GREY);
            number(387., Align2::LEFT_CENTER, sample.map(|r| r.min));
        } else {
            number(360., Align2::CENTER_CENTER, sample.map(|r| r.max));
        }
        for n in 0..s.slots.len() {
            let x = win.center(n, self.nav.scroll.round());
            if !(43.0..=677.0).contains(&x) {
                continue;
            }
            let selected = n == current;
            let t = s.label_time(n, prefs, self.simulated);
            if daily || t.minute() < 15 {
                let tick = if daily {
                    if n == 29 {
                        locale.text(Key::Today).into()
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
                center(p, x, 567., 25., &tick, if selected { WHITE } else { GREY });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn history_negotiates_sample_corrections_and_never_reapplies_them() {
        let mut ui = Egui::new().unwrap();
        let mut state = json!({"version":1,"now_ms":90000000,"sensors":{}});
        let mut data = json!({"window":"24h","now_ms":90000000,"end_ms":90000000,"simulated":false,"step_ms":900000,"sensors":{"co2":vec![600.;96]}});
        ui.update(&state).unwrap();
        ui.nav.open_history(Window::Day);
        ui.set_history(&data).unwrap();
        ui.nav.screen.prefs.offsets.0[2].milli = 50_000;
        assert_eq!(ui.history_request(), Some(Window::Day));
        ui.set_history(&data).unwrap();
        assert_eq!(ui.visible_series().unwrap().bounds.unwrap().min, 650.);
        state["history_display"] = json!(true);
        ui.update(&state).unwrap();
        assert!(ui.visible_series().is_none());
        assert_eq!(ui.history_path(Window::Day), "v1/history/display/24h");
        assert_eq!(ui.history_path(Window::Month), "v1/history/display/30d");
        assert!(ui.set_history(&data).is_err());
        data["offsets_applied"] = json!(true);
        ui.set_history(&data).unwrap();
        ui.nav.screen.prefs.offsets.0[2].milli = -40_000;
        assert_eq!(ui.history_request(), None);
        assert_eq!(ui.visible_series().unwrap().bounds.unwrap().min, 600.);
        state["history_display"] = json!(false);
        ui.update(&state).unwrap();
        assert_eq!(ui.history_request(), Some(Window::Day));
        ui.set_history(&data).unwrap();
        assert_eq!(ui.visible_series().unwrap().bounds.unwrap().min, 600.);
    }

    #[test]
    fn quarter_rollover_preserves_visible_position_and_keeps_empty_slots() {
        let mut ui = Egui::new().unwrap();
        let state = |now| json!({"version":1,"now_ms":now,"sensors":{}});
        let data = |now| {
            json!({"window":"24h","now_ms":now,"end_ms":now,
            "simulated":false,"step_ms":900000,"sensors":{"co2":vec![Value::Null;96]}})
        };
        for (index, scroll) in [
            (88, Window::Day.max_scroll()),
            (35, 680.5),
            (0, 0.),
            (95, Window::Day.max_scroll()),
        ] {
            ui.clear_history();
            ui.nav.open_history(Window::Day);
            ui.update(&state(90_000_000)).unwrap();
            let mut first = data(90_000_000);
            first["sensors"]["co2"][95] = json!(750);
            ui.set_history(&first).unwrap();
            ui.nav.scroll = scroll;
            ui.nav.focus_slot(index);
            let x = Window::Day.center(index, ui.nav.scroll);
            let stamp = ui.visible_series().unwrap().time(index);
            ui.update(&state(90_900_000)).unwrap();
            let mut next = data(90_900_000);
            next["sensors"]["co2"][94] = json!(750);
            ui.set_history(&next).unwrap();
            let series = ui.visible_series().unwrap();
            assert_eq!(series.slots.len(), 96);
            assert_eq!(Window::Day.center(ui.nav.cursor, ui.nav.scroll), x);
            assert!(series.slots[ui.nav.cursor].is_none());
            if index == 95 || index == 0 {
                assert_eq!(ui.nav.cursor, index);
            } else {
                assert_eq!(series.time(ui.nav.cursor), stamp);
            }
        }
    }

    #[test]
    fn history_caches_per_quarter_and_preserves_selected_time() {
        let mut ui = Egui::new().unwrap();
        let mut state = json!({"version":1,"now_ms":90000000,"sensors":{}});
        ui.update(&state).unwrap();
        ui.nav.open_history(Window::Day);
        let mut data = json!({"window":"24h","now_ms":90000000,"end_ms":90000000,"simulated":false,"step_ms":900000,"sensors":{"co2":vec![Value::Null;96]}});
        data["sensors"]["co2"][82] = json!(1060);
        ui.set_history(&data).unwrap();
        assert_eq!(ui.nav.cursor, 82);
        assert_eq!(ui.history_request(), None);
        state["now_ms"] = json!(90900000);
        ui.update(&state).unwrap();
        assert_eq!(ui.history_request(), Some(Window::Day));
        data["now_ms"] = state["now_ms"].clone();
        data["end_ms"] = state["now_ms"].clone();
        data["sensors"]["co2"][81] = json!(1060);
        ui.set_history(&data).unwrap();
        assert_eq!(ui.nav.cursor, 81);
        ui.nav.open_history(Window::Month);
        assert_eq!(ui.history_request(), Some(Window::Month));
        ui.nav.page = Page::Sensors;
        assert_eq!(ui.history_request(), None);
    }
    #[test]
    fn month_matches_panel_dates_and_reloads_when_local_midnight_is_between_slots() {
        let mut ui = Egui::new().unwrap();
        let midnight = 20_000_i64 * 86_400_000 - 20_700_000;
        let mut state = json!({"version":1,"now_ms":midnight,"sensors":{}});
        ui.update(&state).unwrap();
        ui.nav.open_history(Window::Month);
        ui.nav.screen.prefs.clock.offset_min = 345;
        assert_eq!(ui.history_path(Window::Month), "v1/history/30d");
        state["history_day_offset"] = json!(true);
        ui.update(&state).unwrap();
        assert_eq!(ui.history_path(Window::Day), "v1/history/24h");
        assert_eq!(
            ui.history_path(Window::Month),
            "v1/history/30d?day_offset_s=20700"
        );
        let mut month = json!({"window":"30d","day_offset_s":20700,"now_ms":midnight,
            "end_ms":midnight,"simulated":false,"step_ms":86400000,
            "sensors":{"co2":vec![Value::Null;30]}});
        month["sensors"]["co2"][29] = json!({"min":510.,"max":638.});
        ui.set_history(&month).unwrap();
        let t = ui
            .visible_series()
            .unwrap()
            .label_time(29, &ui.nav.screen.prefs, false);
        assert_eq!(t.to_hms(), (0, 0, 0));
        assert_eq!(ui.history_request(), None);
        ui.nav.screen.prefs.clock.offset_min = -480;
        assert_eq!(ui.history_request(), Some(Window::Month));
        assert!(ui.set_history(&month).is_err());
        assert_eq!(
            ui.history_path(Window::Month),
            "v1/history/30d?day_offset_s=-28800"
        );
        // Correct the date by a day plus one minute. Only the minute changes the boundary.
        ui.nav.screen.prefs.clock.offset_min = 345;
        ui.nav.screen.prefs.clock.automatic = false;
        ui.nav.screen.prefs.correction = 86460;
        assert_eq!(
            ui.history_path(Window::Month),
            "v1/history/30d?day_offset_s=20760"
        );
        state["now_ms"] = json!(midnight - 60001);
        ui.update(&state).unwrap();
        month["day_offset_s"] = json!(20760);
        month["now_ms"] = state["now_ms"].clone();
        month["end_ms"] = json!(midnight - 60000 - 86400000);
        ui.set_history(&month).unwrap();
        assert_eq!(ui.history_request(), None);
        state["now_ms"] = json!(midnight - 60000);
        ui.update(&state).unwrap();
        assert_eq!(ui.history_request(), Some(Window::Month));
        month["now_ms"] = state["now_ms"].clone();
        month["end_ms"] = state["now_ms"].clone();
        ui.set_history(&month).unwrap();
        let today = ui
            .visible_series()
            .unwrap()
            .label_time(29, &ui.nav.screen.prefs, false);
        assert_eq!(today.date(), t.date().next_day().unwrap());
        assert_eq!(today.to_hms(), (0, 0, 0));
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels).unwrap();
    }

    #[test]
    fn explicit_month_offsets_reject_unexpected_echoes_and_bad_utc_boundaries() {
        let mut month = json!({"simulated":false,"now_ms":172800000,"window":"30d",
            "step_ms":86400000,"end_ms":115200000,"day_offset_s":-28800,
            "sensors":{"co2":vec![Value::Null;30]}});
        let parse = |v: &Value| Series::parse(v, Window::Month, 2, false);
        let s = parse(&month).unwrap();
        assert_eq!(s.time(29).day(), 2);
        for wrong in [
            json!(-86400),
            json!(86400),
            json!("-28800"),
            json!(null),
            json!(10800),
        ] {
            month["day_offset_s"] = wrong;
            assert!(parse(&month).is_err());
        }
    }

    #[test]
    fn selected_calendar_day_survives_a_23_or_25_hour_midnight_rollover() {
        use time::{Date, Month};
        let mut ui = Egui::new().unwrap();
        ui.nav.screen.prefs.clock =
            crate::datetime::Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
        let state = |now| json!({"version":1,"now_ms":now,"sensors":{},"history_day_offset":true,"history_day_starts":true});
        let response = |starts: [i64; 31], now| {
            json!({"window":"30d","day_starts_s":starts,
            "now_ms":now,"end_ms":starts[29]*1000,"start_ms":starts[0]*1000,"step_ms":null,
            "simulated":false,"sensors":{"co2":vec![json!({"min":570.,"max":1046.});30]}})
        };
        for (month, day, hours) in [(Month::March, 29, 23), (Month::October, 25, 25)] {
            ui.clear_history();
            let noon = Date::from_calendar_date(2026, month, day)
                .unwrap()
                .with_hms(12, 0, 0)
                .unwrap()
                .assume_utc()
                .unix_timestamp();
            ui.update(&state(noon * 1000)).unwrap();
            ui.nav.open_history(Window::Month);
            let request = ui.history_path(Window::Month);
            ui.history_display = true;
            assert_eq!(
                ui.history_path(Window::Month),
                request.replace("/30d", "/display/30d")
            );
            ui.history_display = false;
            let starts: [i64; 31] = request
                .strip_prefix("v1/history/30d?day_starts_s=")
                .unwrap()
                .split(',')
                .map(|s| s.parse().unwrap())
                .collect::<Vec<_>>()
                .try_into()
                .unwrap();
            assert_eq!(starts[30] - starts[29], hours * 3600);
            let data = response(starts, noon * 1000);
            ui.set_history(&data).unwrap();
            ui.nav.scroll = Window::Month.center(18, 0.) - 360.;
            ui.nav.focus_slot(18);
            let selected = ui.visible_series().unwrap().time(18);
            assert_eq!(ui.history_request(), None);
            let next = starts[30] * 1000;
            ui.update(&state(next)).unwrap();
            assert_eq!(ui.history_request(), Some(Window::Month));
            assert!(ui.set_history(&data).is_err());
            let tomorrow = ui.day_starts(Window::Month).unwrap();
            let mut wrong = tomorrow;
            wrong[16] += 60;
            assert!(ui.set_history(&response(wrong, next)).is_err());
            ui.set_history(&response(tomorrow, next)).unwrap();
            assert_eq!(ui.nav.cursor, 17);
            assert_eq!(Window::Month.center(ui.nav.cursor, ui.nav.scroll), 360.);
            assert_eq!(ui.visible_series().unwrap().time(ui.nav.cursor), selected);
            assert_eq!(ui.history_request(), None);
            let mut pixels = vec![[0; 4]; SIDE * SIDE];
            ui.render(&mut pixels).unwrap();
        }
    }

    #[test]
    fn half_unit_offset_matches_integer_reference_on_card_legend_and_both_charts() {
        fn panel(raw: u32, milli: i32) -> Egui {
            let mut ui = Egui::new().unwrap();
            ui.nav.screen.prefs.offsets.0[2].milli = milli;
            ui.update(
                &json!({"version":1,"now_ms":90000000,"history_display":true,
                "sensors":{"co2":{"status":"collecting","value":raw}}}),
            )
            .unwrap();
            ui
        }
        let mut corrected = panel(800, 500);
        let mut reference = panel(801, 0);
        let mut left = vec![[0; 4]; SIDE * SIDE];
        let mut right = left.clone();
        for page in [Page::Sensors, Page::Legend] {
            corrected.nav.page = page;
            reference.nav.page = page;
            corrected.render(&mut left).unwrap();
            reference.render(&mut right).unwrap();
            assert!(left == right, "{page:?}");
            assert_eq!(corrected.values[2].display, "801");
            assert_eq!(corrected.values[2].value, Some(800.5));
            assert_eq!(corrected.originals[2], Some(800.));
        }
        for window in [Window::Day, Window::Month] {
            for (ui, value) in [(&mut corrected, 800.5), (&mut reference, 801.)] {
                ui.nav.open_history(window);
                let mut column = vec![Value::Null; window.count()];
                let (end, point) = match window {
                    Window::Day => (90_000_000, json!(value)),
                    Window::Month => (75_600_000, json!({"min":value,"max":value})),
                };
                column[window.count() - 1] = point;
                ui.set_history(&json!({"window":window.name(),"now_ms":90000000,
                    "end_ms":end,"step_ms":window.step(),"offsets_applied":true,
                    "simulated":false,"sensors":{"co2":column}}))
                    .unwrap();
                assert_eq!(ui.visible_series().unwrap().bounds.unwrap().min, value);
            }
            corrected.render(&mut left).unwrap();
            reference.render(&mut right).unwrap();
            assert!(left == right, "{window:?}");
        }
    }

    #[test]
    fn live_and_selected_bar_use_same_grade_and_disabled_is_grey() {
        let mut ui = Egui::new().unwrap();
        ui.update(&json!({"version":1,"now_ms":90000000,"sensors":{"co2":{"status":"collecting","value":1055},"pm25":{"status":"disabled","value":90}}})).unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels).unwrap();
        assert_eq!(&pixels[397 * SIDE + 300][..3], &[0, 214, 255]);
        assert_eq!(&pixels[684 * SIDE + 500][..3], &[121, 105, 102]);
        ui.nav.open_history(Window::Day);
        let mut data = json!({"window":"24h","now_ms":90000000,"end_ms":90000000,"simulated":false,"step_ms":900000,"sensors":{"co2":vec![Value::Null;96]}});
        data["sensors"]["co2"][95] = json!(1055);
        ui.set_history(&data).unwrap();
        ui.render(&mut pixels).unwrap();
        let x = ui.nav.window.center(95, ui.nav.scroll) as usize;
        assert_eq!(&pixels[400 * SIDE + x][..3], &[0, 214, 255]);
        assert_eq!(&pixels[400 * SIDE + x - 26][..3], &[37, 17, 15]);
    }
    #[test]
    fn sparse_history_keeps_both_empty_ends_scrollable_and_selectable() {
        use crate::touch::Pointer;
        let mut ui = Egui::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        let now = 30_i64 * 86_400_000;
        ui.update(&json!({"version":1,"simulated":true,"now_ms":now,"sensors":{}}))
            .unwrap();
        for win in [Window::Day, Window::Month] {
            ui.nav.open_history(win);
            let mut slots = vec![Value::Null; win.count()];
            slots[win.count() / 2] = match win {
                Window::Day => json!(800),
                Window::Month => json!({"min":700,"max":800}),
            };
            ui.set_history(&json!({"window":win.name(),"now_ms":now,"end_ms":now,
                "simulated":true,"step_ms":win.step(),"sensors":{"co2":slots}}))
                .unwrap();
            ui.render(&mut pixels).unwrap();
            let header = pixels[..100 * SIDE].to_owned();
            let footer = pixels[620 * SIDE..].to_owned();
            for (from, to, edge, slot) in [
                (40., 680., 0., 0),
                (680., 40., win.max_scroll(), win.count() - 1),
            ] {
                for _ in 0..5 {
                    ui.nav.input(Pointer::Down(pos2(from, 407.)));
                    ui.nav.input(Pointer::Move(pos2(to, 407.)));
                    ui.nav.input(Pointer::Up(pos2(to, 407.)));
                }
                assert_eq!(ui.nav.scroll, edge);
                let x = win.center(slot, edge);
                ui.nav.input(Pointer::Down(pos2(x, 511.)));
                ui.nav.input(Pointer::Up(pos2(x, 511.)));
                assert_eq!(ui.nav.cursor, slot);
                ui.render(&mut pixels).unwrap();
                assert_eq!(pixels[511 * SIDE + x as usize], [255; 4]);
                assert_eq!(
                    pixels[511 * SIDE + win.center(slot.abs_diff(1), edge) as usize],
                    [102, 88, 86, 255]
                );
                assert!(pixels[..100 * SIDE] == header);
                assert!(pixels[620 * SIDE..] == footer);
            }
            ui.clear_history();
            ui.render(&mut pixels).unwrap();
            assert!(pixels[500 * SIDE..522 * SIDE]
                .iter()
                .all(|p| *p == [37, 17, 15, 255]));
        }
    }

    #[test]
    fn history_layer_tracks_metric_language_and_switch_animation() {
        use crate::locale::Locale;
        use std::time::Duration;
        let mut ui = Egui::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.nav.open_history(Window::Day);
        ui.render(&mut pixels).unwrap();
        let day = pixels.clone();
        ui.nav.selected = 0;
        ui.render(&mut pixels).unwrap();
        assert!(pixels[..100 * SIDE] != day[..100 * SIDE]);
        let pm = pixels.clone();
        ui.nav.screen.prefs.locale = Locale::En;
        ui.render(&mut pixels).unwrap();
        assert!(pixels[..100 * SIDE] != pm[..100 * SIDE]);
        assert!(pixels[620 * SIDE..] != pm[620 * SIDE..]);
        let day = pixels[650 * SIDE + 65];
        ui.nav.motion.select_segment(Segments::History, true);
        ui.nav.open_history(Window::Month);
        ui.nav.tick_ui(Duration::from_millis(70));
        ui.render(&mut pixels).unwrap();
        assert!(!ui.use_history_controls());
        assert_eq!(pixels[650 * SIDE + 350], day);
        ui.nav.tick_ui(Duration::from_millis(250));
        ui.render(&mut pixels).unwrap();
        assert!(ui.use_history_controls());
        assert_ne!(pixels[650 * SIDE + 350], day);
        assert_eq!(pixels[650 * SIDE + 650], day);
    }

    #[test]
    fn full_and_flat_months_render_on_both_ends() {
        let mut ui = Egui::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.update(&json!({"version":1,"now_ms":90000000,"sensors":{}}))
            .unwrap();
        ui.nav.open_history(Window::Month);
        for (min, max) in [(800, 800), (800, 2150)] {
            let data = json!({"window":"30d","now_ms":90000000,"end_ms":75600000,"simulated":false,"step_ms":86400000,"sensors":{"co2":vec![json!({"min":min,"max":max});30]}});
            ui.set_history(&data).unwrap();
            for n in [0, 15, 29] {
                ui.nav.focus_slot(n);
                ui.render(&mut pixels).unwrap();
                let x = ui.nav.window.center(n, ui.nav.scroll) as usize;
                let top = if min == max { [0, 228, 0] } else { [0, 0, 255] };
                assert_eq!(pixels[315 * SIDE + x][..3], top);
                let y = if min == max { 343 } else { 507 };
                assert_eq!(&pixels[y * SIDE + x][..3], &[0, 228, 0]);
            }
        }
    }
}
