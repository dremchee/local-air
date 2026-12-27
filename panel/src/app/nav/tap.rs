//! Back actions and taps on pages that share the main touch handler.
use super::*;
use crate::app::installation::{Phase, ENTRY, PRIMARY};

impl App {
    fn screen_action(&mut self, action: crate::screen::pages::Action) {
        use crate::screen::pages::Action;
        let p = &mut self.screen.prefs;
        match action {
            Action::Open(page) => {
                // The list of screensavers may scroll, from its top.
                if page == Page::Saver {
                    self.navigation.scroll = 0.;
                }
                self.navigation.page = page;
            }
            Action::Percent => p.percent = !p.percent,
            Action::Wrap => p.wrap = !p.wrap,
            Action::Effect(effect) => p.effect = effect,
            Action::Night => p.night = !p.night,
            Action::EditNight { from } => {
                self.editors
                    .datetime
                    .begin_night(if from { p.from } else { p.to });
                self.navigation.page = Page::NightTime(from);
            }
            Action::OffDelay { adapter, minutes } => {
                if adapter {
                    p.adapter_min = minutes
                } else {
                    p.battery_min = minutes
                }
            }
            Action::Saver(saver) => p.select_saver(saver),
            Action::AddonSaver(id) => p.select_addon_saver(id),
            Action::SaverDelay(minutes) => p.saver_min = minutes,
            Action::PreviewSaver => self.screen.show_saver(),
        }
    }

    fn addons_tap(&mut self, start: Point, pos: Point) -> bool {
        let scroll = self.navigation.scroll;
        let hit = |i: &usize| {
            let row = settings::row(*i).lowered(-scroll);
            let inside = |at: Point| at.inside(settings::LIST) && at.inside(row);
            inside(start) && inside(pos)
        };
        let count = self.addons.listed().count();
        let chosen = (0..count).find(hit);
        let Some(id) = chosen.and_then(|i| Some(self.addons.listed().nth(i)?.0.id.clone())) else {
            return false;
        };
        self.addons.choose(&id);
        // Back returns to the list where it was.
        self.go_to(Page::AddonMenu);
        self.navigation.scroll = 0.;
        true
    }

    fn addon_tap(&mut self, start: Point, pos: Point) -> bool {
        use crate::app::addon::Row;
        let scroll = self.navigation.scroll;
        let placed = |i: usize| settings::row(i).lowered(-scroll);
        // Rows that scrolled under the title take no taps.
        let hit = |i: &usize| {
            let inside = |at: Point| at.inside(settings::LIST) && at.inside(placed(*i));
            inside(start) && inside(pos)
        };
        let addon = self.addons.open_mut();
        let Some(index) = (0..addon.rows().count()).find(hit) else {
            return false;
        };
        let screens = addon.manifest.as_ref().map_or(0, |m| m.screens.len());
        let row = placed(index).center().y;
        // A row borrows the manifest, so take what the tap needs from it.
        let (open, toggle) = match addon.rows().nth(index) {
            Some(Row::Screen(screen, _)) => (Some(screen), false),
            Some(Row::Setting(s)) => {
                let toggle = matches!(s.kind, air_addon::wire::Kind::Toggle(_));
                (None, toggle)
            }
            None => return false,
        };
        if let Some(screen) = open {
            self.navigation.page = Page::Addon(screen);
        } else if let Some(value) = addon.change(index - screens) {
            if toggle {
                self.navigation.motion.switched(row, value != 0);
            }
        }
        true
    }

    fn pm25_action(&mut self, action: crate::settings::pm25::Action) {
        use crate::settings::pm25::{self, Action};
        let p = &mut self.screen.prefs;
        match action {
            Action::Sensor => p.pm25.set_enabled(!p.pm25.enabled),
            Action::Night => p.pm25.toggle_night(),
            Action::OpenInterval => self.navigation.page = Page::Pm25Interval,
            Action::OpenWindow => self.navigation.page = Page::Pm25Window,
            Action::OwnWindow => p.pm25.own_night = !p.pm25.own_night,
            Action::ScreenNight => self.go_to(Page::Night),
            Action::Edit { from } => {
                self.editors
                    .datetime
                    .begin_night(if from { p.pm25.from } else { p.pm25.to });
                self.navigation.page = Page::Pm25Time(from);
            }
            Action::Choose(row) => pm25::choose(p, row),
        }
    }

