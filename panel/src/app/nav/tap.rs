//! Back actions and taps on pages that share the main touch handler.
use super::*;
use crate::app::installation::{Phase, ENTRY, PRIMARY};

impl App {
    fn screen_action(&mut self, action: crate::screen::pages::Action) {
        use crate::screen::pages::Action;
        let p = &mut self.screen.prefs;
        match action {
            Action::Open(page) => self.navigation.page = page,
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
            Action::SaverDelay(minutes) => p.saver_min = minutes,
            Action::PreviewSaver => self.screen.show_saver(),
        }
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
            | Page::Pm25
            | Page::Screen
            | Page::Navigation => self.navigation.go_back(Page::Menu),
            Page::Web => {
                self.connectivity.web.approve(false);
                self.navigation.go_back(Page::Menu);
            }
            Page::MqttInfo => self.navigation.step_back(Page::PrivateCloud),
            Page::Pm25Interval | Page::Pm25Window => self.navigation.go_back(Page::Pm25),
            Page::Saver | Page::AutoOff => self.navigation.step_back(Page::Screen),
            Page::SaverTimer => self.navigation.step_back(Page::Saver),
            Page::OffTimer(_) => self.navigation.step_back(Page::AutoOff),
            Page::Night => self.navigation.go_back(Page::AutoOff),
            Page::Diagnostics(view) => {
                if view == Diagnostic::Restore {
                    self.maintenance.firmware.cancel();
                }
                self.about.crosshair = None;
                if view == Diagnostic::Overview {
                    self.navigation.go_back(Page::About);
                } else {
                    self.navigation
                        .step_back(Page::Diagnostics(Diagnostic::Overview));
                }
            }
            Page::Addons => self.navigation.go_back(Page::Menu),
            Page::HomeScreens => {
                self.navigation.step_back(Page::Addons);
                self.navigation.scroll = 0.;
            }
            Page::PackageSettings(_) => {
                self.navigation.step_back(Page::Addons);
                self.navigation.scroll = 0.;
            }
            Page::PackageScreen(package, _) => {
                self.navigation.go_back(Page::PackageSettings(package))
            }
            Page::PackageText(package, _) => {
                self.editors.package_keyboard = Default::default();
                self.navigation.step_back(Page::PackageSettings(package));
                self.navigation.scroll = 0.;
            }
            Page::PackageChoice(package, _) | Page::PackageNumber(package, _) => {
                self.navigation.step_back(Page::PackageSettings(package));
                self.navigation.scroll = 0.;
            }
            Page::Units(view) => self.units_back(view),
            Page::Broker(view) => self.broker_back(view),
            Page::Offset(view) => return self.offset_back(view),
            _ => return false,
        }
        true
    }

    pub(super) fn tap(&mut self, start: Pos2, pos: Pos2, scroll: f32) -> bool {
        if self.navigation.page == Page::Installation {
            let top = PRIMARY.contains(start) && PRIMARY.contains(pos);
            let bottom = ENTRY.contains(start) && ENTRY.contains(pos);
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
        if let Some(handled) = self.package_tap(start, pos) {
            return handled;
        }
        let language = (self.navigation.page == Page::Language)
            .then(|| self.language_list().tap(start, pos).copied())
            .flatten();
        let p = &mut self.screen.prefs;
        let row = |index| settings::hit(index, start, pos);
        let hit = |x, y, w, h| in_box(pos, x, y, w, h) && in_box(start, x, y, w, h);
        let touch = air_ui::widget::InfoButton::touch();
        let info = touch.contains(pos) && touch.contains(start);
        let pressed = |button: QuickButton, dy: f32| {
            let area = button.hit.translate(vec2(0., dy));
            area.contains(pos) && area.contains(start)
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
                    .filter(|_| hit(540., 273., 150., 40.))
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
                            && bounds.contains(start)
                            && bounds.contains(pos)
                    })
                {
                    self.history.index = None;
                    self.open_legend();
                    return true;
                }
                let Some((offset, _, _)) =
                    CARDS.into_iter().find(|&(_, x, y)| hit(x, y, 315., 104.))
                else {
                    return false;
                };
                self.navigation.motion.select(offset);
                self.navigation.selected = (self.navigation.selected + offset) % 5;
                self.screen.prefs.card = self.navigation.selected;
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
                let col = usize::from(pos.x >= MENU_GRID.cell(1).left());
                let row = ((pos.y - MENU_TOP + self.navigation.scroll) / ROW_HEIGHT) as usize;
                let tile = MENU_GRID.cell(row * 2 + col);
                if !hit(
                    tile.left(),
                    tile.top() - self.navigation.scroll,
                    tile.width(),
                    tile.height(),
                ) {
                    return false;
                }
                let index = row * 2 + col;
                let addons = index == ADDONS_TILE && !self.packages.is_empty();
                let Some(page) = MENU_PAGES
                    .get(index)
                    .copied()
                    .or(addons.then_some(Page::Addons))
                else {
                    return false;
                };
                if page == Page::PrivateCloud {
                    self.connectivity.mqtt.status = Default::default();
                    self.connectivity.mqtt.refresh = true;
                }
                // Scrolling pages start at the top and return to the menu
                // where it was.
                if matches!(page, Page::About | Page::Addons) {
                    self.go_to(page);
                    self.navigation.scroll = 0.;
                } else {
                    self.navigation.page = page;
                }
            }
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
                use crate::ui::mqtt::CloudAction;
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
                let empty = (String::new(), egui::Color32::TRANSPARENT);
                let Some(action) = crate::settings::pm25::list(
                    self.navigation.page,
                    p,
                    self.sensors.can_pm25,
                    empty,
                )
                .and_then(|list| list.tap(start, pos).copied()) else {
                    return false;
                };
                self.pm25_action(action);
            }
            Page::Units(view) => return self.units_input(view, start, pos),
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
                let Some(action) = crate::screen::pages::list(self.navigation.page, p)
                    .and_then(|list| list.tap(start, pos).copied())
                else {
                    return false;
                };
                self.screen_action(action);
            }
            Page::History if info => self.open_legend(),
            Page::Legend
                if self.history_metric() == Metric::Sensor(crate::Sensor::Pm25)
                    && self.navigation.legend_limit.get() > 0.
                    && hit(
                        30.,
                        crate::ui::history::legend::STANDARD_Y + self.navigation.legend_limit.get()
                            - scroll.round()
                            - 40.,
                        660.,
                        80.,
                    ) =>
            {
                self.go_to(Page::Units(crate::units::View::HistoryStandard));
                self.navigation.scroll = 0.;
            }
            Page::History if Segments::History.bounds().contains(pos) => {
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
