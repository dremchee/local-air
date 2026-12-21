//! Archive graphs of the open history page.
use crate::{
    app::App,
    history::{Metric, Series, Window},
    nav::Page,
    Result,
};
use serde_json::Value;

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

    pub(crate) fn day_starts(&self, window: Window) -> Option<[i64; 31]> {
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

impl App {
    pub(crate) fn archive_query(&self) -> Query {
        Query {
            prefs: self.screen.prefs,
            now_ms: self.station.now_ms,
            history_display: self.station.history_display,
            history_day_offset: self.station.history_day_offset,
            history_day_starts: self.station.history_day_starts,
            simulated: self.station.simulated,
        }
    }

    pub fn history_path(&self, window: Window) -> String {
        self.archive_query().history_path(window)
    }

    /// Both tabs derive from 15-minute archive slots, including today's range.
    pub fn history_request(&self) -> Option<Window> {
        if self.navigation.page != Page::History || self.screen.clock_unavailable {
            return None;
        }
        let query = self.archive_query();
        if self.visible_series().is_some_and(|s| {
            s.day_offset_s == query.day_offset_s(s.window)
                // A manual clock correction can put midnight between two quarters.
                && s.calendar == query.calendar(s.window)
                && match &s.day_starts_s {
                    Some(starts) => (starts[29]..starts[30]).contains(&(self.station.now_ms / 1000)),
                    None => s.window != Window::Month
                        || (self.station.now_ms + s.offset).div_euclid(s.window.step())
                            == (s.end + s.offset).div_euclid(s.window.step())
                }
                && self.history_quarter() == s.loaded_ms.div_euclid(Window::Day.step())
        }) {
            return None;
        }
        Some(self.history.window)
    }

    /// The station and panel identify the same UTC quarter, regardless of zone.
    pub fn history_quarter(&self) -> i64 {
        self.station.now_ms.div_euclid(Window::Day.step())
    }

    pub fn set_history(&mut self, data: &Value) -> Result<()> {
        let metric = self.history_metric();
        let series = self
            .archive_query()
            .series(data, self.history.window, metric)?;
        if self.history.series_session != self.history.session() {
            self.clear_history();
        }
        let slot = self.history.window as usize;
        let prev = self.history.series[slot].take();
        if let Some(prev) = prev.as_ref().filter(|s| {
            s.window == series.window
                && s.metric == series.metric
                && s.day_offset_s == series.day_offset_s
                && s.calendar == series.calendar
        }) {
            // Retain the physical timestamp under the user's finger across a slot change.
            if self.history.cursor + 1 < series.slots.len() {
                let index =
                    if let (Some(new), Some(old)) = (&series.day_starts_s, &prev.day_starts_s) {
                        new[..30]
                            .partition_point(|&start| start <= old[self.history.cursor])
                            .saturating_sub(1) as i64
                    } else {
                        let shift = (series.end - prev.end) / series.window.step();
                        (self.history.cursor as i64 - shift).clamp(0, series.slots.len() as i64 - 1)
                    };
                // Keep the selected instant at its screen X as slots age out.
                // The device applies updates between gestures, so neither the
                // finger origin nor a running coast can undo this translation.
                let shift = index as f32 - self.history.cursor as f32;
                let layout = self.history.layout();
                self.navigation.scroll =
                    (self.navigation.scroll + shift * layout.width).clamp(0., layout.max_scroll());
                self.focus_slot(index as usize);
            }
        } else if let Some(last) = series.slots.iter().rposition(Option::is_some) {
            self.focus_slot(last);
        }
        self.history.series[slot] = Some(series);
        Ok(())
    }

    pub fn clear_history(&mut self) {
        self.history.series = [None, None];
        self.history.series_session = self.history.session();
    }

    pub fn clear_history_window(&mut self) {
        self.history.series[self.history.window as usize] = None;
    }

    pub(crate) fn visible_series(&self) -> Option<&Series> {
        if self.history.series_session != self.history.session() {
            return None;
        }
        self.history.series[self.history.window as usize]
            .as_ref()
            .filter(|s| {
                s.metric == self.history_metric()
                    && s.window == self.history.window
                    && s.legacy_offsets
                        .is_none_or(|o| o == self.screen.prefs.offsets)
            })
    }
}
