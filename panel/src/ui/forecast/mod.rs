//! Optional outdoor data from a simulated snapshot or an opt-in weather provider. Never infer AQI from PM2.5.
mod clock;
mod data;
#[cfg(test)]
mod home_tests;
mod named;
pub(crate) mod open_meteo;
mod providers;
mod sky;
#[cfg(test)]
mod tests;
mod timeline;
pub(in crate::ui) mod view;
pub(super) use view::Outside;

use super::{segments::Segments, *};
use clock::ForecastClock;
use data::State;

// The button under a forecast message that opens the missing setting.
/// The button that fixes an empty forecast sits at the bottom, like other
/// page actions.
const FIX: Rect = crate::settings::row(5);

const WIDTH: f32 = 124.;
const MARGIN: f32 = 29.;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    #[default]
    Weather,
    Aqi,
    About,
}

#[derive(Default, Clone, Copy)]
enum Source {
    #[default]
    Unconfigured,
    Replay(Option<i64>),
    Lan,
}

#[derive(Default)]
pub(crate) struct Panel {
    state: Option<State>,
    source: Source,
    revision: u64,
    view: View,
    daily: bool,
    // The active period uses Navigation::scroll for dragging and inertia.
    other_scroll: f32,
}

impl data::Report {
    fn fresh_at(&self, now: i64) -> bool {
        // Only current observations lack a daily forecast. Their issue time
        // stays fixed even when the display clock moves into the next hour.
        self.issued_s <= now
            && (!self.daily.is_empty()
                || now - self.issued_s < crate::outdoor::REFRESH.as_secs() as i64)
    }
}

impl Panel {
    pub(crate) fn live(&self) -> bool {
        matches!(self.source, Source::Lan)
    }

    pub(super) fn demo_clock(&self) -> Option<i64> {
        match self.source {
            Source::Replay(utc) => utc,
            _ => None,
        }
    }

    fn home_report(&self, screen: &crate::screen::Screen) -> Option<&data::Report> {
        let Some(State::Ready(r)) = &self.state else {
            return None;
        };
        let city = screen.prefs.location;
        if !self.live() {
            return (self.demo_clock().is_some() && (city.key().is_none() || r.city == city))
                .then_some(r);
        }
        let now = screen.source_utc()?;
        let clock =
            ForecastClock::for_city(city).unwrap_or(ForecastClock::Device(screen.prefs.clock));
        // This screen may be revealed during a drag, before the next feed poll.
        (r.city == city
            && r.fresh_at(now)
            && now / 3600 == r.clock_s / 3600
            && clock.local(now).date() == clock.local(r.clock_s).date())
        .then_some(r)
    }

    pub(super) fn home_key(&self, screen: &crate::screen::Screen) -> (i64, u64, bool) {
        (
            screen.unix.div_euclid(60),
            self.revision,
            self.home_report(screen).is_some(),
        )
    }

    pub(crate) fn available(&self) -> bool {
        self.state.is_some()
    }

    pub(crate) fn max_scroll(&self) -> f32 {
        if !matches!(self.view, View::Weather | View::Aqi) {
            return 0.;
        }
        self.period_limit(self.daily)
    }

    fn period_limit(&self, daily: bool) -> f32 {
        let Some(State::Ready(r)) = &self.state else {
            return 0.;
        };
        let count = if daily { r.daily.len() } else { r.hourly.len() };
        (count as f32 * WIDTH + 2. * MARGIN - SIDE as f32).max(0.)
    }

    fn reset_periods(&mut self) {
        self.daily = false;
        self.other_scroll = 0.;
    }
}

impl Navigation {
    pub(super) fn forecast_update(&mut self, snapshot: &Value) {
        self.forecast.source = if snapshot["simulated"] == true {
            Source::Replay(State::demo_time(&snapshot["forecast"], &snapshot["now_ms"]))
        } else if self.forecast.live() {
            return;
        } else {
            Source::Unconfigured
        };
        self.set_forecast(State::read(snapshot));
    }

    fn outdoor_utc(&self) -> Option<i64> {
        // Demo time drives the local face only. It cannot authorize network requests.
        if matches!(self.forecast.source, Source::Replay(_)) {
            return None;
        }
        self.screen.source_utc()
    }

    /// The active city and its local date can change inside a single UTC hour.
    pub fn outdoor_key(&self) -> Option<crate::outdoor::Period> {
        let now = self.outdoor_utc()?;
        let clock = ForecastClock::for_city(self.screen.prefs.location).or_else(|| {
            self.weather
                .current()
                .kind
                .supports_legacy_city()
                .then_some(ForecastClock::Device(self.screen.prefs.clock))
        })?;
        Some((
            now / 3600,
            clock.local(now).date(),
            clock.key(),
            self.screen.prefs.location.place_id(),
        ))
    }

    pub fn outdoor_ready(&self) -> bool {
        self.forecast.live() && matches!(self.forecast.state, Some(State::Ready(_)))
    }

