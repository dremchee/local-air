use super::{grid::menu_tile, segments::Segments};
use crate::about::Diagnostic;
use crate::input::geometry::{point, Area, Point};
use crate::settings;
use crate::touch::Pointer;
use crate::{app::App, screen::Mode};
use crate::{
    history::{Index, Metric, Series, Window},
    system::Power,
};
use air_ui::layout;
use std::time::Duration;

mod pinch;
mod tap;

/// Centre of the reference row of a legend that is scrolled to its end.
pub(crate) const STANDARD_Y: f32 = 668.;
pub(crate) const BACK: Area = Area::new(0., 0., 120., 120.);
pub(crate) const SETTINGS_SHORTCUT: Area = Area::new(600., 0., 120., 120.);
pub const MENU_HEIGHT: f32 = crate::SIDE as f32 - MENU_TOP;
pub const ROW_HEIGHT: f32 = layout::TILE_HEIGHT + layout::TILE_GAP;
pub const MENU_TOP: f32 = layout::HEADER;
pub const ROWS: usize = MENU_PAGES.len().div_ceil(2);
/// A button of the quick panel: the top left corner of its icon and the
/// area that answers taps. Drawing and taps read the same constants.
#[derive(Clone, Copy, Debug)]
pub struct QuickButton {
    pub icon: Point,
    pub hit: Area,
}

pub const QUICK_WIFI: QuickButton = QuickButton {
    icon: point(124., 327.),
    hit: Area::new(96., 295., 125., 120.),
};
pub const QUICK_LIGHT: QuickButton = QuickButton {
    icon: point(326., 316.),
    hit: Area::new(300., 296., 120., 120.),
};
pub const QUICK_SETTINGS: QuickButton = QuickButton {
    icon: point(529., 319.),
    hit: Area::new(500., 295., 125., 120.),
};
/// How far the brightness button rises when the slider opens, and how far
/// it moves left to stay centered over the slider.
pub const LIGHT_RISE: f32 = 147.;
pub const LIGHT_SHIFT: f32 = 6.;

pub(crate) const GRID_HEIGHT: f32 = (ROWS - 1) as f32 * ROW_HEIGHT + layout::TILE_HEIGHT;
pub const MAX_SCROLL: f32 = GRID_HEIGHT + settings::GAP - MENU_HEIGHT;
/// Settings tiles in grid order, two per row.
pub const MENU_PAGES: [Page; 13] = [
    Page::Screen,
    Page::Navigation,
    Page::Language,
    Page::DateTime(crate::datetime::View::Main),
    Page::Location(crate::location::View::Main),
    Page::Units(crate::units::View::Main),
    Page::Units(crate::units::View::Standard),
    Page::Offset(crate::offset::View::Sensors),
    Page::Web,
    Page::PrivateCloud,
    Page::Update,
    Page::Reset(crate::reset::View::Main),
    Page::About,
];

