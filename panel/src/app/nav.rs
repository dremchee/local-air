use crate::about::Diagnostic;
use crate::screen::{Mode, Screen, EFFECTS, OFF_DELAYS, SAVERS, SAVER_DELAYS};
use crate::settings;
use crate::touch::Pointer;
use crate::ui::segments::Segments;
use crate::{
    history::{Index, Indices, Metric, Window},
    system::Power,
};
use egui::{pos2, vec2, Pos2, Rect};
use std::time::Duration;

mod tap;

pub const CARDS: [(usize, f32, f32); 4] = [
    (1, 30., 433.),
    (4, 375., 433.),
    (2, 30., 583.),
    (3, 375., 583.),
];
pub const MENU_HEIGHT: f32 = crate::SIDE as f32 - MENU_TOP;
pub const ROW_HEIGHT: f32 = 118.;
pub const MENU_TOP: f32 = 120.;
pub const ROWS: usize = 8;
pub(crate) const GRID_HEIGHT: f32 = (ROWS - 1) as f32 * ROW_HEIGHT + 100.;
pub const MAX_SCROLL: f32 = GRID_HEIGHT + settings::GAP - MENU_HEIGHT;
/// Settings tiles in grid order, two per row.
pub const MENU_PAGES: [Page; 15] = [
    Page::Screen,
    Page::Navigation,
    Page::Language,
    Page::DateTime(crate::datetime::View::Main),
    Page::Location(crate::location::View::Main),
    Page::Units(crate::units::View::Main),
    Page::Units(crate::units::View::Standard),
    Page::Pm25,
    Page::Offset(crate::offset::View::Main),
    Page::Offset(crate::offset::View::Reset),
    Page::Web,
    Page::PrivateCloud,
    Page::Update,
    Page::Reset(crate::reset::View::Main),
    Page::About,
];

/// Scroll and centre of the tile that opens `page`, for scripted taps.
pub fn menu_tap(page: Page) -> Option<(f32, Pos2)> {
    let i = MENU_PAGES.iter().position(|&p| p == page)?;
    let top = (i / 2) as f32 * ROW_HEIGHT;
    let scroll = (top + 100. - MENU_HEIGHT).clamp(0., MAX_SCROLL);
    let x = 18. + (i % 2) as f32 * 351. + 166.;
    Some((scroll, pos2(x, MENU_TOP + top - scroll + 50.)))
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    #[default]
    Sensors,
    Summary,
    Quick,
    Menu,
    History,
    Legend,
    TvocHelp,
    Light,
    Screen,
    AutoOff,
    OffTimer(bool),
    Night,
    NightTime(bool),
    Saver,
    SaverTimer,
    Navigation,
    Pm25,
    Pm25Interval,
    /// The PM2.5 night window: the screen's or its own.
    Pm25Window,
    Pm25Time(bool),
    Language,
    About,
    Diagnostics(Diagnostic),
    Forecast,
    Update,
    Location(crate::location::View),
    Weather(crate::settings::weather::View),
    PrivateCloud,
    Web,
    MqttInfo,
    Broker(crate::mqtt_settings::View),
    Reset(crate::reset::View),
    Wifi(crate::wifi::View),
    Offset(crate::offset::View),
    Units(crate::units::View),
    DateTime(crate::datetime::View),
}

impl Page {
    /// Pages that are mostly an on-screen keyboard. They rise from the
    /// bottom instead of sliding in from the side.
    pub fn keyboard(self) -> bool {
        use crate::wifi::View as Wifi;
        matches!(
            self,
            Self::Offset(crate::offset::View::Keyboard)
                | Self::Wifi(Wifi::Name | Wifi::Password)
                | Self::Location(crate::location::View::Search)
                | Self::Broker(crate::mqtt_settings::View::Input(_))
        )
    }
    pub fn is_home(self) -> bool {
        matches!(
            self,
            Self::Summary | Self::Sensors | Self::Quick | Self::Light
        )
    }

    pub(crate) fn home_index(self) -> i8 {
        match self {
            Self::Summary => -1,
            Self::Quick | Self::Light => 1,
            _ => 0,
        }
    }
}