    pub(crate) fn outdoor_issue_in_future(&self) -> bool {
        matches!((&self.forecast.state, self.outdoor_utc()),
            (Some(State::Ready(report)), Some(now)) if report.issued_s > now)
    }

    /// Bridge a pending refresh with the next slot of an already accepted forecast.
    /// A current-only observation is kept as is, only within the refresh interval.
    /// Never extend the issue time.
    pub(crate) fn retain_forecast(&mut self) -> bool {
        use forecast_model::HOUR;
        let kind = self.weather.current().kind;
        if !self.forecast.live() {
            return false;
        }
        if kind.current_only()
            || (kind == crate::weather_provider::Kind::MetNorway
                && self.screen.prefs.location.key().is_none())
        {
            return self.retain_current();
        }
        if kind != crate::weather_provider::Kind::OpenMeteoDirect && !kind.named_forecast() {
            return false;
        }
        let city = self.screen.prefs.location;
        let (Some(State::Ready(r)), Some(now), Some(clock)) = (
            &self.forecast.state,
            self.outdoor_utc(),
            ForecastClock::for_city(city),
        ) else {
            return false;
        };
        let hour = now / HOUR;
        if r.city != city || now < r.issued_s || hour > r.issued_s / HOUR + 1 {
            return false;
        }
        let Some(index) = r
            .hourly
            .iter()
            .position(|slot| slot.at_s <= now && now < slot.at_s + HOUR)
        else {
            return false;
        };
        let date = clock.local(now).date();
        let Some(day) = r
            .daily
            .iter()
            .position(|d| clock.local(d.at_s).date() == date)
        else {
            return false;
        };
        if index != 0 || day != 0 {
            let mut next = r.clone();
            next.clock_s = now;
            if index != 0 {
                next.hourly.drain(..index);
                next.uv = next.next_uv.take();
            }
            next.daily.drain(..day);
            self.set_forecast(Some(State::Ready(next)));
        }
        true
    }

    fn retain_current(&mut self) -> bool {
        let city = self.screen.prefs.location;
        let now = self.outdoor_utc();
        let (Some(State::Ready(r)), Some(now)) = (&mut self.forecast.state, now) else {
            return false;
        };
        if r.city != city || !r.fresh_at(now) {
            return false;
        }
        // MET's compact response is cached. Read the next UTC slot from it
        // instead of carrying the previous hour's temperature forward.
        if self.weather.current().kind == crate::weather_provider::Kind::MetNorway
            && now / forecast_model::HOUR != r.issued_s / forecast_model::HOUR
        {
            return false;
        }
        if r.clock_s / 60 != now / 60 {
            r.clock_s = now;
            self.forecast.revision = self.forecast.revision.wrapping_add(1);
        }
        true
    }

    pub fn outdoor_partial(&self) -> bool {
        // These forecast endpoints do not supply a separate US AQI feed.
        if self.weather.current().kind.named_forecast() {
            return false;
        }
        matches!(&self.forecast.state, Some(State::Ready(r))
            if !r.daily.is_empty() && (r.hourly[0].aqi.is_none() || r.uv.is_none()))
    }

    /// Between responses advance only the clock of the accepted report.
    /// Rejected payloads must never become valid through the passage of time.
    pub fn outdoor_tick(&mut self) -> bool {
        if !self.outdoor_ready() {
            return false;
        }
        if self.forecast.home_report(&self.screen).is_none() {
            self.set_forecast(Some(State::Stale));
            return true;
        }
        let Some(now) = self.outdoor_utc() else {
            return false;
        };
        let Some(State::Ready(report)) = &mut self.forecast.state else {
            return false;
        };
        if report.clock_s / 60 == now / 60 {
            return false;
        }
        report.clock_s = now;
        self.forecast.revision = self.forecast.revision.wrapping_add(1);
        true
    }

    pub fn outdoor_update(&mut self, message: Option<std::result::Result<&Value, ()>>) -> bool {
        if matches!(self.forecast.source, Source::Replay(_)) {
            return false;
        }
        let state = self.provider_state(self.weather.current(), message);
        let changed = !self.forecast.live()
            || match (&self.forecast.state, &state) {
                (Some(State::Ready(old)), State::Ready(new)) => {
                    // A more recent issue can carry exactly the same observations.
                    old.issued_s != new.issued_s
                        || old.clock_s / 60 != new.clock_s / 60
                        || old.city != new.city
                        || old.place_name != new.place_name
                        || old.hourly != new.hourly
                        || old.daily != new.daily
                        || old.uv != new.uv
                        || old.next_uv != new.next_uv
                }
                (old, new) => old.as_ref() != Some(new),
            };
        self.forecast.source = Source::Lan;
        if changed {
            self.set_forecast(Some(state));
        }
        changed
            && (self.screen.mode == crate::screen::Mode::Saver
                || matches!(self.page, Page::Forecast | Page::Summary))
    }

