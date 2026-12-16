//! Keep the familiar settings entry points, with no vendor pairing or OTA requests.
use crate::ui::widgets::{fit_font, fit_label};
use crate::ui::*;
use crate::{mqtt_panel::Status, update::State};

const WHITE: Color32 = Color32::WHITE;
const MUTED: Color32 = Color32::from_rgb(161, 163, 177);

fn paragraph(p: &Painter, y: f32, text: &str, color: Color32, height: f32) {
    let mut size = 27.;
    loop {
        let g = p.layout(text.to_owned(), FontId::proportional(size), color, 600.);
        if g.size().y <= height || size <= 21. {
            debug_assert!(g.size().y <= height, "{text}");
            p.galley(pos2(60., y), g, color);
            break;
        }
        size -= 1.;
    }
}

fn line(p: &Painter, y: f32, key: &str, value: &str) {
    fit_label(p, 60., y, Align2::LEFT_CENTER, key, MUTED, 305.);
    fit_label(p, 660., y, Align2::RIGHT_CENTER, value, WHITE, 275.);
}

fn subscription(id: &str) -> String {
    let scope = if id.starts_with("local_air_sim_") {
        "sim"
    } else {
        "device"
    };
    format!("local-air/{scope}/{id}/+/state")
}

impl Egui {
    pub(in crate::ui) fn services_page(&self, p: &Painter) -> bool {
        let title = match self.nav.page {
            Page::Plus => Key::QingpingPlus,
            Page::Iot => Key::QingpingIot,
            Page::Automation => Key::Automation,
            Page::Update => Key::SystemUpdate,
            _ => return false,
        };
        let locale = self.nav.screen.prefs.locale;
        let t = |k| locale.text(k);
        self.image(p, "back", 30., 30.);
        fit_label(p, 130., 60., Align2::LEFT_CENTER, t(title), WHITE, 550.);
        match self.nav.page {
            Page::Plus => {
                paragraph(p, 124., t(Key::CloudOff), MUTED, 60.);
                paragraph(p, 190., t(Key::LocalHistory), WHITE, 66.);
                let place = self.nav.screen.prefs.location;
                let name = self.nav.forecast.place_name(&self.nav.screen);
                if place.key().is_some() || name.is_some() {
                    line(
                        p,
                        285.,
                        t(Key::Location),
                        name.unwrap_or_else(|| place.label(locale)),
                    );
                }
                let i = self.nav.selected;
                let reading = &self.values[i];
                let value = if reading.value.is_some() {
                    format!(
                        "{} {}",
                        reading.display,
                        self.nav.screen.prefs.units.localized_label(i, locale)
                    )
                } else {
                    t(reading.message()).to_owned()
                };
                line(p, 350., t(NAMES[i]), &value);
                // The device font has no subscript two. Match the main sensor cards.
                if i == 2 {
                    let width = p
                        .layout_no_wrap(t(Key::Co).into(), FontId::proportional(30.), MUTED)
                        .size()
                        .x;
                    p.text(
                        pos2(61. + width, 355.),
                        Align2::LEFT_CENTER,
                        "2",
                        FontId::proportional(22.),
                        MUTED,
                    );
                }
                if self.nav.forecast.available() {
                    self.option(
                        p,
                        620.,
                        t(Key::ForecastOutdoor),
                        if self.nav.forecast.live() {
                            "Open-Meteo"
                        } else {
                            t(Key::ForecastDemo)
                        },
                        None,
                    );
                }
                for (y, range) in [(420., Key::DayRange), (520., Key::MonthRange)] {
                    self.option(p, y, t(Key::History), t(range), None);
                }
            }
            Page::Iot | Page::Automation => {
                let automation = self.nav.page == Page::Automation;
                if automation {
                    paragraph(p, 134., t(Key::LocalRules), WHITE, 128.);
                } else {
                    paragraph(p, 128., t(Key::CloudOff), MUTED, 68.);
                    paragraph(p, 203., t(Key::LocalReports), WHITE, 100.);
                }
                let status = self.nav.mqtt_status_key();
                line(p, 335., t(Key::MqttStatus), t(status));
                match &self.nav.mqtt {
                    Status::Configured {
                        id,
                        discovery,
                        format,
                        ..
                    } => {
                        if automation {
                            let state = if *discovery {
                                Key::MqttEnabled
                            } else {
                                Key::Disabled
                            };
                            line(p, 405., "HA Discovery", t(state));
                            p.text(
                                pos2(60., 470.),
                                Align2::LEFT_CENTER,
                                t(Key::Topics),
                                FontId::proportional(26.),
                                MUTED,
                            );
                            let topic = match format {
                                mqtt_profile::Format::Qingping => "qingping/+/up".to_owned(),
                                mqtt_profile::Format::LocalAir => subscription(id),
                            };
                            p.text(
                                pos2(60., 517.),
                                Align2::LEFT_CENTER,
                                &topic,
                                fit_font(p, &topic, 26., 600.),
                                WHITE,
                            );
                        } else {
                            let g = p.layout(id.clone(), FontId::proportional(27.), WHITE, 600.);
                            fit_label(
                                p,
                                60.,
                                416.,
                                Align2::LEFT_CENTER,
                                t(Key::MqttId),
                                MUTED,
                                600.,
                            );
                            p.galley(pos2(60., 455.), g, WHITE);
                        }
                    }
                    _ => {
                        if let Some(hint) = self.nav.mqtt_hint() {
                            paragraph(p, 411., t(hint), MUTED, 110.);
                        }
                    }
                }
                self.option(
                    p,
                    crate::settings::top(5),
                    t(Key::PrivateCloud),
                    t(Key::LocalMqtt),
                    None,
                );
            }
            Page::Update => self.update_page(p),
            _ => unreachable!(),
        }
        true
    }