// Nested returns beyond this are dropped from the bottom.
const MAX_RETURNS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Return {
    page: Page,
    scroll: f32,
    // The section that was opened. Only Back from that section returns.
    to: Page,
}

#[derive(Default)]
pub struct Navigation {
    pub screen: Screen,
    pub datetime: crate::datetime::Editor,
    pub motion: crate::motion::Motion,
    pub power: Power,
    // Remember the last text layout during this session without writing to flash.
    pub(crate) english_input: bool,
    pub wifi: crate::wifi::Editor,
    pub cjk: bool,
    pub about: crate::about::About,
    pub update: crate::update::Checker,
    pub location: crate::location::Editor,
    pub weather: crate::settings::weather::Editor,
    pub(crate) forecast: crate::ui::forecast::Panel,
    // Screens that opened another section directly, with their scroll offset.
    // Back from the top of that section returns there.
    returns: Vec<Return>,
    // The handler knows whether a tap completes a page, regardless of where it landed.
    went_back: bool,
    pub web: crate::web::Access,
    pub mqtt: crate::mqtt_panel::Status,
    pub mqtt_refresh: bool,
    pub wifi_reconnect: crate::wifi::reconnect::Reconnect,
    pub mqtt_report: crate::ui::mqtt::report::Report,
    pub mqtt_cli: bool,
    pub mqtt_legacy: bool,
    pub broker: crate::mqtt_settings::Editor,
    pub mqtt_revision: Option<u64>,
    pub(crate) mqtt_pending_revision: Option<u64>,
    pub(crate) mqtt_unsynced_revision: Option<u64>,
    pub reset_pending: bool,
    pub(crate) reset_ready_at: Duration,
    #[cfg(feature = "reset-sim")]
    pub(crate) reset_demo: Option<Box<crate::offset::demo::Session>>,
    pub can_shutdown: bool,
    pub can_pm25: bool,
    pub offset: crate::offset::Editor,
    stopped: bool,
    held_level: u16,
    pub page: Page,
    pub selected: usize,
    pub(crate) indices: Option<Indices>,
    pub(crate) tvoc: crate::ui::tvoc::Tvoc,
    history_index: Option<Index>,
    history_session: u64,
    other_history_position: Option<(usize, f32)>,
    legend_from_card: bool,
    // Layout knows the actual width in the current font, units and language.
    pub(crate) reading_bounds: std::cell::Cell<Option<(usize, Rect)>>,
    pub scroll: f32,
    pub window: Window,
    pub cursor: usize,
    start: Option<(Pos2, f32)>,
    dragged: bool,
    /// Where the current touch went down, for the swipe back on any screen.
    swipe_from: Option<Pos2>,
}

fn in_box(pos: Pos2, x: f32, y: f32, w: f32, h: f32) -> bool {
    Rect::from_min_size(pos2(x, y), vec2(w, h)).contains(pos)
}

impl Navigation {
    pub(crate) fn sync_tvoc_warning(&mut self) -> bool {
        let changed = self
            .tvoc
            .sync_warning(self.screen.prefs.tvoc_warning_dismissed);
        if changed && self.page == Page::Sensors && self.power == Power::Closed {
            // A gesture begun before a modal change must not reach the other layer.
            self.start = None;
            self.motion.cancel();
            if self.screen.mode == Mode::Active && !self.motion.now.is_zero() {
                self.motion.start_transition(!self.tvoc_modal());
            }
            return self.screen.mode == Mode::Active;
        }
        false
    }

    pub(crate) fn has_summary(&self) -> bool {
        self.screen.source_utc().is_some()
    }

    // Drop a partial swipe as well as a nested weather page if the
    // trusted clock disappears while the user is looking at the summary.
    pub(crate) fn reconcile_summary(&mut self) {
        if self.has_summary() {
            return;
        }
        if self.is_summary_chart() {
            self.go_back(Page::Sensors);
        }
        if self.page == Page::Summary
            || (self.page.is_home() && self.motion.position(self.page.home_index()) < 0.)
        {
            self.page = Page::Sensors;
            self.start = None;
            self.motion.cancel();
        }
    }

    pub(crate) fn is_summary_chart(&self) -> bool {
        self.page == Page::Forecast
            && self
                .returns
                .last()
                .is_some_and(|r| r.page == Page::Summary && r.to == Page::Forecast)
    }