    /// The arrow and a completed swipe share the same action. Dialogs
    /// without an arrow only respond to their own buttons.
    pub(super) fn back(&mut self) -> bool {
        match self.navigation.page {
            Page::Installation => match self.maintenance.installation.phase {
                Phase::Confirm => {
                    self.maintenance.installation.phase = Phase::Offer;
                    self.navigation.go_back(Page::Sensors);
                }
                Phase::Restore | Phase::Failed | Phase::Power | Phase::RestoreFailed => {
                    self.maintenance.installation.phase = Phase::Confirm
                }
                Phase::Offline => {
                    self.maintenance.installation.phase = Phase::Hidden;
                    self.navigation.step_back(Page::Sensors);
                }
                _ => return false,
            },
            Page::Menu => self.navigation.step_back(Page::Quick),
            // The add-on goes back within its screen first.
            Page::Addon(_) if self.addons.open_mut().leave_page() => {}
            Page::Addon(_) => self.navigation.step_back(Page::AddonMenu),
            Page::AddonMenu => self.navigation.go_back(Page::Addons),
            Page::Addons => self.navigation.go_back(Page::Menu),
            Page::AddonInput(screen) => self.navigation.step_back(Page::Addon(screen)),
            Page::TvocHelp => self.navigation.step_back(Page::Sensors),
            Page::History => self.navigation.go_back(Page::Sensors),
            Page::Legend => self.close_legend(),
            Page::Forecast => self.forecast_back(),
            Page::Language | Page::About if self.screen.prefs.setup_pending => return false,
            Page::Update if self.maintenance.firmware.cancel() => {}
            Page::Language
            | Page::About
            | Page::Update
            | Page::PrivateCloud
            | Page::Screen
            | Page::Navigation => self.navigation.go_back(Page::Menu),
            Page::Web => {
                self.connectivity.web.approve(false);
                self.navigation.go_back(Page::Menu);
            }
            Page::MqttInfo => self.navigation.step_back(Page::PrivateCloud),
            Page::Pm25 => self
                .navigation
                .go_back(Page::Offset(crate::offset::View::Sensors)),
            Page::Pm25Interval | Page::Pm25Window => self.navigation.go_back(Page::Pm25),
            Page::Saver | Page::AutoOff => self.navigation.step_back(Page::Screen),
            Page::SaverTimer => self.navigation.step_back(Page::Saver),
            Page::SaverOptions(view) => self.navigation.step_back(view.parent()),
            Page::OffTimer(_) => self.navigation.step_back(Page::AutoOff),
            Page::Night => self.navigation.go_back(Page::AutoOff),
            Page::Diagnostics(view) => {
                if view == Diagnostic::Restore {
                    self.maintenance.firmware.cancel();
                }
                self.about.crosshair = None;
                match view {
                    Diagnostic::Overview => self.navigation.go_back(Page::About),
                    Diagnostic::Processes => {
                        self.navigation.scroll = 0.;
                        self.navigation
                            .step_back(Page::Diagnostics(Diagnostic::System));
                    }
                    _ => {
                        if view == Diagnostic::System {
                            self.navigation.scroll = self.about.diagnostics_scroll;
                        }
                        self.navigation
                            .step_back(Page::Diagnostics(Diagnostic::Overview));
                    }
                }
            }
            Page::Units(view) => self.units_back(view),
            Page::Broker(view) => self.broker_back(view),
            Page::Offset(view) => return self.offset_back(view),
            _ => return false,
        }
        true
    }