/// Scroll and centre of the tile that opens `page`, for scripted taps.
pub fn menu_tap(page: Page) -> Option<(f32, Point)> {
    let i = MENU_PAGES.iter().position(|&p| p == page)?;
    let top = (i / 2) as f32 * ROW_HEIGHT;
    let scroll = (top + 100. - MENU_HEIGHT).clamp(0., MAX_SCROLL);
    let x = menu_tile(i).min.x + 166.;
    Some((scroll, point(x, MENU_TOP + top - scroll + 50.)))
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    #[default]
    Sensors,
    Installation,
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
    SaverStyle,
    SaverOptions(crate::screen::options::View),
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
    /// The add-ons that have something to open.
    Addons,
    /// The screens and settings an add-on has.
    AddonMenu,
    /// A screen of an add-on.
    Addon(u8),
    /// The keyboard an add-on screen asked for.
    AddonInput(u8),
    /// The home page may move while the keyboard is open. Follow its owner.
    AddonHomeInput,
    /// A page of the home screen an add-on draws, left of the summary. Zero
    /// is the nearest one.
    AddonHome(u8),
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
                | Self::AddonInput(_)
                | Self::AddonHomeInput
        )
    }
    /// Only the handler that still owns the press may recognize a back swipe.
    pub(crate) fn swipes_back(self, from: Point, to: Point) -> bool {
        back_swipe(from, to)
            && !self.is_home()
            && !self.keyboard()
            && self != Self::Diagnostics(Diagnostic::Screen)
    }

    pub fn is_home(self) -> bool {
        matches!(
            self,
            Self::AddonHome(_) | Self::Summary | Self::Sensors | Self::Quick | Self::Light
        )
    }

    /// The place of a home page in the row: the summary, the readings, the
    /// quick panel.
    pub(crate) fn home_index(self) -> i8 {
        match self {
            Self::AddonHome(place) => -2 - place as i8,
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

fn back_swipe(from: Point, to: Point) -> bool {
    let delta = to - from;
    delta.x > 100. && delta.x >= 3. * delta.y.abs()
}

/// A press belongs to one handler until release or cancellation. Once
/// vertical scrolling starts, turning right cannot turn it into Back.
#[derive(Clone, Copy)]
pub(crate) struct Contact {
    pub start: Point,
    pub scroll: f32,
    pub stopped: bool,
    pub dragged: bool,
    pub scrolling: bool,
    inner_home: bool,
}

impl Contact {
    pub fn new(start: Point, scroll: f32, stopped: bool) -> Self {
        Self {
            start,
            scroll,
            stopped,
            dragged: false,
            scrolling: false,
            inner_home: false,
        }
    }

    pub fn track(&mut self, point: Point, vertical: bool, threshold: f32) {
        let delta = point - self.start;
        if !self.dragged && vertical && delta.y.abs() >= threshold && delta.y.abs() > delta.x.abs()
        {
            self.scrolling = true;
        }
        self.dragged |= self.scrolling || delta.x.abs().max(delta.y.abs()) >= 20.;
    }

    pub(crate) fn hits_shortcut(self, end: Point) -> bool {
        !self.dragged
            && !self.stopped
            && self.start.inside(SETTINGS_SHORTCUT)
            && end.inside(SETTINGS_SHORTCUT)
    }

    pub fn back(self, page: Page, end: Point) -> bool {
        !self.scrolling
            && (page.swipes_back(self.start, end)
                || (!self.dragged
                    && !self.stopped
                    && BACK.contains(self.start)
                    && end.inside(BACK)))
    }
}

/// Current page, selection, scroll and gesture state.
#[derive(Default)]
pub struct Navigation {
    pub page: Page,
    pub selected: usize,
    pub scroll: f32,
    pub motion: crate::motion::Motion,
    returns: Vec<Return>,
    went_back: bool,
    contact: Option<Contact>,
    held_level: u16,
    pub(crate) legend_limit: std::cell::Cell<f32>,
    // Layout knows the actual width in the current font, units and language.
    pub(crate) reading_bounds: std::cell::Cell<Option<(usize, Area)>>,
}

/// The selected history period and its own zoom and selection.
#[derive(Default)]
pub struct HistoryView {
    pub window: Window,
    pub cursor: usize,
    /// A request for the open graph is due or in flight.
    pub loading: bool,
    /// The loaded day and month graphs of `series_session`.
    pub(crate) series: [Option<Series>; 2],
    pub(crate) series_session: u64,
    index: Option<Index>,
    session: u64,
    pinch: Option<pinch::Pinch>,
    width: [Option<f32>; 2],
    other_position: Option<(usize, f32)>,
}

fn in_box(pos: Point, x: f32, y: f32, w: f32, h: f32) -> bool {
    pos.inside(Area::new(x, y, w, h))
}

impl HistoryView {
    pub fn session(&self) -> u64 {
        self.session
    }
}

impl Navigation {
    /// Remembers where to return when `to` is opened from `page`.
    pub(crate) fn remember(&mut self, page: Page, scroll: f32, to: Page) {
        if self.returns.len() == MAX_RETURNS {
            self.returns.remove(0);
        }
        self.returns.push(Return { page, scroll, to });
    }

    /// Moves to a page inside the same section with a backwards slide.
    pub(crate) fn step_back(&mut self, page: Page) {
        self.went_back = true;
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
}

impl App {
    /// Keep the operator's choice available to resets and backups while
    /// the station temporarily greys out the PM2.5 switch.
    pub fn sync_pm25(&mut self, ready: bool, saved: &crate::app::preferences::Preferences) -> bool {
        let changed = self.sensors.can_pm25 != ready;
        self.sensors.can_pm25 = ready;
        self.sensors.pm25_masked = !ready && saved.pm25.enabled;
        if !changed && ready {
            return false;
        }
        let p = &mut self.screen.prefs;
        let previous = p.pm25.enabled;
        p.pm25.enabled = ready && saved.pm25.enabled;
        p.pm25.run = saved.pm25.run;
        changed || previous != p.pm25.enabled
    }

    pub(crate) fn pm25_opt_in(&self) -> bool {
        self.screen.prefs.pm25.enabled || self.sensors.pm25_masked
    }

    pub(crate) fn sync_tvoc_warning(&mut self) -> bool {
        let changed = self
            .sensors
            .tvoc
            .sync_warning(self.screen.prefs.tvoc_warning_dismissed);
        if changed && self.navigation.page == Page::Sensors && self.power == Power::Closed {
            // A gesture begun before a modal change must not reach the other layer.
            self.navigation.contact = None;
            self.navigation.motion.cancel();
            if self.screen.mode == Mode::Active && !self.navigation.motion.now.is_zero() {
                self.navigation.motion.start_transition(!self.tvoc_modal());
            }
            return self.screen.mode == Mode::Active;
        }
        false
    }

    pub(crate) fn has_summary(&self) -> bool {
        self.screen.source_utc().is_some()
    }

    /// The place of the first home page. The add-on stands left of the
    /// summary, so it needs a trusted clock too.
    pub(crate) fn first_home(&self) -> i8 {
        match self.has_summary() {
            false => 0,
            true => -1 - self.addons.home_count(),
        }
    }

    // Drop a partial swipe as well as a nested weather page if the
    // trusted clock disappears while the user is looking at the summary.
    pub(crate) fn reconcile_summary(&mut self) {
        if self.has_summary() {
            return;
        }
        if self.is_summary_chart() {
            self.navigation.go_back(Page::Sensors);
        }
        if self.navigation.page == Page::Summary
            || (self.navigation.page.is_home()
                && self
                    .navigation
                    .motion
                    .position(self.navigation.page.home_index())
                    < 0.)
        {
            self.navigation.page = Page::Sensors;
            self.navigation.contact = None;
            self.navigation.motion.cancel();
        }
    }

    pub(crate) fn is_summary_chart(&self) -> bool {
        self.navigation.page == Page::Forecast
            && self
                .navigation
                .returns
                .last()
                .is_some_and(|r| r.page == Page::Summary && r.to == Page::Forecast)
    }

    /// Only ordinary settings pages with a free right-hand header slot.
    /// Setup, confirmations, editors with a save action and dialogs own their navigation.
    pub(crate) fn settings_shortcut(&self) -> Option<Page> {
        use crate::{datetime::View as Time, location::View as City, offset::View as Offset};
        if self.guide_pending() || self.power != Power::Closed {
            return None;
        }
        let available = match self.navigation.page {
            Page::Menu => return Some(Page::Sensors),
            Page::Screen
            | Page::Navigation
            | Page::Language
            | Page::AutoOff
            | Page::OffTimer(_)
            | Page::Night
            | Page::Saver
            | Page::SaverTimer
            | Page::SaverStyle
            | Page::SaverOptions(_)
            | Page::Pm25
            | Page::Pm25Window
            | Page::Pm25Interval
            | Page::Offset(Offset::Sensors | Offset::Visible | Offset::Main | Offset::Reset)
            | Page::Units(_)
            | Page::PrivateCloud
            | Page::MqttInfo
            | Page::Addons
            | Page::AddonMenu
            | Page::About
            | Page::Diagnostics(
                Diagnostic::Overview | Diagnostic::Sensor(_) | Diagnostic::System,
            )
            | Page::Location(City::Main | City::List) => true,
            Page::Web => self.connectivity.web.pending.is_none(),
            Page::Update => !self.maintenance.firmware.working(),
            Page::DateTime(Time::Main | Time::Zone) => !self.editors.datetime.recovering(),
            Page::Weather(_) => !self.editors.weather.busy(),
            _ => false,
        };
        available.then_some(Page::Menu)
    }

    pub(crate) fn follow_settings_shortcut(&mut self, target: Page) {
        self.clear_navigation_history();
        self.navigation.step_back(target);
    }

    pub(crate) fn clear_navigation_history(&mut self) {
        self.navigation.returns.clear();
        self.history.index = None;
        self.history.other_position = None;
        self.history.width = [None; 2];
        self.history.pinch = None;
        self.navigation.scroll = 0.;
    }

    /// Opens another section from the current screen, for example the
    /// setting a message asks for. Back from its top returns here.
    pub(crate) fn go_to(&mut self, page: Page) {
        self.navigation
            .remember(self.navigation.page, self.navigation.scroll, page);
        match page {
            Page::Wifi(_) => self.open_wifi(),
            Page::Weather(_) => self.open_weather(),
            page => self.navigation.page = page,
        }
    }

    /// Replies bypass input_at. Animate only actual page changes on a live display.
    pub(crate) fn reply_page(&mut self, page: Page, back: bool) {
        if self.navigation.page != page
            && !self.navigation.motion.now.is_zero()
            && self.screen.mode == Mode::Active
            && self.power == Power::Closed
        {
            self.navigation
                .motion
                .page(self.navigation.page, page, back);
        }
        self.navigation.page = page;
    }

    pub fn history_button_y(&self) -> f32 {
        self.screen.prefs.cards_shift()
            + if self.sensors.indices.is_some()
                && Index::for_card(self.navigation.selected).is_some()
            {
                143.
            } else {
                220.
            }
    }
    pub(crate) fn month_legend(&self) -> bool {
        self.history.window == Window::Month
            && self
                .navigation
                .returns
                .last()
                .is_some_and(|r| r.page == Page::History && r.to == Page::Legend)
    }

    fn open_legend(&mut self) {
        // Save horizontal chart position separately from vertical reading progress.
        self.go_to(Page::Legend);
        self.navigation.scroll = 0.;
        self.navigation.legend_limit.set(0.);
    }
    fn close_legend(&mut self) {
        self.navigation.go_back(Page::History);
    }
    pub fn history_metric(&self) -> Metric {
        self.history.index.map_or(
            Metric::Sensor(crate::SENSORS[self.navigation.selected]),
            Metric::Index,
        )
    }
    pub fn open_history(&mut self, window: Window) {
        self.history.index = None;
        self.start_history(window);
    }
    fn start_history(&mut self, window: Window) {
        self.history.session = self.history.session.wrapping_add(1);
        self.history.other_position = None;
        self.history.width = [None; 2];
        self.history.pinch = None;
        self.navigation.page = Page::History;
        self.history.window = window;
        self.navigation.scroll = window.max_scroll();
        self.history.cursor = window.count() - 1;
    }
    pub fn focus_slot(&mut self, index: usize) {
        self.history.cursor = index;
        let layout = self.history.layout();
        let x = layout.center(index, self.navigation.scroll);
        let margin = layout.inset();
        self.navigation.scroll = (self.navigation.scroll + x - x.clamp(margin, 720. - margin))
            .clamp(0., layout.max_scroll());
    }
    pub fn co2() -> Self {
        let mut app = Self::default();
        app.navigation.selected = 2;
        app
    }
    pub fn input(&mut self, event: Pointer) -> bool {
        self.input_at(event, Duration::ZERO)
    }

    pub fn open_web_approval(&mut self, request: crate::web::Approval) -> bool {
        if self.connectivity.web.pending.is_some()
            || (!self.connectivity.web.initial
                && matches!(request.purpose, crate::web::Purpose::Login))
            || !self.screen.prefs.web_enabled
            || self.power != Power::Closed
            || self.editors.datetime.recovering()
            || request.until <= std::time::Instant::now()
        {
            let _ = request.reply.send(false);
            return false;
        }
        // A finger already on the screen must never authorize the new request.
        let now = self.navigation.motion.now;
        self.input_at(Pointer::Cancel, now);
        self.navigation.motion.cancel();
        self.screen.wake(now);
        if self.navigation.page != Page::Web {
            self.navigation.returns.clear();
            self.navigation.scroll = MAX_SCROLL;
            self.navigation.page = Page::Web;
        }
        self.connectivity.web.pending = Some(request);
        true
    }
    pub fn touching(&self) -> bool {
        self.navigation.contact.is_some()
            || self.history.pinch.is_some()
            || self.maintenance.installation.press.is_some()
            || self.editors.datetime.touching()
            || self.connectivity.wifi.touching()
            || self.editors.location.touching()
            || self.editors.weather.touching()
            || self
                .focus()
                .is_some_and(|focus| self.focused(focus).touching())
    }
    // A scrollable page owns vertical gestures even before its first layout
    // measures the content, or when the entire translation fits.
    pub(super) fn vertical_range(&self) -> Option<f32> {
        Some(match self.navigation.page {
            Page::TvocHelp => self.sensors.tvoc.max_scroll.get(),
            Page::Legend => self.navigation.legend_limit.get(),
            Page::Diagnostics(Diagnostic::Overview) => 4. * settings::PITCH,
            Page::Diagnostics(Diagnostic::Processes) => self.processes_limit(),
            Page::About => self.about.max_scroll.get(),
            Page::SaverOptions(crate::screen::options::View::Eyes) => settings::PITCH,
            Page::SaverStyle => {
                let count = crate::screen::SAVERS.len() + self.addons.savers().count();
                if count <= 6 {
                    return None;
                }
                (count - 6) as f32 * settings::PITCH
            }
            Page::Addons if self.addons.scroll_limit() > 0. => self.addons.scroll_limit(),
            Page::AddonMenu if self.addons.open().scroll_limit() > 0. => {
                self.addons.open().scroll_limit()
            }
            Page::Menu => self.menu_limit(),
            _ => return None,
        })
    }

    pub(crate) fn menu_limit(&self) -> f32 {
        // With an even number of built-in tiles, add-ons start a new row.
        if MENU_PAGES.len().is_multiple_of(2) && self.addons.listed().next().is_some() {
            MAX_SCROLL + ROW_HEIGHT
        } else {
            MAX_SCROLL
        }
    }

    pub(crate) fn vertical_limit(&self) -> f32 {
        self.vertical_range().unwrap_or_default()
    }

    /// Settings may cover the forecast when a shorter report arrives.
    pub(crate) fn limit_forecast_scroll(&mut self, limit: f32) {
        for entry in &mut self.navigation.returns {
            if entry.page == Page::Forecast {
                entry.scroll = entry.scroll.min(limit);
            }
        }
        if self.navigation.page == Page::Forecast && self.navigation.scroll > limit {
            self.navigation.scroll = limit;
            self.cancel_forecast_contact();
        }
    }

    pub(crate) fn cancel_forecast_contact(&mut self) {
        self.navigation.contact = None;
        self.navigation.motion.cancel();
    }
    pub(crate) fn horizontal_limit(&self) -> f32 {
        if self.navigation.page == Page::Forecast {
            self.forecast.max_scroll()
        } else {
            self.history.layout().max_scroll()
        }
    }
    pub(crate) fn visual_scroll(&self) -> f32 {
        self.navigation
            .motion
            .visual(self.navigation.scroll)
            .round()
    }

    pub(crate) fn move_list(&mut self, x: f32) {
        self.navigation.scroll = x;
        if self.navigation.page == Page::History {
            let w = self.history.layout();
            let x = w.center(self.history.cursor, self.navigation.scroll);
            let margin = w.inset();
            self.history.cursor = w.index(x.clamp(margin, 720. - margin), self.navigation.scroll);
        }
    }
    pub fn input_at(&mut self, event: Pointer, now: Duration) -> bool {
        self.end_pinch();
        self.navigation.motion.now = now;
        // Nothing is left to return to once the user is home by any route.
        if self.navigation.page.is_home() {
            self.navigation.returns.clear();
        }
        let page = self.navigation.page;
        let before = self.screen.prefs;
        self.navigation.went_back = false;
        // The power button can change the mode before delivering Cancel.
        // Route cancellation to the editor that still owns the old contact.
        let asleep = self.screen.mode != Mode::Active;
        let routed = if asleep || self.screen.fading() {
            Pointer::Cancel
        } else {
            event
        };
        if matches!(routed, Pointer::Down(_) | Pointer::Cancel) {
            self.navigation.motion.clear_key_flash();
        }
        let mut changed = self.handle(routed, now);
        if asleep {
            changed = matches!(event, Pointer::Down(_));
            if changed {
                self.screen.wake_touch(now);
            }
        }
        changed |= self.preview_keys(page, routed);
        if page == Page::Update && self.navigation.page != page {
            self.maintenance.firmware.acknowledge();
        }
        if self.navigation.page != page
            && (self.navigation.page == Page::PrivateCloud || page == Page::PrivateCloud)
        {
            self.connectivity.mqtt.report = Default::default();
            self.connectivity.wifi_reconnect = Default::default();
        }
        // The installation dialog returns to the same chart or legend.
        if !matches!(
            self.navigation.page,
            Page::History | Page::Legend | Page::Installation
        ) {
            self.history.index = None;
        }
        if now.is_zero() && !matches!(event, Pointer::Down(_)) {
            self.navigation.motion.cancel();
        } else if page != self.navigation.page {
            if !(page.is_home()
                && self.navigation.page.is_home()
                && page.home_index() != self.navigation.page.home_index())
            {
                self.navigation
                    .motion
                    .page(page, self.navigation.page, self.navigation.went_back);
            }
        } else {
            let p = self.screen.prefs;
            let row_y = |i| settings::row(i).center().y;
            for (y, old, new) in [
                (
                    if page == Page::Light { 379. } else { row_y(0) },
                    before.automatic,
                    p.automatic,
                ),
                (row_y(4), before.percent, p.percent),
                (row_y(0), before.pm25.enabled, p.pm25.enabled),
                (
                    row_y(1),
                    before.pm25.measuring_at_night(),
                    p.pm25.measuring_at_night(),
                ),
                (row_y(0), !before.pm25.own_night, !p.pm25.own_night),
                (row_y(0), before.night, p.night),
                (row_y(0), before.wrap, p.wrap),
                (row_y(0), before.clock.h24, p.clock.h24),
                (row_y(1), before.clock.automatic, p.clock.automatic),
            ] {
                if old != new {
                    self.navigation.motion.switched(y, new);
                }
            }
            match page {
                Page::Pm25 | Page::Pm25Window if before.pm25 != p.pm25 => {
                    let rows = |prefs| settings::pm25::list(page, prefs, self.sensors.can_pm25);
                    if let (Some(old), Some(new)) = (rows(&before), rows(&p)) {
                        self.navigation.motion.rearrange(&old, &new);
                    }
                }
                Page::Night if before.night != p.night => {
                    let rows = |prefs| crate::screen::pages::list(page, prefs, &[]);
                    if let (Some(old), Some(new)) = (rows(&before), rows(&p)) {
                        self.navigation.motion.rearrange(&old, &new);
                    }
                }
                _ if before.clock.automatic != p.clock.automatic => {
                    self.rearrange_clock_rows(&before.clock)
                }
                _ => {}
            }
        }
        if self.navigation.page.keyboard() {
            self.navigation.motion.restart_caret();
        }
        changed
    }

    // Wi-Fi and city search have independent scroll and contact handling.
    // These two editors use the main tap recognizer and its drag threshold.
    fn preview_keys(&mut self, page: Page, event: Pointer) -> bool {
        let contact = match (self.navigation.contact, event) {
            (Some(c), Pointer::Down(p) | Pointer::Move(p)) => {
                (!c.dragged && self.power == Power::Closed).then_some((c.start, p))
            }
            _ => None,
        };
        match page {
            Page::Broker(crate::mqtt_settings::View::Input(_)) => {
                self.connectivity.mqtt.broker.keyboard.preview(contact)
            }
            Page::Offset(crate::offset::View::Keyboard) => self.editors.offset.preview(contact),
            Page::AddonInput(_) | Page::AddonHomeInput => {
                self.addons.open_mut().keyboard.preview(contact)
            }
            _ => false,
        }
    }

    fn handle(&mut self, event: Pointer, now: Duration) -> bool {
        if event != Pointer::Cancel {
            self.screen.touch(now);
        }
        if self.installation_input(event, now) {
            return true;
        }
        // The panel still handles Back and the swipe to it.
        if self.power == Power::Closed {
            if let Some(addon) = self.addons.touched(self.navigation.page) {
                addon.touch(event);
            }
        }
        if self.power == Power::Closed || event == Pointer::Cancel {
            if let Some(changed) = self.field_input(event, now) {
                return changed;
            }
        }
        if let Page::Wifi(view) = self.navigation.page {
            if self.power == Power::Closed {
                return self.wifi_input(view, event, now);
            }
        }
        if let Page::Location(view) = self.navigation.page {
            if self.power == Power::Closed {
                return self.location_input(view, event, now);
            }
        }
        if let Page::Weather(view) = self.navigation.page {
            if self.power == Power::Closed || event == Pointer::Cancel {
                return self.weather_input(view, event, now);
            }
        }
        if self.power == Power::Closed {
            match self.navigation.page {
                Page::DateTime(view) => return self.datetime_input(view, event, now),
                Page::NightTime(_) | Page::Pm25Time(_) => {
                    return self.datetime_input(crate::datetime::View::Time, event, now)
                }
                _ => (),
            }
        }
        let pos = match event {
            Pointer::Cancel => {
                self.sensors.tvoc.pressed = false;
                self.about.crosshair = None;
                self.navigation.motion.cancel();
                if self.navigation.contact.is_some() {
                    self.screen.prefs.manual = self.navigation.held_level;
                }
                self.navigation.contact = None;
                return true;
            }
            Pointer::Down(pos) => {
                if self.power == Power::Closed && self.navigation.page == Page::PrivateCloud {
                    self.connectivity.mqtt.report.begin();
                    self.connectivity.wifi_reconnect.begin();
                }
                if self.power == Power::Closed
                    && self.navigation.page == Page::Reset(crate::reset::View::Confirm)
                    && now < self.maintenance.reset_ready_at
                    && pos.inside(settings::dialog_buttons().1)
                {
                    self.navigation.contact = None;
                    return false;
                }
                // Never start a tap on a key (or a row behind it) that has
                // not yet arrived at its final hit rectangle.
                if self.power == Power::Closed
                    && matches!(self.navigation.page, Page::Offset(_))
                    && self.editors.offset.sliding(now)
                {
                    self.navigation.contact = None;
                    return false;
                }
                self.navigation.held_level = self.screen.prefs.manual;
                let home = self.power == Power::Closed && self.navigation.page.is_home();
                let footer = self.navigation.page == Page::About && pos.inside(settings::FOOTER);
                let stopped =
                    !home && !footer && self.navigation.motion.down(now, self.navigation.scroll);
                let mut contact = Contact::new(pos, self.navigation.scroll, stopped);
                // Keep the gesture with the page where the finger went down,
                // even if the add-on sends a new frame before release.
                if let Page::AddonHome(place) = self.navigation.page {
                    contact.inner_home =
                        home && self.addons.home(place).is_some_and(|a| a.has_inner_page());
                }
                self.navigation.contact = Some(contact);
                if self.tvoc_modal() {
                    self.sensors.tvoc.pressed = pos.inside(crate::app::tvoc::OK);
                    return self.sensors.tvoc.pressed;
                }
                if home && !contact.inner_home {
                    return self.navigation.motion.grab_page(self.navigation.page);
                }
                if self.power == Power::Closed
                    && self.navigation.page == Page::Diagnostics(Diagnostic::Screen)
                    && !in_box(pos, 0., 0., 120., 120.)
                {
                    self.about.crosshair = Some(pos);
                    return true;
                }
                return stopped;
            }
            Pointer::Move(pos) | Pointer::Up(pos) => pos,
        };
        let Some(mut contact) = self.navigation.contact.take() else {
            return false;
        };
        let start = contact.start;
        let scroll = contact.scroll;
        let delta = pos - start;
        let released = matches!(event, Pointer::Up(_));
        let active = self.power == Power::Closed;
        let vertical = active
            && start.y >= MENU_TOP
            && (self.navigation.page != Page::About || start.y < settings::FOOTER_EDGE)
            && self.vertical_range().is_some();
        let chart = active
            && ((self.navigation.page == Page::History && Self::on_plot(start))
                || (self.navigation.page == Page::Forecast
                    && self.forecast.max_scroll() > 0.
                    && (120.0..610.).contains(&start.y)));
        contact.track(pos, vertical, 8.);
        contact.dragged |= chart && delta.x.abs() >= 8.;
        if !released {
            self.navigation.contact = Some(contact);
        }
        if self.power != Power::Closed {
            if !released
                || contact.dragged
                || matches!(self.power, Power::Waiting | Power::Requested)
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
        if self.navigation.page == Page::Diagnostics(Diagnostic::Screen)
            && !in_box(start, 0., 0., 120., 120.)
        {
            self.about.crosshair = Some(pos);
            return true;
        }
        if self.tvoc_modal() {
            let button = crate::app::tvoc::OK;
            let pressed = !contact.dragged && start.inside(button) && pos.inside(button);
            self.sensors.tvoc.pressed = !released && pressed;
            if released && pressed {
                self.screen.prefs.tvoc_warning_dismissed = true;
                self.sync_tvoc_warning();
            }
            return true;
        }
        if contact.inner_home {
            return released
                && back_swipe(start, pos)
                && self
                    .addons
                    .touched(self.navigation.page)
                    .is_some_and(|a| a.leave_page());
        }
        let horizontal = delta.x.abs() > delta.y.abs() && delta.x.abs() >= 6.;
        // A gesture belongs to the slider if it started on its handle or
        // track, even when the finger subsequently leaves the row.
        let slider = match self.navigation.page {
            Page::Light => Some((162., 479.)),
            Page::Screen => Some((132., 260.)),
            _ => None,
        }
        .and_then(|(x, y)| {
            let span = 720. - 2. * x - 12.;
            in_box(start, x - 32., y - 40., span + 64., 80.).then_some((x, span))
        });
        if self.navigation.page.is_home()
            && (self.navigation.motion.drag.is_some() || (horizontal && slider.is_none()))
        {
            let first = self.first_home();
            let wrap = self.screen.prefs.wrap;
            let target =
                self.navigation
                    .motion
                    .swipe(delta.x, self.navigation.page, first, wrap, released);
            if released {
                self.navigation.page = target;
            }
            return true;
        }
        if contact.stopped && !contact.dragged {
            if released {
                self.navigation.motion.hide_bar();
            }
            return true;
        }
        let p = &mut self.screen.prefs;
        if let Some((x, span)) = slider {
            if !p.automatic && (released || contact.dragged) {
                p.manual = 20 + (980. * ((pos.x - x) / span).clamp(0., 1.)).round() as u16;
                return true;
            }
        }
        if released && !chart && slider.is_none() && contact.back(self.navigation.page, pos) {
            return self.back();
        }
        if contact.scrolling || (contact.dragged && chart) {
            let (raw, limit) = if vertical {
                (scroll - delta.y, self.vertical_limit())
            } else {
                (scroll - delta.x, self.horizontal_limit())
            };
            let next = self
                .navigation
                .motion
                .scroll_list(now, raw, limit, released, vertical);
            self.move_list(next);
            return true;
        }
        if !released || contact.dragged {
            return false;
        }
        if let Some(target) = self
            .settings_shortcut()
            .filter(|_| contact.hits_shortcut(pos))
        {
            self.follow_settings_shortcut(target);
            return true;
        }
        self.tap(start, pos, scroll)
    }
}

#[cfg(test)]
mod tests;