    /// Remembers where to return when `to` is opened from `page`.
    pub(crate) fn remember(&mut self, page: Page, scroll: f32, to: Page) {
        if self.returns.len() == MAX_RETURNS {
            self.returns.remove(0);
        }
        self.returns.push(Return { page, scroll, to });
    }

    /// Opens another section from the current screen, for example the
    /// setting a message asks for. Back from its top returns here.
    pub(crate) fn go_to(&mut self, page: Page) {
        self.remember(self.page, self.scroll, page);
        match page {
            Page::Wifi(_) => self.open_wifi(),
            Page::Weather(_) => self.open_weather(),
            page => self.page = page,
        }
    }

    /// Moves to a page inside the same section with a backwards slide.
    pub(crate) fn step_back(&mut self, page: Page) {
        self.went_back = true;
        self.page = page;
    }
    /// Replies bypass input_at. Animate only actual page changes on a live display.
    pub(crate) fn reply_page(&mut self, page: Page, back: bool) {
        if self.page != page
            && !self.motion.now.is_zero()
            && self.screen.mode == Mode::Active
            && self.power == Power::Closed
        {
            self.motion.page(self.page, page, back);
        }
        self.page = page;
    }

    /// Return to the opener of the section, or to the usual parent.
    pub(crate) fn go_back(&mut self, parent: Page) {
        self.went_back = true;
        let section = std::mem::discriminant(&self.page);
        if std::mem::discriminant(&parent) == section {
            self.page = parent;
            return;
        }
        match self.returns.last() {
            Some(r) if std::mem::discriminant(&r.to) == section => {
                let r = self.returns.pop().unwrap();
                self.page = r.page;
                self.scroll = r.scroll;
            }
            _ => self.page = parent,
        }
    }
    pub fn history_button_y(&self) -> f32 {
        if self.indices.is_some() && Index::for_card(self.selected).is_some() {
            143.
        } else {
            220.
        }
    }
    fn close_legend(&mut self) {
        self.step_back(if self.legend_from_card {
            Page::Sensors
        } else {
            Page::History
        });
        self.legend_from_card = false;
    }
    pub fn history_metric(&self) -> Metric {
        self.history_index
            .map_or(Metric::Sensor(self.selected), Metric::Index)
    }
    pub fn open_history(&mut self, window: Window) {
        self.history_index = None;
        self.start_history(window);
    }
    pub fn history_session(&self) -> u64 {
        self.history_session
    }
    fn start_history(&mut self, window: Window) {
        self.history_session = self.history_session.wrapping_add(1);
        self.other_history_position = None;
        self.legend_from_card = false;
        self.page = Page::History;
        self.window = window;
        self.scroll = window.max_scroll();
        self.cursor = window.count() - 1;
    }
    pub fn focus_slot(&mut self, index: usize) {
        self.cursor = index;
        let x = self.window.center(index, self.scroll);
        let margin = self.window.margin() + self.window.width() / 2.;
        self.scroll =
            (self.scroll + x - x.clamp(margin, 720. - margin)).clamp(0., self.window.max_scroll());
    }
    pub fn co2() -> Self {
        Self {
            selected: 2,
            ..Default::default()
        }
    }
    pub fn input(&mut self, event: Pointer) -> bool {
        self.input_at(event, Duration::ZERO)
    }