    pub(super) fn tap(&mut self, start: Point, pos: Point, scroll: f32) -> bool {
        if self.navigation.page == Page::Installation {
            let top = start.inside(PRIMARY) && pos.inside(PRIMARY);
            let bottom = start.inside(ENTRY) && pos.inside(ENTRY);
            self.maintenance.installation.phase = match self.maintenance.installation.phase {
                Phase::Confirm if top => Phase::Installing,
                Phase::Confirm if bottom && self.maintenance.installation.stock => Phase::Restore,
                Phase::Confirm if bottom => return self.back(),
                Phase::Restore if bottom => Phase::Confirm,
                Phase::Restore if top => Phase::Returning,
                Phase::Done | Phase::RestartFailed | Phase::RestartPower if bottom => {
                    Phase::RestartRequested
                }
                Phase::Offline | Phase::Failed | Phase::Power | Phase::RestoreFailed if bottom => {
                    return self.back()
                }
                _ => return false,
            };
            return true;
        }
        let web_switch =
            self.navigation.page == Page::Web && self.web_list().tap(start, pos).is_some();
        let language = (self.navigation.page == Page::Language)
            .then(|| self.language_list().tap(start, pos).copied())
            .flatten();
        let p = &mut self.screen.prefs;
        let row = |index| settings::hit(index, start, pos);
        let hit = |x, y, w, h| in_box(pos, x, y, w, h) && in_box(start, x, y, w, h);
        let info = settings::info_tapped(start, pos);
        let pressed = |button: QuickButton, dy: f32| {
            let area = button.hit.lowered(dy);
            pos.inside(area) && start.inside(area)
        };
        match self.navigation.page {
            Page::Sensors => {
                if self.navigation.selected == 1 && self.sensors.tvoc.hit_help(start, pos) {
                    self.navigation.scroll = 0.;
                    self.navigation.page = Page::TvocHelp;
                    return true;
                }
                if hit(585., self.history_button_y() - 24., 135., 128.) {
                    self.open_history(Window::Day);
                    return true;
                }
                if let Some(index) = self
                    .sensors
                    .indices
                    .and_then(|_| Index::for_card(self.navigation.selected))
                    .filter(|_| hit(540., 273. + self.screen.prefs.cards_shift(), 150., 40.))
                {
                    self.history.index = Some(index);
                    self.start_history(Window::Day);
                    return true;
                }
                if self
                    .navigation
                    .reading_bounds
                    .get()
                    .is_some_and(|(sensor, bounds)| {
                        sensor == self.navigation.selected
                            && start.inside(bounds)
                            && pos.inside(bounds)
                    })
                {
                    self.history.index = None;
                    self.open_legend();
                    return true;
                }
                let selected = self.navigation.selected;
                let Some((next, _, _)) = self
                    .screen
                    .prefs
                    .small_cards(selected)
                    .find(|&(_, x, y)| hit(x, y, 315., 104.))
                else {
                    return false;
                };
                let count = crate::KEYS.len();
                self.navigation
                    .motion
                    .select((next + count - selected) % count);
                self.navigation.selected = next;
                self.screen.prefs.card = next;
            }
            Page::Quick if pressed(QUICK_WIFI, 0.) => self.open_wifi(),
            Page::Quick if pressed(QUICK_SETTINGS, 0.) => {
                self.navigation.page = Page::Menu;
                self.navigation.scroll = 0.;
            }
            Page::Quick if pressed(QUICK_LIGHT, 0.) => self.navigation.page = Page::Light,
            Page::Light if pressed(QUICK_LIGHT, -LIGHT_RISE) || hit(290., 580., 140., 130.) => {
                self.navigation.page = Page::Quick
            }
            Page::Light if hit(448., 339., 182., 80.) => p.automatic = !p.automatic,
            Page::Menu if pos.y >= MENU_TOP && pos.y < MENU_TOP + MENU_HEIGHT => {
                let col = usize::from(pos.x >= menu_tile(1).min.x);
                let row = ((pos.y - MENU_TOP + self.navigation.scroll) / ROW_HEIGHT) as usize;
                let tile = menu_tile(row * 2 + col).lowered(-self.navigation.scroll);
                if !start.inside(tile) || !pos.inside(tile) {
                    return false;
                }
                let index = row * 2 + col;
                // The add-ons take the free cell after the other tiles.
                let addons = (index == MENU_PAGES.len() && self.addons.listed().next().is_some())
                    .then_some(Page::Addons);
                let Some(page) = MENU_PAGES.get(index).copied().or(addons) else {
                    return false;
                };
                if page == Page::PrivateCloud {
                    self.connectivity.mqtt.status = Default::default();
                    self.connectivity.mqtt.refresh = true;
                }
                // The page scrolls: it starts at the top and returns to the
                // menu where it was.
                if matches!(page, Page::About | Page::Addons) {
                    self.go_to(page);
                    self.navigation.scroll = 0.;
                } else {
                    self.navigation.page = page;
                }
            }
            Page::AddonMenu => return self.addon_tap(start, pos),
            Page::Addons => return self.addons_tap(start, pos),
            Page::AddonInput(screen) => match self.type_key(start, pos) {
                Some(crate::wifi::KeyboardKey::Submit) => self.enter_addon_text(screen),
                Some(_) => {}
                None => return false,
            },
            Page::Summary => {
                if !self.open_summary_chart(start, pos) {
                    return false;
                }
                self.navigation
                    .remember(Page::Summary, scroll, Page::Forecast);
            }
            Page::Forecast => return self.forecast_input(start, pos),
            Page::Update => return self.update_input(start, pos),
            Page::Broker(view) => return self.broker_input(view, start, pos),
            Page::Web if web_switch => {
                self.screen.prefs.web_enabled = !self.screen.prefs.web_enabled;
                self.connectivity.web.failed = false;
                self.navigation.motion.switched(
                    crate::settings::row(0).center().y,
                    self.screen.prefs.web_enabled,
                );
                if !self.screen.prefs.web_enabled {
                    self.connectivity.web.approve(false);
                }
            }
            Page::Web if self.connectivity.web.pending.is_some() => {
                let Some(allow) = settings::dialog_choice(start, pos) else {
                    return false;
                };
                self.connectivity.web.approve(allow);
            }
            Page::PrivateCloud | Page::MqttInfo => {
                use crate::app::mqtt::cloud::CloudAction;
                let detail = self.navigation.page == Page::MqttInfo;
                let Some(action) = self.cloud_list(detail).tap(start, pos).copied() else {
                    return false;
                };
                match action {
                    CloudAction::LocalMqtt => {
                        self.open_mqtt_settings();
                        self.navigation.page = Page::Broker(crate::mqtt_settings::View::Main);
                    }
                    CloudAction::Details => {
                        self.navigation.page = Page::MqttInfo;
                        self.connectivity.mqtt.refresh = true;
                    }
                    CloudAction::Refresh if detail => self.connectivity.mqtt.refresh = true,
                    CloudAction::Refresh => {
                        self.connectivity.mqtt.refresh = true;
                        self.connectivity.wifi_reconnect.submit();
                    }
                    CloudAction::Report => return self.connectivity.mqtt.report.submit(),
                }
            }
            Page::Reset(view) => return self.reset_input(view, start, pos),
            Page::Language if p.setup_pending && settings::footer_tapped(start, pos) => {
                self.open_wifi()
            }
            Page::About if settings::footer_tapped(start, pos) => {
                self.go_to(Page::Diagnostics(Diagnostic::Overview));
                self.navigation.scroll = 0.;
                self.about.journal.refresh();
            }
            Page::Diagnostics(view) => return self.diagnostic_input(view, start, pos),
            Page::Language => {
                let Some(locale) = language else {
                    return false;
                };
                if p.locale != locale {
                    self.editors.english_input = false;
                }
                p.locale = locale;
            }
            Page::Offset(view) => return self.offset_input(view, start, pos),
            Page::Pm25 | Page::Pm25Window | Page::Pm25Interval => {
                let Some(action) = crate::settings::pm25::tapped(
                    self.navigation.page,
                    p,
                    self.sensors.can_pm25,
                    start,
                    pos,
                ) else {
                    return false;
                };
                self.pm25_action(action);
            }
            Page::Units(view) => return self.units_input(view, start, pos),
            Page::SaverOptions(view) => return self.saver_options_input(view, start, pos),
            Page::Screen if settings::switch_hit(0, start, pos) => p.automatic = !p.automatic,
            Page::OffTimer(adapter) if row(0) => {
                let Some(right) = Segments::Power.pick(start, pos) else {
                    return false;
                };
                if adapter != right {
                    return false;
                }
                self.navigation.page = Page::OffTimer(!right);
            }
            Page::Screen
            | Page::Navigation
            | Page::AutoOff
            | Page::Night
            | Page::OffTimer(_)
            | Page::Saver
            | Page::SaverTimer => {
                let savers: Vec<_> = self.addons.savers().collect();
                let scrolls = self.navigation.page == Page::Saver && !savers.is_empty();
                let Some(action) = crate::screen::pages::list(self.navigation.page, p, &savers)
                    .map(|list| match scrolls {
                        true => list.scrolled(crate::settings::LIST, scroll),
                        false => list,
                    })
                    .and_then(|list| list.tap(start, pos).copied())
                else {
                    return false;
                };
                if let crate::screen::pages::Action::Saver(kind) = action {
                    use crate::screen::options::{View, MORE_WIDTH};
                    if let Some(view) = View::for_saver(kind) {
                        let more = |at: Point| at.x >= settings::LIST.max.x - MORE_WIDTH;
                        if more(start) != more(pos) {
                            return false;
                        }
                        if more(pos) {
                            self.navigation.page = Page::SaverOptions(view);
                            return true;
                        }
                    }
                }
                self.screen_action(action);
            }
            Page::History if info => self.open_legend(),
            Page::Legend
                if self.history_metric() == Metric::Sensor(crate::Sensor::Pm25)
                    && self.navigation.legend_limit.get() > 0.
                    && hit(
                        30.,
                        crate::nav::STANDARD_Y + self.navigation.legend_limit.get()
                            - scroll.round()
                            - 40.,
                        660.,
                        80.,
                    ) =>
            {
                self.go_to(Page::Units(crate::units::View::HistoryStandard));
                self.navigation.scroll = 0.;
            }
            Page::History if pos.inside(Segments::History.bounds()) => {
                let Some(right) = Segments::History.pick(start, pos) else {
                    return false;
                };
                let w = if right { Window::Month } else { Window::Day };
                if self.history.window == w {
                    return false;
                }
                self.navigation
                    .motion
                    .select_segment(Segments::History, right);
                // Each of the two charts keeps its own selection and fractional scroll.
                let saved = self
                    .history
                    .other_position
                    .replace((self.history.cursor, self.navigation.scroll));
                self.history.window = w;
                (self.history.cursor, self.navigation.scroll) =
                    saved.unwrap_or((w.count() - 1, w.max_scroll()));
            }
            Page::History if hit(0., 268., 720., 342.) => {
                self.focus_slot(self.history.layout().index(pos.x, self.navigation.scroll));
            }
            _ => return false,
        }
        true
    }
}
