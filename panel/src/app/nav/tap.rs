//! Back actions and taps on pages that share the main touch handler.
use super::*;
use crate::web::installation::{Phase, ENTRY, PRIMARY};

impl Navigation {
    fn screen_action(&mut self, action: crate::screen::pages::Action) {
        use crate::screen::pages::Action;
        let p = &mut self.screen.prefs;
        match action {
            Action::Open(page) => self.page = page,
            Action::Percent => p.percent = !p.percent,
            Action::Wrap => p.wrap = !p.wrap,
            Action::Effect(effect) => p.effect = effect,
            Action::Night => p.night = !p.night,
            Action::EditNight { from } => {
                self.datetime.begin_night(if from { p.from } else { p.to });
                self.page = Page::NightTime(from);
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
            Action::Sensor => {
                p.pm25_enabled = !p.pm25_enabled;
                if p.pm25_enabled {
                    p.pm25_run = p.pm25_run.wrapping_add(1);
                }
            }
            Action::Night => pm25::toggle(p),
            Action::OpenInterval => self.page = Page::Pm25Interval,
            Action::OpenWindow => self.page = Page::Pm25Window,
            Action::OwnWindow => p.pm25_own_night = !p.pm25_own_night,
            Action::ScreenNight => self.go_to(Page::Night),
            Action::Edit { from } => {
                self.datetime
                    .begin_night(if from { p.pm25_from } else { p.pm25_to });
                self.page = Page::Pm25Time(from);
            }
            Action::Choose(row) => pm25::choose(p, row),
        }
    }

    /// The arrow and a completed swipe share the same action. Dialogs
    /// without an arrow only respond to their own buttons.
    pub(super) fn back(&mut self) -> bool {
        match self.page {
            Page::Installation => match self.installation.phase {
                Phase::Confirm => {
                    self.installation.phase = Phase::Offer;
                    self.go_back(Page::Sensors);
                }
                Phase::Restore | Phase::Failed | Phase::Power | Phase::RestoreFailed => {
                    self.installation.phase = Phase::Confirm
                }
                Phase::Offline => {
                    self.installation.phase = Phase::Hidden;
                    self.step_back(Page::Sensors);
                }
                _ => return false,
            },
            Page::Menu => self.step_back(Page::Quick),
            Page::TvocHelp => self.step_back(Page::Sensors),
            Page::History => self.go_back(Page::Sensors),
            Page::Legend => self.close_legend(),
            Page::Forecast => self.forecast_back(),
            Page::Language | Page::About if self.screen.prefs.setup_pending => return false,
            Page::Update if self.firmware.cancel() => {}
            Page::Language
            | Page::About
            | Page::Update
            | Page::PrivateCloud
            | Page::Pm25
            | Page::Screen
            | Page::Navigation => self.go_back(Page::Menu),
            Page::Web => {
                self.web.approve(false);
                self.go_back(Page::Menu);
            }
            Page::MqttInfo => self.step_back(Page::PrivateCloud),
            Page::Pm25Interval | Page::Pm25Window => self.go_back(Page::Pm25),
            Page::Saver | Page::AutoOff => self.step_back(Page::Screen),
            Page::SaverTimer => self.step_back(Page::Saver),
            Page::OffTimer(_) => self.step_back(Page::AutoOff),
            Page::Night => self.go_back(Page::AutoOff),
            Page::Diagnostics(view) => {
                if view == Diagnostic::Restore {
                    self.firmware.cancel();
                }
                self.about.crosshair = None;
                if view == Diagnostic::Overview {
                    self.go_back(Page::About);
                } else {
                    self.step_back(Page::Diagnostics(Diagnostic::Overview));
                }
            }
            Page::Addons => self.go_back(Page::Menu),
            Page::HomeScreens => {
                self.step_back(Page::Addons);
                self.scroll = 0.;
            }
            Page::PackageSettings(_) => {
                self.step_back(Page::Addons);
                self.scroll = 0.;
            }
            Page::PackageScreen(package, _) => self.go_back(Page::PackageSettings(package)),
            Page::PackageText(package, _) => {
                self.package_keyboard = Default::default();
                self.step_back(Page::PackageSettings(package));
                self.scroll = 0.;
            }
            Page::PackageChoice(package, _) | Page::PackageNumber(package, _) => {
                self.step_back(Page::PackageSettings(package));
                self.scroll = 0.;
            }
            Page::Units(view) => self.units_back(view),
            Page::Broker(view) => self.broker_back(view),
            Page::Offset(view) => return self.offset_back(view),
            _ => return false,
        }
        true
    }

    pub(super) fn tap(&mut self, start: Pos2, pos: Pos2, scroll: f32) -> bool {
        if self.page == Page::Installation {
            let top = PRIMARY.contains(start) && PRIMARY.contains(pos);
            let bottom = ENTRY.contains(start) && ENTRY.contains(pos);
            self.installation.phase = match self.installation.phase {
                Phase::Confirm if top => Phase::Installing,
                Phase::Confirm if bottom && self.installation.stock => Phase::Restore,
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
        let web_switch = self.page == Page::Web && self.web_list().tap(start, pos).is_some();
        if let Some(handled) = self.package_tap(start, pos) {
            return handled;
        }
        let language = (self.page == Page::Language)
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
        match self.page {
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
                    self.open_legend();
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
            Page::Quick if pressed(QUICK_WIFI, 0.) => self.open_wifi(),
            Page::Quick if pressed(QUICK_SETTINGS, 0.) => {
                self.page = Page::Menu;
                self.scroll = 0.;
            }
            Page::Quick if pressed(QUICK_LIGHT, 0.) => self.page = Page::Light,
            Page::Light if pressed(QUICK_LIGHT, -LIGHT_RISE) || hit(290., 580., 140., 130.) => {
                self.page = Page::Quick
            }
            Page::Light if hit(448., 339., 182., 80.) => p.automatic = !p.automatic,
            Page::Menu if pos.y >= MENU_TOP && pos.y < MENU_TOP + MENU_HEIGHT => {
                let col = usize::from(pos.x >= MENU_GRID.cell(1).left());
                let row = ((pos.y - MENU_TOP + self.scroll) / ROW_HEIGHT) as usize;
                let tile = MENU_GRID.cell(row * 2 + col);
                if !hit(
                    tile.left(),
                    tile.top() - self.scroll,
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
                    self.mqtt = Default::default();
                    self.mqtt_refresh = true;
                }
                // Scrolling pages start at the top and return to the menu
                // where it was.
                if matches!(page, Page::About | Page::Addons) {
                    self.go_to(page);
                    self.scroll = 0.;
                } else {
                    self.page = page;
                }
            }
            Page::Summary => {
                if !self.open_summary_chart(start, pos) {
                    return false;
                }
                self.remember(Page::Summary, scroll, Page::Forecast);
            }
            Page::Forecast => return self.forecast_input(start, pos),
            Page::Update => return self.update_input(start, pos),
            Page::Broker(view) => return self.broker_input(view, start, pos),
            Page::Web if web_switch => {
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
            Page::Web if self.web.pending.is_some() => {
                let Some(allow) = settings::dialog_choice(start, pos) else {
                    return false;
                };
                self.web.approve(allow);
            }
            Page::PrivateCloud | Page::MqttInfo => {
                use crate::ui::mqtt::CloudAction;
                let detail = self.page == Page::MqttInfo;
                let Some(action) = self.cloud_list(detail).tap(start, pos).copied() else {
                    return false;
                };
                match action {
                    CloudAction::LocalMqtt => {
                        self.open_mqtt_settings();
                        self.page = Page::Broker(crate::mqtt_settings::View::Main);
                    }
                    CloudAction::Details => {
                        self.page = Page::MqttInfo;
                        self.mqtt_refresh = true;
                    }
                    CloudAction::Refresh if detail => self.mqtt_refresh = true,
                    CloudAction::Refresh => {
                        self.mqtt_refresh = true;
                        self.wifi_reconnect.submit();
                    }
                    CloudAction::Report => return self.mqtt_report.submit(),
                }
            }
            Page::Reset(view) => return self.reset_input(view, start, pos),
            Page::Language if p.setup_pending && settings::footer_tapped(start, pos) => {
                self.open_wifi()
            }
            Page::About if settings::footer_tapped(start, pos) => {
                self.go_to(Page::Diagnostics(Diagnostic::Overview));
                self.scroll = 0.;
                self.about.journal.refresh();
            }
            Page::Diagnostics(view) => return self.diagnostic_input(view, start, pos),
            Page::Language => {
                let Some(locale) = language else {
                    return false;
                };
                if p.locale != locale {
                    self.english_input = false;
                }
                p.locale = locale;
            }
            Page::Offset(view) => return self.offset_input(view, start, pos),
            Page::Pm25 | Page::Pm25Window | Page::Pm25Interval => {
                let empty = (String::new(), egui::Color32::TRANSPARENT);
                let Some(action) = crate::settings::pm25::list(self.page, p, self.can_pm25, empty)
                    .and_then(|list| list.tap(start, pos).copied())
                else {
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
                self.page = Page::OffTimer(!right);
            }
            Page::Screen
            | Page::Navigation
            | Page::AutoOff
            | Page::Night
            | Page::OffTimer(_)
            | Page::Saver
            | Page::SaverTimer => {
                let Some(action) = crate::screen::pages::list(self.page, p)
                    .and_then(|list| list.tap(start, pos).copied())
                else {
                    return false;
                };
                self.screen_action(action);
            }
            Page::History if info => self.open_legend(),
            Page::Legend
                if self.history_metric() == Metric::Sensor(crate::Sensor::Pm25)
                    && self.legend_limit.get() > 0.
                    && hit(
                        30.,
                        crate::ui::history::legend::STANDARD_Y + self.legend_limit.get()
                            - scroll.round()
                            - 40.,
                        660.,
                        80.,
                    ) =>
            {
                self.go_to(Page::Units(crate::units::View::HistoryStandard));
                self.scroll = 0.;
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
                self.focus_slot(self.history_layout().index(pos.x, self.scroll));
            }
            _ => return false,
        }
        true
    }
}