    pub fn open_web_approval(&mut self, request: crate::web::Approval) -> bool {
        if self.web.pending.is_some()
            || !self.web.initial
            || !self.screen.prefs.web_enabled
            || self.power != Power::Closed
            || self.datetime.recovering()
            || request.until <= std::time::Instant::now()
        {
            let _ = request.reply.send(false);
            return false;
        }
        // A finger already on the screen must never authorize the new request.
        let now = self.motion.now;
        self.input_at(Pointer::Cancel, now);
        self.motion.cancel();
        self.screen.wake(now);
        if self.page != Page::Web {
            self.returns.clear();
            self.scroll = MAX_SCROLL;
            self.page = Page::Web;
        }
        self.web.pending = Some(request);
        true
    }
    pub fn touching(&self) -> bool {
        self.start.is_some()
            || self.datetime.touching()
            || self.wifi.touching()
            || self.location.touching()
            || self.weather.touching()
    }
    pub(crate) fn vertical_limit(&self) -> f32 {
        if self.page == Page::TvocHelp {
            self.tvoc.max_scroll.get()
        } else {
            MAX_SCROLL
        }
    }
    pub(crate) fn cancel_forecast_contact(&mut self) {
        self.start = None;
        self.motion.cancel();
    }
    pub(crate) fn horizontal_limit(&self) -> f32 {
        if self.page == Page::Forecast {
            self.forecast.max_scroll()
        } else {
            self.window.max_scroll()
        }
    }
    pub(crate) fn move_list(&mut self, x: f32) {
        self.scroll = x;
        if self.page == Page::History {
            let w = self.window;
            let x = w.center(self.cursor, self.scroll);
            let margin = w.margin() + w.width() / 2.;
            self.cursor = w.index(x.clamp(margin, 720. - margin), self.scroll);
        }
    }
    pub fn input_at(&mut self, event: Pointer, now: Duration) -> bool {
        self.motion.now = now;
        // Nothing is left to return to once the user is home by any route.
        if self.page.is_home() {
            self.returns.clear();
        }
        let page = self.page;
        let before = self.screen.prefs;
        self.went_back = false;
        // The power button can change the mode before delivering Cancel.
        // Route cancellation to the editor that still owns the old contact.
        let asleep = self.screen.mode != Mode::Active;
        let routed = if asleep { Pointer::Cancel } else { event };
        let mut changed = self.handle(routed, now);
        if asleep {
            changed = matches!(event, Pointer::Down(_));
            if changed {
                self.screen.touch(now);
                self.screen.wake(now);
            }
        }
        changed |= self.preview_keys(page, routed);
        if self.page != page && (self.page == Page::PrivateCloud || page == Page::PrivateCloud) {
            self.mqtt_report = Default::default();
            self.wifi_reconnect = Default::default();
        }
        if self.page != Page::About || event == Pointer::Cancel {
            self.about.reset_taps();
        }
        if !matches!(self.page, Page::History | Page::Legend) {
            self.history_index = None;
        }
        if now.is_zero() && !matches!(event, Pointer::Down(_)) {
            self.motion.cancel();
        } else if page != self.page {
            if !(page.is_home()
                && self.page.is_home()
                && page.home_index() != self.page.home_index())
            {
                self.motion.page(page, self.page, self.went_back);
            }
        } else {
            let p = self.screen.prefs;
            for (y, old, new) in [
                (
                    if page == Page::Light { 379. } else { 160. },
                    before.automatic,
                    p.automatic,
                ),
                (160., before.percent, p.percent),
                (160., before.pm25_enabled, p.pm25_enabled),
                (160., before.night, p.night),
                (160., before.wrap, p.wrap),
                (160., before.clock.h24, p.clock.h24),
                (260., before.clock.automatic, p.clock.automatic),
            ] {
                if old != new {
                    self.motion.switched(y, new);
                }
            }
        }
        changed
    }

    // Wi-Fi and city search have independent scroll and contact handling.
    // These two editors use the main tap recognizer and its drag threshold.
    fn preview_keys(&mut self, page: Page, event: Pointer) -> bool {
        let contact = match (self.start, event) {
            (Some((start, _)), Pointer::Down(p) | Pointer::Move(p)) => {
                (!self.dragged && self.power == Power::Closed).then_some((start, p))
            }
            _ => None,
        };
        match page {
            Page::Broker(crate::mqtt_settings::View::Input(_)) => {
                if event == Pointer::Cancel {
                    self.broker.keyboard.reveal = false;
                }
                self.broker.keyboard.preview(contact)
            }
            Page::Offset(crate::offset::View::Keyboard) => self.offset.preview(contact),
            _ => false,
        }
    }