    fn update_page(&self, p: &Painter) {
        let t = |k| self.nav.screen.prefs.locale.text(k);
        let state = self.nav.update.state();
        let kind = if self.nav.update.trial() {
            Key::TrialDisplay
        } else {
            Key::BaseDisplay
        };
        let status = match state {
            State::Checking => Key::MqttChecking,
            State::Passed => Key::FilesValid,
            State::Failed => Key::CheckFailed,
            State::Unavailable => Key::CheckUnavailable,
            State::Idle => Key::Application,
        };
        let color = match state {
            State::Failed => Color32::from_rgb(255, 139, 130),
            State::Passed => Color32::from_rgb(87, 220, 166),
            _ => WHITE,
        };
        // Same 100 px circular indicator and centered version as CheckUpdate.qml.
        p.circle_stroke(pos2(360., 210.), 47., egui::Stroke::new(4_f32, color));
        self.image(p, "upgrade", 332., 182.);
        fit_label(p, 360., 325., Align2::CENTER_CENTER, t(status), color, 615.);
        let version = if self.nav.update.ids().is_some() {
            format!("{}  ·  {}", env!("CARGO_PKG_VERSION"), t(kind))
        } else {
            format!("air-display {}  ·  {}", env!("CARGO_PKG_VERSION"), t(kind))
        };
        p.text(
            pos2(360., 380.),
            Align2::CENTER_CENTER,
            &version,
            fit_font(p, &version, 26., 610.),
            MUTED,
        );
        if let Some((station, panel)) = self.nav.update.ids() {
            let builds = format!("air-display {panel}  ·  local-air {station}");
            p.text(
                pos2(360., 425.),
                Align2::CENTER_CENTER,
                &builds,
                fit_font(p, &builds, 26., 610.),
                WHITE,
            );
            paragraph(p, 475., t(Key::LocalUpdate), MUTED, 120.);
        } else {
            paragraph(p, 435., t(Key::LocalUpdate), MUTED, 135.);
        }
        let active = !matches!(state, State::Unavailable | State::Checking);
        widgets::Button::Primary.paint(p, settings::row(5), t(Key::CheckFiles), active);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{history::Window, locale::Locale, nav::MAX_SCROLL, touch::Pointer};

    fn tap(nav: &mut Navigation, x: f32, y: f32) {
        let p = pos2(x, y);
        nav.input(Pointer::Down(p));
        assert!(nav.input(Pointer::Up(p)), "{:?} {x} {y}", nav.page);
    }

    #[test]
    fn all_menu_tiles_open_and_return_without_writing_preferences() {
        for index in 0..menu::MENU.len() {
            let mut n = Navigation::co2();
            n.page = Page::Menu;
            let before = n.screen.prefs;
            let top = (index / 2) as f32 * crate::nav::ROW_HEIGHT;
            let scroll = top.min(MAX_SCROLL);
            n.scroll = scroll;
            tap(
                &mut n,
                if index % 2 == 0 { 150. } else { 500. },
                top + 170. - scroll,
            );
            assert_ne!(n.page, Page::Menu, "tile {index}");
            tap(&mut n, 55., 55.);
            assert_eq!(n.page, Page::Menu, "tile {index}");
            assert_eq!(n.scroll, scroll, "tile {index}");
            assert_eq!(n.screen.prefs, before);
            assert!(!n.reset_pending);
        }
    }

    #[test]
    fn shortcuts_preserve_parent_scroll_and_chart_selection() {
        let mut n = Navigation::co2();
        n.page = Page::Menu;
        n.scroll = 33.;
        tap(&mut n, 140., 145.);
        for (y, window) in [(460., Window::Day), (560., Window::Month)] {
            tap(&mut n, 190., y);
            assert_eq!(n.page, Page::History);
            assert_eq!(n.window, window);
            tap(&mut n, 645., 45.);
            tap(&mut n, 55., 55.);
            tap(&mut n, if y < 510. { 460. } else { 160. }, 655.);
            tap(&mut n, 55., 55.);
            assert_eq!((n.page, n.scroll, n.selected), (Page::Plus, 33., 2));
        }
        tap(&mut n, 55., 55.);
        for (x, y, page) in [(485., 142., Page::Iot), (152., 250., Page::Automation)] {
            tap(&mut n, x, y);
            assert_eq!(n.page, page);
            tap(&mut n, 85., 640.);
            assert_eq!(n.page, Page::PrivateCloud);
            tap(&mut n, 190., 470.);
            assert_eq!(n.page, Page::Broker(crate::mqtt_settings::View::Main));
            tap(&mut n, 55., 55.);
            assert_eq!(n.page, Page::PrivateCloud);
            tap(&mut n, 55., 55.);
            assert_eq!((n.page, n.scroll), (page, 33.));
            tap(&mut n, 55., 55.);
        }
        n.page = Page::Sensors;
        n.open_history(Window::Day);
        tap(&mut n, 55., 55.);
        assert_eq!(n.page, Page::Sensors);
    }

    #[test]
    fn topic_scope_and_unavailable_verification_are_explicit() {
        assert_eq!(
            subscription("local_air_sim_room"),
            "local-air/sim/local_air_sim_room/+/state"
        );
        assert_eq!(
            subscription("local_air_room"),
            "local-air/device/local_air_room/+/state"
        );
        let mut n = Navigation::co2();
        n.page = Page::Update;
        let point = pos2(360., 627.);
        n.input(Pointer::Down(point));
        assert!(!n.input(Pointer::Up(point)));
        assert_eq!(n.update.state(), State::Unavailable);
    }

    #[test]
    fn services_fit_the_panel_in_each_language() {
        let mut ui = Egui::new().unwrap();
        let mut pix = vec![[0; 4]; SIDE * SIDE];
        for locale in Locale::ALL {
            if locale.chinese() && !ui.nav.cjk {
                continue;
            }
            ui.nav.screen.prefs.locale = locale;
            ui.nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
            for page in [Page::Plus, Page::Automation, Page::Iot, Page::Update] {
                ui.nav.page = page;
                ui.nav.mqtt = Status::Configured {
                    id: format!("local_air_{}", "w".repeat(24)),
                    port: 1883,
                    connected: true,
                    format: mqtt_profile::Format::LocalAir,
                    discovery: true,
                };
                ui.render(&mut pix).unwrap();
                let bg = pix[0];
                assert!(pix[120 * SIDE..600 * SIDE].iter().any(|&v| v != bg));
                assert!(pix[crate::settings::row(5).bottom() as usize * SIDE..]
                    .iter()
                    .all(|&v| v == bg));
                assert!(pix
                    .chunks(SIDE)
                    .all(|row| row[699..].iter().all(|&v| v == bg)));
            }
        }
    }
}
