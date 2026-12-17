//! Taps on each page once a press is released without dragging.
use super::*;

impl Navigation {
    pub(super) fn tap(&mut self, start: Pos2, pos: Pos2, scroll: f32) -> bool {
        let p = &mut self.screen.prefs;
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
                self.screen.prefs.card = self.selected;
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
                    0 => Page::Screen,
                    1 => Page::Navigation,
                    2 => Page::Language,
                    3 => Page::DateTime(crate::datetime::View::Main),
                    4 => Page::Location(crate::location::View::Main),
                    5 => Page::Units(crate::units::View::Main),
                    6 => Page::Units(crate::units::View::Standard),
                    7 => Page::Pm25,
                    8 => Page::Offset(crate::offset::View::Main),
                    9 => Page::Offset(crate::offset::View::Reset),
                    10 => Page::Web,
                    11 => {
                        self.mqtt = Default::default();
                        self.mqtt_refresh = true;
                        Page::PrivateCloud
                    }
                    12 => Page::Update,
                    13 => Page::Reset(crate::reset::View::Main),
                    14 => Page::About,
                    _ => return false,
                };
            }
            Page::Update if hit(0., 0., 120., 120.) => self.go_back(Page::Menu),
            Page::Summary => {
                if !self.open_summary_chart(start, pos) {
                    return false;
                }
                self.remember(Page::Summary, scroll, Page::Forecast);
            }
            Page::Forecast => return self.forecast_input(start, pos),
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
                self.go_back(Page::Menu);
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
            Page::Web if self.web.pending.is_some() && hit(60., 620., 270., 80.) => {
                self.web.approve(false)
            }
            Page::Web if self.web.pending.is_some() && hit(390., 620., 270., 80.) => {
                self.web.approve(true)
            }
            Page::PrivateCloud if hit(0., 0., 120., 120.) => self.go_back(Page::Menu),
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
                self.go_back(Page::Menu)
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
            Page::Pm25 if settings::switch_hit(2, start, pos) => crate::settings::pm25::toggle(p),
            Page::Pm25 if crate::settings::pm25::measuring(p) && row(3) => {
                self.page = Page::Pm25Interval
            }
            Page::Pm25 if row(crate::settings::pm25::window_row(p)) => self.page = Page::Pm25Window,
            Page::Pm25Window if settings::switch_hit(0, start, pos) => {
                p.pm25_own_night = !p.pm25_own_night
            }
            Page::Pm25Window if !p.pm25_own_night && row(1) => self.go_to(Page::Night),
            Page::Pm25Window if p.pm25_own_night && (row(1) || row(2)) => {
                let from = row(1);
                self.datetime
                    .begin_night(if from { p.pm25_from } else { p.pm25_to });
                self.page = Page::Pm25Time(from);
            }
            Page::Pm25Interval if pos.y >= settings::top(0) => {
                let i = ((pos.y - settings::top(0)) / settings::PITCH) as usize;
                if i >= crate::settings::pm25::CHOICES.len() || !row(i) {
                    return false;
                }
                crate::settings::pm25::choose(p, i);
            }
            Page::Pm25 if hit(0., 0., 120., 120.) => self.go_back(Page::Menu),
            Page::Pm25Interval | Page::Pm25Window if hit(0., 0., 120., 120.) => {
                self.go_back(Page::Pm25)
            }
            Page::Units(view) => return self.units_input(view, start, pos),
            Page::Screen if settings::switch_hit(0, start, pos) => p.automatic = !p.automatic,
            Page::Screen if row(2) => self.page = Page::Saver,
            Page::Screen if row(3) => self.page = Page::AutoOff,
            Page::Screen if settings::switch_hit(4, start, pos) => p.percent = !p.percent,
            Page::Navigation if settings::switch_hit(0, start, pos) => p.wrap = !p.wrap,
            Page::Navigation if pos.y >= settings::top(2) => {
                let i = ((pos.y - settings::top(2)) / settings::PITCH) as usize;
                if i >= EFFECTS.len() || !row(i + 2) {
                    return false;
                }
                p.effect = EFFECTS[i];
            }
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
            Page::Screen if hit(0., 0., 120., 120.) => self.go_back(Page::Menu),
            Page::Navigation if hit(0., 0., 120., 120.) => self.go_back(Page::Menu),
            Page::Saver | Page::AutoOff if hit(0., 0., 120., 120.) => self.page = Page::Screen,
            Page::SaverTimer if hit(0., 0., 120., 120.) => self.page = Page::Saver,
            Page::OffTimer(_) if hit(0., 0., 120., 120.) => self.page = Page::AutoOff,
            // Back to the PM2.5 night page when it opened the screen's window.
            Page::Night if hit(0., 0., 120., 120.) => self.go_back(Page::AutoOff),
            Page::Menu if hit(0., 0., 120., 120.) => self.page = Page::Quick,
            Page::History if hit(0., 0., 120., 120.) => self.go_back(Page::Sensors),
            Page::History if hit(600., 0., 120., 120.) => self.page = Page::Legend,
            Page::Legend if hit(0., 0., 120., 120.) => self.close_legend(),
            Page::Legend
                if self.history_metric() == Metric::Sensor(0)
                    && hit(30., crate::ui::history::legend::STANDARD_Y - 40., 660., 80.) =>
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