    fn set_forecast(&mut self, state: Option<State>) {
        let was_ready = matches!(self.forecast.state, Some(State::Ready(_)));
        self.forecast.state = state;
        self.forecast.revision = self.forecast.revision.wrapping_add(1);
        if self.page == Page::Forecast {
            // A shorter bulletin can arrive while the daily chart is hidden
            // behind the AQI legend or the hourly segment.
            let daily = self.forecast.daily;
            self.forecast.other_scroll = self
                .forecast
                .other_scroll
                .min(self.forecast.period_limit(!daily));
            let limit = self.forecast.period_limit(daily);
            if self.scroll > limit {
                self.scroll = limit;
                self.cancel_forecast_contact();
            }
        }
        if self.page == Page::Forecast
            && (was_ready != matches!(self.forecast.state, Some(State::Ready(_)))
                || (!self.forecast.available() && !self.is_summary_chart()))
        {
            self.cancel_forecast_contact();
        }
        if self.page == Page::Forecast && !matches!(self.forecast.state, Some(State::Ready(_))) {
            self.motion.cancel();
            self.scroll = 0.;
            if !self.forecast.available() && !self.is_summary_chart() {
                self.go_back(Page::Sensors);
            }
        }
    }

    /// Open the hourly or daily chart directly. Used by the ARM scroll benchmark.
    #[doc(hidden)]
    pub fn open_forecast_chart(&mut self, aqi: bool, daily: bool) {
        self.open_forecast(if aqi { View::Aqi } else { View::Weather });
        self.forecast.daily = daily;
    }

    pub(crate) fn open_forecast(&mut self, view: View) {
        self.page = Page::Forecast;
        self.forecast.view = view;
        self.forecast.reset_periods();
        self.scroll = 0.;
    }

    pub(crate) fn forecast_back(&mut self) {
        match self.forecast.view {
            View::Weather | View::Aqi => self.go_back(Page::Sensors),
            View::About => self.forecast.view = View::Aqi,
        }
        self.motion.cancel();
    }

    pub(crate) fn open_summary_chart(&mut self, start: Pos2, end: Pos2) -> bool {
        if matches!(self.forecast.state, Some(State::Ready(_)))
            && self.forecast.home_report(&self.screen).is_none()
        {
            return false;
        }
        let Some(chart) = summary_hit(start, end) else {
            return false;
        };
        self.open_forecast(chart);
        true
    }

    /// The settings that fix an empty forecast, for the button under its message.
    pub(super) fn forecast_fix(&self) -> Option<(&'static str, Page)> {
        let locale = self.screen.prefs.locale;
        Some(match self.forecast.state {
            None => (
                locale.text(crate::locale::Key::WeatherProvider),
                Page::Weather(crate::settings::weather::View::Kind),
            ),
            Some(State::NoCity) => (
                locale.text(crate::locale::Key::Location),
                Page::Location(crate::location::View::Main),
            ),
            Some(State::Offline) => ("Wi-Fi", Page::Wifi(crate::wifi::View::List)),
            _ => return None,
        })
    }

    /// The header area of the forecast source, which opens its settings.
    /// It ends before the AQI help button.
    pub(super) fn credit_area(&self) -> Rect {
        let right = if self.forecast.view == View::Aqi { 620. } else { 690. };
        Rect::from_min_max(pos2(440., 20.), pos2(right, 100.))
    }

    pub(crate) fn forecast_input(&mut self, start: Pos2, end: Pos2) -> bool {
        let hit = |x, y, w, h| {
            let rect = Rect::from_min_size(pos2(x, y), vec2(w, h));
            rect.contains(start) && rect.contains(end)
        };
        if hit(0., 0., 120., 120.) {
            self.forecast_back();
            return true;
        }
        let credit = self.credit_area();
        if self.forecast.live() && credit.contains(start) && credit.contains(end) {
            self.go_to(Page::Weather(crate::settings::weather::View::Main));
            return true;
        }
        if let Some((_, page)) = self.forecast_fix() {
            if FIX.contains(start) && FIX.contains(end) {
                self.go_to(page);
                return true;
            }
        }
        if !matches!(self.forecast.state, Some(State::Ready(_))) {
            return false;
        }
        if matches!(&self.forecast.state, Some(State::Ready(r)) if r.daily.is_empty()) {
            return false;
        }
        match self.forecast.view {
            View::Aqi if hit(610., 0., 110., 120.) => self.forecast.view = View::About,
            View::Weather | View::Aqi => {
                let Some(daily) = Segments::Forecast.pick(start, end) else {
                    return false;
                };
                if daily == self.forecast.daily {
                    return false;
                }
                self.motion.select_segment(Segments::Forecast, daily);
                self.forecast.daily = daily;
                std::mem::swap(&mut self.scroll, &mut self.forecast.other_scroll);
            }
            View::About => return false,
        }
        true
    }
}

fn summary_hit(start: Pos2, end: Pos2) -> Option<View> {
    for (view, rect) in [
        (
            View::Weather,
            Rect::from_min_size(pos2(83., 365.), vec2(554., 133.)),
        ),
        (
            View::Aqi,
            Rect::from_min_size(pos2(83., 520.), vec2(146., 145.)),
        ),
    ] {
        if rect.contains(start) && rect.contains(end) {
            return Some(view);
        }
    }
    None
}