    /// A swipe right of more than 100 px, at least three times as wide as
    /// it is tall, outside anything that follows the finger sideways and off
    /// keyboards, where sliding off a key only cancels it.
    fn swipes_back(&self, from: Pos2, to: Pos2) -> bool {
        let delta = to - from;
        if self.power != Power::Closed
            || self.screen.mode != Mode::Active
            || self.page.is_home()
            || self.tvoc_modal()
            || delta.x <= 100.
            || delta.x < 3. * delta.y.abs()
        {
            return false;
        }
        let chart = match self.page {
            Page::History => (268.0..610.).contains(&from.y),
            Page::Forecast => self.forecast.max_scroll() > 0. && (120.0..610.).contains(&from.y),
            // The brightness slider and the touch test follow the finger.
            Page::Screen => in_box(from, 100., 220., 520., 80.),
            Page::Diagnostics(Diagnostic::Screen)
            | Page::Location(crate::location::View::Search)
            | Page::Wifi(crate::wifi::View::Name | crate::wifi::View::Password)
            | Page::Broker(crate::mqtt_settings::View::Input(_))
            | Page::Offset(crate::offset::View::Keyboard) => true,
            _ => false,
        };
        !chart
    }

    fn handle(&mut self, event: Pointer, now: Duration) -> bool {
        if event != Pointer::Cancel {
            self.screen.touch(now);
        }
        match event {
            Pointer::Down(p) => self.swipe_from = Some(p),
            Pointer::Up(end) => {
                let from = self.swipe_from.take();
                if from.is_some_and(|from| self.swipes_back(from, end)) {
                    // A long swipe right does what the back arrow does on
                    // this screen. Screens without one ignore the corner.
                    self.handle(Pointer::Cancel, now);
                    let corner = pos2(60., 60.);
                    self.handle(Pointer::Down(corner), now);
                    self.handle(Pointer::Up(corner), now);
                    return true;
                }
            }
            Pointer::Cancel => self.swipe_from = None,
            Pointer::Move(_) => (),
        }
        if let Page::Wifi(view) = self.page {
            if self.power == Power::Closed {
                return self.wifi_input(view, event, now);
            }
        }
        if let Page::Location(view) = self.page {
            if self.power == Power::Closed {
                return self.location_input(view, event, now);
            }
        }
        if let Page::Weather(view) = self.page {
            if self.power == Power::Closed || event == Pointer::Cancel {
                return self.weather_input(view, event, now);
            }
        }
        if self.power == Power::Closed {
            match self.page {
                Page::DateTime(view) => return self.datetime_input(view, event, now),
                Page::NightTime(_) | Page::Pm25Time(_) => {
                    return self.datetime_input(crate::datetime::View::Time, event, now)
                }
                _ => (),
            }
        }
        let pos = match event {
            Pointer::Cancel => {
                self.tvoc.pressed = false;
                self.about.crosshair = None;
                self.motion.cancel();
                if self.start.is_some() {
                    self.screen.prefs.manual = self.held_level;
                }
                self.start = None;
                return true;
            }
            Pointer::Down(pos) => {
                if self.power == Power::Closed && self.page == Page::PrivateCloud {
                    self.mqtt_report.begin();
                    self.wifi_reconnect.begin();
                }
                if self.power == Power::Closed
                    && self.page == Page::Reset(crate::reset::View::Confirm)
                    && now < self.reset_ready_at
                    && crate::reset::buttons().1.contains(pos)
                {
                    self.start = None;
                    return false;
                }
                // Never start a tap on a key (or a row behind it) that has
                // not yet arrived at its final hit rectangle.
                if self.power == Power::Closed
                    && matches!(self.page, Page::Offset(_))
                    && self.offset.sliding(now)
                {
                    self.start = None;
                    return false;
                }
                self.held_level = self.screen.prefs.manual;
                self.start = Some((pos, self.scroll));
                self.dragged = false;
                if self.tvoc_modal() {
                    self.tvoc.pressed = crate::ui::tvoc::ok().contains(pos);
                    return self.tvoc.pressed;
                }
                if self.power == Power::Closed && self.page.is_home() {
                    self.stopped = false;
                    return self.motion.grab_page(self.page);
                }
                self.stopped = self.motion.down(now, self.scroll);
                if self.power == Power::Closed
                    && self.page == Page::Diagnostics(Diagnostic::Screen)
                    && !in_box(pos, 0., 0., 120., 120.)
                {
                    self.about.crosshair = Some(pos);
                    return true;
                }
                return false;
            }
            Pointer::Move(pos) | Pointer::Up(pos) => pos,
        };
        let Some((start, scroll)) = self.start else {
            return false;
        };
        let delta = pos - start;
        self.dragged |= delta.x.abs().max(delta.y.abs()) >= 20.;
        let released = matches!(event, Pointer::Up(_));
        if released {
            self.start = None;
        }
        if self.power != Power::Closed {
            if !released || self.dragged || matches!(self.power, Power::Waiting | Power::Requested)
            {
                return false;
            }
            self.power = if self.power == Power::Menu
                && [start, pos]
                    .iter()
                    .all(|v| in_box(*v, 290., 290., 140., 140.))
            {
                if self.can_shutdown {
                    Power::Requested
                } else {
                    Power::Unavailable
                }
            } else {
                Power::Closed
            };
            return true;
        }
        if self.page == Page::Diagnostics(Diagnostic::Screen) && !in_box(start, 0., 0., 120., 120.)
        {
            self.about.crosshair = Some(pos);
            return true;
        }
        if self.tvoc_modal() {
            let button = crate::ui::tvoc::ok();
            let pressed = !self.dragged && button.contains(start) && button.contains(pos);
            self.tvoc.pressed = !released && pressed;
            if released && pressed {
                self.screen.prefs.tvoc_warning_dismissed = true;
                self.sync_tvoc_warning();
            }
            return true;
        }
        // Start following the finger with a small touch slop on scrollable
        // axes. Other controls keep the original 20 px tap tolerance.
        let help =
            self.page == Page::TvocHelp && start.y >= MENU_TOP && delta.y.abs() >= delta.x.abs();
        let vertical = (self.page == Page::Menu && start.y >= MENU_TOP) || help;
        let chart = (self.page == Page::History && (268.0..610.).contains(&start.y))
            || (self.page == Page::Forecast
                && self.forecast.max_scroll() > 0.
                && (120.0..610.).contains(&start.y));
        let horizontal = delta.x.abs() > delta.y.abs() && delta.x.abs() >= 6.;
        // A gesture belongs to the slider if it started on its handle or
        // track, even when the finger subsequently leaves the row.
        let slider = match self.page {
            Page::Light => Some((162., 479.)),
            Page::Screen => Some((132., 260.)),
            _ => None,
        }
        .and_then(|(x, y)| {
            let span = 720. - 2. * x - 12.;
            in_box(start, x - 32., y - 40., span + 64., 80.).then_some((x, span))
        });
        if self.page.is_home() && (self.motion.drag.is_some() || (horizontal && slider.is_none())) {
            let summary = self.has_summary();
            let wrap = self.screen.prefs.wrap;
            let target = self
                .motion
                .swipe(delta.x, self.page, summary, wrap, released);
            if released {
                self.page = target;
            }
            return true;
        }
        self.dragged |= (vertical && delta.y.abs() >= 8.) || (chart && delta.x.abs() >= 8.);
        if self.stopped && !self.dragged {
            if released {
                self.motion.hide_bar();
            }
            return true;
        }
        let p = &mut self.screen.prefs;
        if let Some((x, span)) = slider {
            if !p.automatic && (released || self.dragged) {
                p.manual = 20 + (980. * ((pos.x - x) / span).clamp(0., 1.)).round() as u16;
                return true;
            }
        }
        if self.dragged && (vertical || chart) {
            let next = if vertical {
                (scroll - delta.y).clamp(0., self.vertical_limit())
            } else {
                (scroll - delta.x).clamp(0., self.horizontal_limit())
            };
            self.move_list(next);
            self.motion.flick(now, next, released, vertical);
            return true;
        }
        if !released {
            return false;
        }
        if self.dragged {
            if delta.x.abs() > 100. && delta.x.abs() > delta.y.abs() {
                match self.page {
                    Page::History if delta.x > 0. => self.go_back(Page::Sensors),
                    Page::Forecast if delta.x > 0. => self.forecast_back(),
                    Page::Legend if delta.x > 0. => self.close_legend(),
                    Page::TvocHelp if delta.x > 0. => self.step_back(Page::Sensors),
                    _ => return false,
                }
                return true;
            }
            return false;
        }
        self.tap(start, pos, scroll)
    }
}

#[cfg(test)]
mod tests;
