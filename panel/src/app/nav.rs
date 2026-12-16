use crate::about::Diagnostic;
use crate::screen::{Mode, Screen, OFF_DELAYS, SAVERS, SAVER_DELAYS};
use crate::settings;
use crate::touch::Pointer;
use crate::ui::segments::Segments;
use crate::{
    history::{Index, Indices, Metric, Window},
    system::Power,
};
use egui::{pos2, vec2, Pos2, Rect};
use std::time::Duration;

pub const CARDS: [(usize, f32, f32); 4] = [
    (1, 30., 433.),
    (4, 375., 433.),
    (2, 30., 583.),
    (3, 375., 583.),
];
pub const MENU_HEIGHT: f32 = crate::SIDE as f32 - MENU_TOP;
pub const ROW_HEIGHT: f32 = 118.;
pub const MENU_TOP: f32 = 120.;
pub const ROWS: usize = 9;
pub(crate) const GRID_HEIGHT: f32 = (ROWS - 1) as f32 * ROW_HEIGHT + 100.;
pub const MAX_SCROLL: f32 = GRID_HEIGHT + settings::GAP - MENU_HEIGHT;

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
    Battery,
    Pm25,
    Language,
    About,
    Diagnostics(Diagnostic),
    Plus,
    Forecast,
    Iot,
    Automation,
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
    // Preserve the menu offset while a shortcut uses the history scroller.
    shortcut: Option<(Page, f32)>,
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
            self.close_shortcut(Page::Sensors);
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
        self.page == Page::Forecast && self.shortcut.is_some_and(|(page, _)| page == Page::Summary)
    }

    pub(crate) fn close_shortcut(&mut self, fallback: Page) {
        if let Some((page, scroll)) = self.shortcut.take() {
            self.page = page;
            self.scroll = scroll;
        } else {
            self.page = fallback;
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
        self.page = if self.legend_from_card {
            Page::Sensors
        } else {
            Page::History
        };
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
            self.shortcut = None;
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
        let page = self.page;
        let before = self.screen.prefs;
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
                self.motion.page(page, self.page);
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

    fn handle(&mut self, event: Pointer, now: Duration) -> bool {
        if event != Pointer::Cancel {
            self.screen.touch(now);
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
                Page::NightTime(_) => {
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
            let target = self.motion.swipe(delta.x, self.page, summary, released);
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
                    Page::History if delta.x > 0. => self.close_shortcut(Page::Sensors),
                    Page::Forecast if delta.x > 0. => self.forecast_back(),
                    Page::Legend if delta.x > 0. => self.close_legend(),
                    Page::TvocHelp if delta.x > 0. => self.page = Page::Sensors,
                    _ => return false,
                }
                return true;
            }
            return false;
        }
        let row = |index| settings::hit(index, start, pos);
        let hit = |x, y, w, h| in_box(pos, x, y, w, h) && in_box(start, x, y, w, h);
        match self.page {
            Page::TvocHelp if hit(0., 0., 120., 120.) => self.page = Page::Sensors,
            Page::Sensors => {
                if self.selected == 1 && self.tvoc.hit_help(start, pos) {
                    self.scroll = 0.;
                    self.page = Page::TvocHelp;
                    return true;
                }
                if hit(585., self.history_button_y() - 24., 135., 128.) {
                    self.open_history(Window::Day);
                    return true;
                }
                if let Some(index) = self
                    .indices
                    .and_then(|_| Index::for_card(self.selected))
                    .filter(|_| hit(540., 273., 150., 40.))
                {
                    self.history_index = Some(index);
                    self.start_history(Window::Day);
                    return true;
                }
                if self.reading_bounds.get().is_some_and(|(sensor, bounds)| {
                    sensor == self.selected && bounds.contains(start) && bounds.contains(pos)
                }) {
                    self.history_index = None;
                    self.legend_from_card = true;
                    self.page = Page::Legend;
                    return true;
                }
                let Some((offset, _, _)) =
                    CARDS.into_iter().find(|&(_, x, y)| hit(x, y, 315., 104.))
                else {
                    return false;
                };
                self.motion.select(offset);
                self.selected = (self.selected + offset) % 5;
            }
            Page::Quick if hit(96., 295., 125., 120.) => self.open_wifi(),
            Page::Quick if hit(500., 295., 125., 120.) => {
                self.page = Page::Menu;
                self.scroll = 0.;
            }
            Page::Quick if hit(300., 296., 120., 120.) => self.page = Page::Light,
            Page::Light if hit(300., 149., 120., 120.) || hit(290., 580., 140., 130.) => {
                self.page = Page::Quick
            }
            Page::Light if hit(448., 339., 182., 80.) => p.automatic = !p.automatic,
            Page::Menu if pos.y >= MENU_TOP && pos.y < MENU_TOP + MENU_HEIGHT => {
                let col = usize::from(pos.x >= 369.);
                let row = ((pos.y - MENU_TOP + self.scroll) / ROW_HEIGHT) as usize;
                if !hit(
                    18. + col as f32 * 351.,
                    MENU_TOP + row as f32 * ROW_HEIGHT - self.scroll,
                    333.,
                    100.,
                ) {
                    return false;
                }
                self.page = match row * 2 + col {
                    0 => Page::Plus,
                    index @ (1 | 2) => {
                        self.mqtt = Default::default();
                        self.mqtt_refresh = true;
                        if index == 1 {
                            Page::Iot
                        } else {
                            Page::Automation
                        }
                    }
                    3 => Page::Update,
                    11 => Page::Location(crate::location::View::Main),
                    4 => Page::Screen,
                    5 => Page::Offset(crate::offset::View::Reset),
                    6 => Page::Offset(crate::offset::View::Main),
                    12 => Page::Pm25,
                    13 => Page::Language,
                    14 => Page::Reset(crate::reset::View::Main),
                    15 => Page::About,
                    17 => Page::Web,
                    16 => {
                        self.mqtt = Default::default();
                        self.mqtt_refresh = true;
                        Page::PrivateCloud
                    }
                    7 => Page::Units(crate::units::View::Standard),
                    8 => Page::Units(crate::units::View::Main),
                    9 => Page::Battery,
                    10 => Page::DateTime(crate::datetime::View::Main),
                    _ => return false,
                };
            }
            Page::Plus | Page::Iot | Page::Automation | Page::Update if hit(0., 0., 120., 120.) => {
                self.page = Page::Menu
            }
            Page::Plus if row(5) && self.forecast.available() => {
                self.shortcut = Some((self.page, self.scroll));
                self.open_forecast();
            }
            Page::Summary => {
                if !self.open_summary_chart(start, pos) {
                    return false;
                }
                self.shortcut = Some((Page::Summary, scroll));
            }
            Page::Forecast => return self.forecast_input(start, pos),
            Page::Plus if row(3) || row(4) => {
                self.shortcut = Some((self.page, self.scroll));
                self.open_history(if pos.y < 510. {
                    Window::Day
                } else {
                    Window::Month
                });
            }
            Page::Iot | Page::Automation if row(5) => {
                self.shortcut = Some((self.page, self.scroll));
                self.mqtt_refresh = true;
                self.page = Page::PrivateCloud;
            }
            Page::Update if row(5) => {
                if matches!(
                    self.update.state(),
                    crate::update::State::Unavailable | crate::update::State::Checking
                ) {
                    return false;
                }
                self.update.start();
            }
            Page::Broker(view) => return self.broker_input(view, start, pos),
            Page::Web if hit(0., 0., 120., 120.) => {
                self.web.approve(false);
                self.page = Page::Menu;
            }
            Page::Web if crate::settings::switch_hit(0, start, pos) => {
                self.screen.prefs.web_enabled = !self.screen.prefs.web_enabled;
                self.web.failed = false;
                self.motion.switched(
                    crate::settings::row(0).center().y,
                    self.screen.prefs.web_enabled,
                );
                if !self.screen.prefs.web_enabled {
                    self.web.approve(false);
                }
            }
            Page::Web if self.web.pending.is_some() && hit(60., 530., 270., 80.) => {
                self.web.approve(false)
            }
            Page::Web if self.web.pending.is_some() && hit(390., 530., 270., 80.) => {
                self.web.approve(true)
            }
            Page::PrivateCloud if hit(0., 0., 120., 120.) => self.close_shortcut(Page::Menu),
            Page::MqttInfo if hit(0., 0., 120., 120.) => self.page = Page::PrivateCloud,
            Page::PrivateCloud if row(3) => {
                self.open_mqtt_settings();
                self.page = Page::Broker(crate::mqtt_settings::View::Main);
            }
            Page::PrivateCloud if row(4) => {
                self.page = Page::MqttInfo;
                self.mqtt_refresh = true;
            }
            Page::PrivateCloud if row(1) => {
                self.mqtt_refresh = true;
                self.wifi_reconnect.submit();
            }
            Page::PrivateCloud if row(5) => return self.mqtt_report.submit(),
            Page::MqttInfo if row(0) => self.mqtt_refresh = true,
            Page::Reset(view) => return self.reset_input(view, start, pos),
            Page::Language
                if p.setup_pending
                    && settings::GUIDE_BUTTON.contains(start)
                    && settings::GUIDE_BUTTON.contains(pos) =>
            {
                self.open_wifi()
            }
            Page::About if hit(60., 120., 600., 60.) => {
                if self.about.tap_model() {
                    self.page = Page::Diagnostics(Diagnostic::Overview);
                }
            }
            Page::Diagnostics(view) => return self.diagnostic_input(view, start, pos),
            Page::Language | Page::About if !p.setup_pending && hit(0., 0., 120., 120.) => {
                self.page = Page::Menu
            }
            Page::Language => {
                let Some(locale) = crate::locale::Locale::ALL.into_iter().find(|locale| {
                    let slot = locale.slot();
                    (self.cjk || !locale.chinese()) && slot.contains(start) && slot.contains(pos)
                }) else {
                    return false;
                };
                if p.locale != locale {
                    self.english_input = false;
                }
                p.locale = locale;
            }
            Page::Offset(view) => return self.offset_input(view, start, pos),
            Page::Pm25
                if settings::switch_hit(0, start, pos) && (self.can_pm25 || p.pm25_enabled) =>
            {
                p.pm25_enabled = !p.pm25_enabled;
                if p.pm25_enabled {
                    p.pm25_run = p.pm25_run.wrapping_add(1);
                }
            }
            Page::Pm25 if hit(0., 0., 120., 120.) => self.page = Page::Menu,
            Page::Units(view) => return self.units_input(view, start, pos),
            Page::Battery if settings::switch_hit(0, start, pos) => p.percent = !p.percent,
            Page::Battery if hit(0., 0., 120., 120.) => self.page = Page::Menu,
            Page::Screen if settings::switch_hit(0, start, pos) => p.automatic = !p.automatic,
            Page::Screen if row(2) => self.page = Page::Saver,
            Page::Screen if row(3) => self.page = Page::AutoOff,
            Page::AutoOff if row(0) => self.page = Page::Night,
            Page::AutoOff if row(1) => self.page = Page::OffTimer(true),
            Page::AutoOff if row(2) => self.page = Page::OffTimer(false),
            Page::OffTimer(adapter) if row(0) => {
                let Some(right) = Segments::Power.pick(start, pos) else {
                    return false;
                };
                if adapter != right {
                    return false;
                }
                self.page = Page::OffTimer(!right);
            }
            Page::OffTimer(adapter) if pos.y >= settings::top(1) => {
                let i = ((pos.y - settings::top(1)) / settings::PITCH) as usize;
                if i >= OFF_DELAYS.len() || !row(i + 1) {
                    return false;
                }
                if adapter {
                    p.adapter_min = OFF_DELAYS[i]
                } else {
                    p.battery_min = OFF_DELAYS[i]
                }
            }
            Page::Night if settings::switch_hit(0, start, pos) => p.night = !p.night,
            Page::Night if p.night && (row(1) || row(2)) => {
                let from = pos.y < 310.;
                self.datetime.begin_night(if from { p.from } else { p.to });
                self.page = Page::NightTime(from);
            }
            Page::Saver if row(0) => self.page = Page::SaverTimer,
            Page::Saver if row(5) => self.screen.mode = Mode::Saver,
            Page::Saver if pos.y >= settings::top(2) => {
                let i = ((pos.y - settings::top(2)) / settings::PITCH) as usize;
                if i >= SAVERS.len() || !row(i + 2) {
                    return false;
                }
                p.saver = SAVERS[i];
            }
            Page::SaverTimer if pos.y >= settings::top(0) => {
                let i = ((pos.y - settings::top(0)) / settings::PITCH) as usize;
                if i >= SAVER_DELAYS.len() || !row(i) {
                    return false;
                }
                p.saver_min = SAVER_DELAYS[i];
            }
            Page::Screen if hit(0., 0., 120., 120.) => self.page = Page::Menu,
            Page::Saver | Page::AutoOff if hit(0., 0., 120., 120.) => self.page = Page::Screen,
            Page::SaverTimer if hit(0., 0., 120., 120.) => self.page = Page::Saver,
            Page::OffTimer(_) | Page::Night if hit(0., 0., 120., 120.) => self.page = Page::AutoOff,
            Page::Menu if hit(0., 0., 120., 120.) => self.page = Page::Quick,
            Page::History if hit(0., 0., 120., 120.) => self.close_shortcut(Page::Sensors),
            Page::History if hit(600., 0., 120., 120.) => self.page = Page::Legend,
            Page::Legend if hit(0., 0., 120., 120.) => self.close_legend(),
            Page::Legend
                if self.history_metric() == Metric::Sensor(0) && hit(30., 351., 660., 80.) =>
            {
                self.page = Page::Units(crate::units::View::HistoryStandard);
            }
            Page::History if Segments::History.bounds().contains(pos) => {
                let Some(right) = Segments::History.pick(start, pos) else {
                    return false;
                };
                let w = if right { Window::Month } else { Window::Day };
                if self.window == w {
                    return false;
                }
                self.motion.select_segment(Segments::History, right);
                // Each of the two charts keeps its own selection and fractional scroll.
                let saved = self
                    .other_history_position
                    .replace((self.cursor, self.scroll));
                self.window = w;
                (self.cursor, self.scroll) = saved.unwrap_or((w.count() - 1, w.max_scroll()));
            }
            Page::History if hit(0., 268., 720., 342.) => {
                self.focus_slot(self.window.index(pos.x, self.scroll));
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(n: &mut Navigation, ms: u64, event: Pointer) {
        n.input_at(event, Duration::from_millis(ms));
    }

    #[test]
    fn short_swipe_switches_by_duration_and_bounces_by_velocity() {
        for (elapsed, hold, target, bounces) in [
            (38, 6, Page::Quick, true),
            (38, 180, Page::Quick, false),
            (38, 300, Page::Sensors, false),
            (400, 6, Page::Sensors, false),
        ] {
            let mut n = Navigation::co2();
            at(&mut n, 0, Pointer::Down(pos2(500., 380.)));
            at(&mut n, elapsed / 4, Pointer::Move(pos2(494., 380.)));
            assert!((n.motion.position(false) * 720. - 6.).abs() < 0.001);
            at(&mut n, elapsed, Pointer::Move(pos2(452., 380.)));
            let release = elapsed + hold;
            at(&mut n, release, Pointer::Up(pos2(452., 380.)));
            assert_eq!(n.page, target, "move {elapsed} ms, hold {hold} ms");
            let quick = target == Page::Quick;
            let mut prev = n.motion.position(quick);
            assert_eq!(n.motion.dot(quick), 0.);
            let mut peak = 0_f32;
            let mut returning = false;
            for ms in 1..=310 {
                n.tick_ui(Duration::from_millis(release + ms));
                let x = n.motion.position(quick);
                if bounces {
                    if x < prev {
                        returning = true
                    }
                    if returning {
                        assert!(x <= prev && x >= 1.)
                    }
                    peak = peak.max((x - 1.) * 720.);
                } else if quick {
                    assert!(x >= prev && x <= 1.);
                } else {
                    assert!(x >= 0. && x <= prev);
                    assert_eq!(n.motion.dot(false), 0.);
                }
                prev = x;
            }
            if bounces {
                assert!((3.0..=8.01).contains(&peak));
            }
            assert_eq!(prev, f32::from(quick));
            assert!(!n.motion.animating());
        }
    }

    #[test]
    fn fast_swipe_requires_twelve_pixels_and_includes_three_hundred_ms() {
        for (page, next, direction) in [
            (Page::Sensors, Page::Quick, -1.),
            (Page::Quick, Page::Sensors, 1.),
        ] {
            let quick = page == Page::Quick;
            let origin = f32::from(quick);
            for (distance, elapsed, target) in
                [(11., 300, page), (12., 300, next), (12., 301, page)]
            {
                let mut n = Navigation {
                    page,
                    ..Navigation::co2()
                };
                let end = pos2(360. + direction * distance, 380.);
                at(&mut n, 10, Pointer::Down(pos2(360., 380.)));
                at(&mut n, 25, Pointer::Move(pos2(360. + direction * 5., 380.)));
                assert_eq!(n.motion.position(quick), origin);
                at(&mut n, 40, Pointer::Move(end));
                assert!(
                    ((n.motion.position(quick) - origin) * 720. + direction * distance).abs()
                        < 0.001
                );
                at(&mut n, 10 + elapsed, Pointer::Up(end));
                assert_eq!(n.page, target, "{page:?}, {distance} px in {elapsed} ms");
            }
        }
    }

    #[test]
    fn slow_swipe_switches_only_after_crossing_half_the_screen() {
        for (page, next, direction) in [
            (Page::Sensors, Page::Quick, -1.),
            (Page::Quick, Page::Sensors, 1.),
        ] {
            let quick = page == Page::Quick;
            let origin = f32::from(quick);
            let start = pos2(360. - direction * 140., 380.);
            for (distance, target) in [(359., page), (361., next)] {
                let mut n = Navigation {
                    page,
                    ..Navigation::co2()
                };
                let end = pos2(start.x + direction * distance, start.y);
                at(&mut n, 10, Pointer::Down(start));
                at(&mut n, 410, Pointer::Move(end));
                assert!(
                    ((n.motion.position(quick) - origin) * 720. + direction * distance).abs()
                        < 0.001
                );
                at(&mut n, 510, Pointer::Up(end));
                assert_eq!(n.page, target, "{page:?}, {distance} px");
            }
        }
    }

    #[test]
    fn pulling_past_either_edge_resists_and_returns_without_bouncing() {
        for (page, direction) in [(Page::Sensors, 1.), (Page::Quick, -1.)] {
            let quick = page == Page::Quick;
            let origin = f32::from(quick);
            let mut n = Navigation {
                page,
                ..Navigation::co2()
            };
            at(&mut n, 10, Pointer::Down(pos2(360., 380.)));
            let end = pos2(360. + direction * 120., 380.);
            at(&mut n, 40, Pointer::Move(end));
            let pulled = n.motion.position(quick);
            let expected = 120_f32.powf(0.85) - 1.;
            assert!(((origin - pulled) * direction * 720. - expected).abs() < 0.001);
            at(&mut n, 45, Pointer::Up(end));
            assert_eq!(n.page, page);
            assert_eq!(n.motion.position(quick), pulled);
            let mut prev = expected + 0.001;
            for ms in 46..=355 {
                n.tick_ui(Duration::from_millis(ms));
                let offset = (origin - n.motion.position(quick)) * direction * 720.;
                assert!(offset >= 0. && offset <= prev);
                assert_eq!(n.motion.dot(quick), origin);
                prev = offset;
            }
            assert_eq!(n.motion.position(quick), origin);
            assert!(!n.motion.animating());
        }
    }

    #[test]
    fn grabbing_edge_return_keeps_the_current_offset() {
        for (page, direction) in [(Page::Sensors, 1.), (Page::Quick, -1.)] {
            let quick = page == Page::Quick;
            let origin = f32::from(quick);
            let mut n = Navigation {
                page,
                ..Navigation::co2()
            };
            let start = pos2(360., 380.);
            let end = pos2(start.x + direction * 120., start.y);
            at(&mut n, 10, Pointer::Down(start));
            at(&mut n, 40, Pointer::Move(end));
            at(&mut n, 45, Pointer::Up(end));
            let pulled = n.motion.position(quick);
            n.tick_ui(Duration::from_millis(75));
            let grab = n.motion.position(quick);
            assert!((origin - grab) * direction > 0.);
            assert!((grab - pulled) * direction > 0.);
            at(&mut n, 75, Pointer::Down(end));
            at(&mut n, 100, Pointer::Move(end));
            n.tick_ui(Duration::from_millis(200));
            assert_eq!(n.motion.position(quick), grab);
            at(&mut n, 200, Pointer::Up(end));
            assert_eq!(n.page, page);
            assert_eq!(n.motion.position(quick), grab);
            n.tick_ui(Duration::from_millis(510));
            assert_eq!(n.motion.position(quick), origin);
            assert!(!n.motion.animating());
        }
    }

    #[test]
    fn grabbing_slide_keeps_offset_and_reverses_without_tapping_quick_controls() {
        let mut n = Navigation::co2();
        at(&mut n, 10, Pointer::Down(pos2(600., 350.)));
        at(&mut n, 86, Pointer::Up(pos2(360., 350.)));
        assert_eq!(n.page, Page::Quick);
        n.tick_ui(Duration::from_millis(154));
        let x = n.motion.position(true);
        assert!((0.5..1.).contains(&x));
        at(&mut n, 154, Pointer::Down(pos2(350., 350.)));
        n.tick_ui(Duration::from_millis(500));
        assert_eq!(n.motion.position(true), x);
        at(&mut n, 500, Pointer::Up(pos2(350., 350.)));
        assert_eq!(n.page, Page::Quick);
        assert_eq!(n.motion.position(true), x);
        n.tick_ui(Duration::from_millis(523));
        let grab = n.motion.position(true);
        at(&mut n, 523, Pointer::Down(pos2(350., 350.)));
        at(&mut n, 550, Pointer::Move(pos2(394., 350.)));
        let y = n.motion.position(true);
        assert!(((grab - y) * 720. - 44.).abs() < 0.001);
        at(&mut n, 556, Pointer::Up(pos2(394., 350.)));
        assert_eq!(n.page, Page::Sensors);
        assert_eq!(n.motion.position(false), y);
        n.tick_ui(Duration::from_millis(900));
        assert_eq!(n.motion.position(false), 0.);
        assert!(!n.motion.animating());
    }

    #[test]
    fn menu_and_chart_flick_coast_only_after_a_fast_release() {
        for menu in [true, false] {
            for (elapsed, hold, coast) in [(32, 4, true), (32, 150, false), (400, 4, false)] {
                let mut n = Navigation::co2();
                if menu {
                    n.page = Page::Menu;
                } else {
                    n.open_history(Window::Day);
                }
                let start = n.scroll;
                let end = if menu {
                    pos2(300., 376.)
                } else {
                    pos2(324., 400.)
                };
                at(&mut n, 10, Pointer::Down(pos2(300., 400.)));
                at(&mut n, 10 + elapsed, Pointer::Move(end));
                let release = 10 + elapsed + hold;
                at(&mut n, release, Pointer::Up(end));
                assert_eq!((n.scroll - start).abs(), 24.);
                n.tick_ui(Duration::from_millis(release + 70));
                let distance = (n.scroll - start).abs();
                if coast {
                    assert!(distance > 50.);
                } else {
                    assert_eq!(distance, 24.);
                }
                n.tick_ui(Duration::from_millis(release + 1500));
                // The menu scroll bar fades for 400 ms after coasting ends.
                n.tick_ui(Duration::from_millis(release + 2000));
                assert!(!n.motion.animating());
            }
        }
    }
    fn drag(n: &mut Navigation, start: (f32, f32), end: (f32, f32)) {
        n.input(Pointer::Down(start.into()));
        n.input(Pointer::Move(end.into()));
        n.input(Pointer::Up(end.into()));
    }
    #[test]
    fn history_drag_tap_tabs_and_back() {
        let mut n = Navigation::co2();
        drag(&mut n, (648., 260.), (648., 260.));
        assert_eq!((n.page, n.cursor), (Page::History, 95));
        drag(&mut n, (465., 380.), (465., 380.));
        assert_eq!(n.cursor, 88);
        for _ in 0..4 {
            drag(&mut n, (45., 400.), (700., 400.));
        }
        assert_eq!(n.scroll, 0.);
        drag(&mut n, (73., 430.), (73., 430.));
        assert_eq!(n.cursor, 0);
        drag(&mut n, (520., 650.), (520., 650.));
        assert_eq!((n.window, n.cursor), (Window::Month, 29));
        for page in [Page::Legend, Page::History, Page::Sensors] {
            let x = if page == Page::Legend { 650. } else { 55. };
            drag(&mut n, (x, 50.), (x, 50.));
            assert_eq!(n.page, page);
        }
        assert_eq!(n.selected, 2);
    }
    #[test]
    fn button_cancel_does_not_count_as_a_touch_before_night() {
        let mut nav = Navigation::co2();
        let sec = Duration::from_secs;
        nav.screen.tick(sec(90), 23 * 3600 - 10, false);
        nav.power_key(true, sec(91));
        nav.power_key(false, sec(92));
        assert_eq!(nav.screen.mode, Mode::Off);
        nav.power_key(true, sec(94));
        nav.power_key(false, sec(95));
        assert_eq!(nav.screen.mode, Mode::Active);
        nav.screen.tick(sec(100), 23 * 3600, false);
        assert_eq!(nav.screen.mode, Mode::Off);

        let graph = pos2(650., 170.);
        nav.input_at(Pointer::Down(graph), sec(101));
        nav.input_at(Pointer::Up(graph), sec(102));
        assert_eq!(nav.page, Page::Sensors);
        nav.screen.tick(sec(161), 23 * 3600 + 61, false);
        assert_eq!(nav.screen.mode, Mode::Active);
        nav.screen.tick(sec(162), 23 * 3600 + 62, false);
        assert_eq!(nav.screen.mode, Mode::Off);
    }

    #[test]
    fn wake_consumes_the_whole_touch_and_button_events() {
        let mut nav = Navigation::co2();
        for mode in [Mode::Saver, Mode::Off] {
            nav.screen.mode = mode;
            drag(&mut nav, (650., 170.), (651., 171.));
            assert_eq!(nav.screen.mode, Mode::Active);
            assert_eq!(nav.page, Page::Sensors);
        }
        nav.input(Pointer::Down(pos2(650., 170.)));
        nav.power_key(true, Duration::from_secs(1));
        nav.power_key(false, Duration::from_millis(1180));
        nav.input(Pointer::Up(pos2(650., 170.)));
        assert_eq!(nav.screen.mode, Mode::Off);
        assert_eq!(nav.page, Page::Sensors);
    }
    #[test]
    fn regrab_light_on_the_way_out_and_return_without_activating_a_control() {
        let mut n = Navigation::co2();
        n.page = Page::Light;
        let prefs = n.screen.prefs;
        at(&mut n, 10, Pointer::Down(pos2(80., 290.)));
        at(&mut n, 90, Pointer::Up(pos2(320., 290.)));
        assert_eq!(n.page, Page::Sensors);
        n.tick_ui(Duration::from_millis(100));
        let current = n.motion.position(false);
        assert!(n.motion.sliding_light());
        at(&mut n, 100, Pointer::Down(pos2(550., 479.)));
        assert_eq!(n.motion.position(false), current);
        at(&mut n, 190, Pointer::Move(pos2(270., 479.)));
        assert!(n.motion.sliding_light());
        at(&mut n, 194, Pointer::Up(pos2(270., 479.)));
        n.tick_ui(Duration::from_secs(1));
        assert_eq!(n.page, Page::Light);
        assert!(!n.motion.sliding_light());
        assert_eq!(n.screen.prefs, prefs);
    }

    #[test]
    fn both_brightness_controls_share_one_persistent_preference() {
        use crate::screen::Preferences;
        let mut n = Navigation::co2();
        n.page = Page::Quick;
        n.screen.prefs.automatic = true;
        let tap = |n: &mut Navigation, x, y| drag(n, (x, y), (x, y));
        tap(&mut n, 355., 350.);
        tap(&mut n, 545., 380.);
        tap(&mut n, 354., 479.);
        assert_eq!(n.screen.brightness(), 510);
        tap(&mut n, 360., 645.);
        tap(&mut n, 550., 340.);
        tap(&mut n, 170., 410.);
        assert_eq!(n.page, Page::Screen);
        assert_eq!(n.screen.brightness(), 510);
        tap(&mut n, 465., 260.);
        assert_eq!(n.screen.brightness(), 755);
        tap(&mut n, 590., 160.);
        assert!(n.screen.prefs.automatic);
        let dir = std::env::temp_dir().join(format!("quick-light-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        n.screen.prefs.save(&dir).unwrap();
        let mut restored = Navigation::co2();
        restored.screen = Screen::new(Preferences::load_station(&dir, "").unwrap(), 90);
        std::fs::remove_file(dir.join("display.json")).unwrap();
        std::fs::remove_dir(dir).unwrap();
        drag(&mut restored, (640., 245.), (80., 245.));
        tap(&mut restored, 355., 350.);
        assert_eq!(restored.page, Page::Light);
        assert_eq!(restored.screen.brightness(), 90);
        tap(&mut restored, 545., 380.);
        assert_eq!(restored.screen.brightness(), 755);
    }

    #[test]
    fn swipe_out_of_light_keeps_selection_and_does_not_move_the_slider() {
        for automatic in [false, true] {
            let mut n = Navigation::co2();
            n.page = Page::Light;
            n.screen.prefs.automatic = automatic;
            n.screen.prefs.manual = 470;
            let selected = n.selected;
            let prefs = n.screen.prefs;
            at(&mut n, 10, Pointer::Down(pos2(90., 330.)));
            at(&mut n, 65, Pointer::Move(pos2(450., 330.)));
            assert_eq!(n.page, Page::Light);
            assert_eq!(n.motion.position(true), 0.5);
            at(&mut n, 72, Pointer::Up(pos2(450., 330.)));
            assert_eq!(n.page, Page::Sensors);
            assert_eq!(n.motion.position(false), 0.5);
            n.tick_ui(Duration::from_millis(700));
            assert_eq!(n.motion.position(false), 0.);
            assert_eq!(n.selected, selected);
            assert_eq!(n.screen.prefs, prefs);
            drag(&mut n, (650., 300.), (100., 300.));
            assert_eq!(n.page, Page::Quick);
            assert_eq!(n.motion.light(false), (0., 0.));
        }
    }

    #[test]
    fn light_drag_belongs_to_the_control_under_the_initial_touch() {
        let mut n = Navigation::co2();
        n.page = Page::Light;
        n.screen.prefs.automatic = false;
        n.screen.prefs.manual = 600;
        at(&mut n, 1, Pointer::Down(pos2(200., 479.)));
        at(&mut n, 81, Pointer::Move(pos2(620., 315.)));
        assert_eq!(n.screen.prefs.manual, 1000);
        assert!(n.motion.drag.is_none());
        at(&mut n, 82, Pointer::Cancel);
        assert_eq!(n.screen.prefs.manual, 600);
        at(&mut n, 120, Pointer::Down(pos2(100., 320.)));
        at(&mut n, 230, Pointer::Move(pos2(460., 479.)));
        assert_eq!(n.motion.position(true), 0.5);
        at(&mut n, 240, Pointer::Cancel);
        assert_eq!(n.page, Page::Light);
        assert_eq!(n.screen.prefs.manual, 600);
        assert_eq!(n.motion.position(true), 1.);
        assert!(!n.touching());
    }

    #[test]
    fn brightness_drag_is_bounded_and_cancel_does_not_save() {
        let mut nav = Navigation::co2();
        drag(&mut nav, (620., 350.), (140., 350.));
        drag(&mut nav, (350., 350.), (350., 350.));
        assert_eq!(nav.page, Page::Light);
        drag(&mut nav, (170., 479.), (690., 479.));
        assert_eq!(nav.screen.prefs.manual, 20);
        drag(&mut nav, (540., 380.), (540., 380.));
        drag(&mut nav, (170., 479.), (690., 479.));
        assert_eq!(nav.screen.prefs.manual, 1000);
        nav.input(Pointer::Down(pos2(540., 479.)));
        nav.input(Pointer::Move(pos2(55., 479.)));
        assert_eq!(nav.screen.prefs.manual, 20);
        nav.input(Pointer::Cancel);
        assert_eq!(nav.screen.prefs.manual, 1000);
        drag(&mut nav, (354., 479.), (354., 479.));
        assert_eq!(nav.screen.prefs.manual, 510);
    }
    #[test]
    fn night_wheel_requires_confirmation_and_adaptor_has_own_timeout() {
        let mut nav = Navigation::co2();
        let tap = |n: &mut Navigation, x, y| drag(n, (x, y), (x, y));
        nav.page = Page::AutoOff;
        tap(&mut nav, 100., 160.);
        tap(&mut nav, 100., 260.);
        drag(&mut nav, (200., 450.), (200., 366.));
        assert_eq!(nav.datetime.night_minutes(), 0);
        tap(&mut nav, 55., 55.);
        assert_eq!(nav.screen.prefs.from, 1380);
        tap(&mut nav, 100., 260.);
        tap(&mut nav, 510., 504.);
        tap(&mut nav, 660., 60.);
        assert_eq!(nav.screen.prefs.from, 1381);
        tap(&mut nav, 55., 55.);
        tap(&mut nav, 100., 260.);
        tap(&mut nav, 170., 345.);
        tap(&mut nav, 450., 155.);
        tap(&mut nav, 180., 455.);
        assert_eq!(
            (nav.screen.prefs.adapter_min, nav.screen.prefs.battery_min),
            (15, 30)
        );
    }
    #[test]
    fn navigate_and_scroll() {
        let mut n = Navigation::default();
        drag(&mut n, (650., 300.), (100., 300.));
        assert_eq!(n.page, Page::Quick);
        drag(&mut n, (552., 340.), (554., 344.));
        assert_eq!(n.page, Page::Menu);
        drag(&mut n, (220., 680.), (220., 90.));
        assert_eq!(n.scroll, MAX_SCROLL);
        drag(&mut n, (200., 125.), (200., 710.));
        assert_eq!(n.scroll, 0.);
        drag(&mut n, (60., 62.), (60., 65.));
        assert_eq!(n.page, Page::Quick);
        drag(&mut n, (100., 300.), (650., 300.));
        assert_eq!(n.page, Page::Sensors);
    }
    #[test]
    fn cancellation_and_gaps_do_not_switch_cards() {
        let mut n = Navigation::default();
        n.input(Pointer::Down(pos2(125., 480.)));
        n.input(Pointer::Cancel);
        n.input(Pointer::Up(pos2(125., 480.)));
        drag(&mut n, (354., 470.), (355., 471.));
        drag(&mut n, (122., 445.), (122., 525.));
        assert_eq!(n.selected, 0);
    }
}
