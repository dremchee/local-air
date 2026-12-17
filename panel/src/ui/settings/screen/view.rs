use crate::locale::Key;
use crate::screen::{Effect, EFFECTS, OFF_DELAYS, SAVERS, SAVER_DELAYS};
use crate::settings::{self, MUTED};
use crate::ui::segments::Segments;
use crate::ui::widgets::{fit_label, interval, label, rect, Button};
use crate::ui::*;
#[cfg(test)]
use crate::{locale::Locale, screen::NEVER};

const WHITE: Color32 = Color32::WHITE;

fn effect_name(effect: Effect) -> Key {
    match effect {
        Effect::Slide => Key::EffectSlide,
        Effect::Cover => Key::EffectCover,
        Effect::Parallax => Key::EffectParallax,
    }
}

impl Egui {
    fn pm25_status(&self) -> Key {
        if !self.nav.can_pm25 {
            return Key::Pm25ControlUnavailable;
        }
        if !self.nav.screen.prefs.pm25_enabled || self.nav.screen.save_error {
            // Save failures already have a persistent banner.
            return Key::Empty;
        }
        if self.pm25_paused && self.pm25_run == Some(self.nav.screen.prefs.pm25_run) {
            return Key::Pm25NightPause;
        }
        // The switch changes immediately. The worker reads the saved preference
        // asynchronously, so the latest sample can still predate the tap.
        match self.values[0].state.as_str() {
            "disabled" | "initializing" | "preparing" => Key::Pm25Starting,
            _ => self.values[0].message(),
        }
    }

    /// The current reading when there is one, otherwise the status.
    fn pm25_status_text(&self) -> (String, Color32) {
        let key = self.pm25_status();
        let current = &self.values[0];
        let prefs = &self.nav.screen.prefs;
        match current.value {
            Some(value) if key == current.message() => (
                format!(
                    "{} {}",
                    prefs.units.format(0, value),
                    prefs.units.localized_label(0, prefs.locale)
                ),
                Color32::WHITE,
            ),
            _ => (prefs.locale.text(key).into(), MUTED),
        }
    }

    fn light_controls(&self, p: &Painter, quick: bool, dx: f32) {
        let s = &self.nav.screen;
        let auto = s.prefs.automatic;
        let y = if quick {
            379. + (381. * (1. - self.nav.motion.light(true).0)).round()
        } else {
            160.
        };
        if quick {
            fit_label(
                p,
                dx + 120.,
                y,
                Align2::LEFT_CENTER,
                s.prefs.locale.text(Key::Auto),
                WHITE,
                352.,
            );
            self.toggle(p, dx + 492., y, auto);
        } else {
            self.switch_row(p, 0, s.prefs.locale.text(Key::AutoBrightness), auto, true);
        }
        let y = y + 100.;
        let x = if quick { 90. } else { 60. };
        let left = x + 72.;
        let span = 720. - 2. * left - 12.;
        let value = f32::from(s.brightness().clamp(20, 1000) - 20) / 980.;
        let left = left + dx;
        let knob = left + span * value;
        for (key, x) in [("backlight_min", x), ("backlight_max", 678. - x)] {
            let icon = &self.icons[key];
            p.image(
                icon.id(),
                Rect::from_min_size(pos2(dx + x, y - 21.), icon.size_vec2()),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                if auto {
                    Color32::from_white_alpha(128)
                } else {
                    WHITE
                },
            );
        }
        rect(
            p,
            left,
            y - 4.,
            span,
            8.,
            4.,
            if auto {
                Color32::from_rgb(21, 22, 47)
            } else {
                Color32::from_rgb(28, 27, 57)
            },
        );
        if knob > left {
            rect(
                p,
                left,
                y - 4.,
                knob - left,
                8.,
                4.,
                if auto { MUTED } else { WHITE },
            );
        }
        if !auto {
            self.image(p, "slider", knob.round() - 32., y - 32.);
        }
    }

    pub(in crate::ui) fn quick_light(&self, p: &Painter, dx: f32, open: bool) {
        let (position, alpha) = self.nav.motion.light(open);
        self.image(
            p,
            if self.nav.screen.prefs.automatic {
                "button_lightOn"
            } else {
                "button_lightOff"
            },
            dx + (326. - 6. * position).round(),
            (316. - 147. * position).round(),
        );
        if alpha > 0. {
            let mut layer = p.clone();
            layer.multiply_opacity(alpha);
            self.light_controls(&layer, true, dx);
            let icon = &self.icons["dropdown"];
            layer.image(
                icon.id(),
                Rect::from_min_size(pos2(dx + 345., 634.), vec2(30., 26.)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        }
    }

    pub(in crate::ui) fn display_page(&self, p: &Painter) -> bool {
        let page = self.nav.page;
        let prefs = self.nav.screen.prefs;
        let locale = prefs.locale;
        let title = match page {
            Page::Light if !self.nav.motion.sliding_light() => {
                self.header(p);
                self.quick_light(p, 0., true);
                return true;
            }
            Page::Pm25 => Key::Pm25Sensor,
            Page::Pm25Interval => Key::Pm25NightInterval,
            Page::Pm25Window => Key::AtNight,
            Page::Screen => Key::Screen,
            Page::AutoOff | Page::OffTimer(_) => Key::AutoScreenOff,
            Page::Night => Key::AutoScreenOff,
            Page::Saver => Key::ScreenSaver,
            Page::SaverTimer => Key::SaverDelay,
            Page::Navigation => Key::Navigation,
            _ => return false,
        };
        self.image(p, "back", 30., 30.);
        fit_label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            locale.text(title),
            WHITE,
            560.,
        );
        let clock = |m: u16| {
            prefs
                .clock
                .localized_time(locale, (m / 60) as u8, (m % 60) as u8)
        };
        let row = |i, name: Key, value: &str| {
            self.option(p, settings::top(i), locale.text(name), value, None)
        };
        let select = |y, name: &str, chosen| self.option(p, y, name, "", Some(chosen));
        match page {
            Page::Pm25 => {
                self.switch_row(
                    p,
                    0,
                    locale.text(Key::EnablePm25),
                    prefs.pm25_enabled,
                    self.nav.can_pm25 || prefs.pm25_enabled,
                );
                let (status, ink) = self.pm25_status_text();
                fit_label(
                    p,
                    60.,
                    settings::row(1).center().y,
                    Align2::LEFT_CENTER,
                    &status,
                    ink,
                    600.,
                );
                let night = crate::settings::pm25::measuring(&prefs);
                self.switch_row(p, 2, locale.text(Key::Pm25MeasureAtNight), night, true);
                if night {
                    let interval = crate::settings::pm25::interval(&prefs);
                    let value =
                        crate::settings::pm25::name(interval, prefs.pm25_night_minutes, locale);
                    row(3, Key::Pm25NightInterval, &value);
                }
                let (from, to) = crate::settings::pm25::window(&prefs);
                let window = format!("{} - {}", clock(from), clock(to));
                row(
                    crate::settings::pm25::window_row(&prefs),
                    Key::AtNight,
                    &window,
                );
            }
            Page::Pm25Window => {
                self.switch_row(
                    p,
                    0,
                    locale.text(Key::Pm25ScreenNight),
                    !prefs.pm25_own_night,
                    true,
                );
                if prefs.pm25_own_night {
                    row(1, Key::NightFrom, &clock(prefs.pm25_from));
                    row(2, Key::NightUntil, &clock(prefs.pm25_to));
                } else {
                    let window = format!("{} - {}", clock(prefs.from), clock(prefs.to));
                    label(
                        p,
                        60.,
                        settings::row(1).center().y,
                        Align2::LEFT_CENTER,
                        &window,
                        MUTED,
                    );
                    row(2, Key::AutoScreenOff, "");
                    if !prefs.night {
                        fit_label(
                            p,
                            60.,
                            settings::row(3).center().y,
                            Align2::LEFT_CENTER,
                            locale.text(Key::Pm25ScreenNightOff),
                            MUTED,
                            600.,
                        );
                    }
                }
            }
            Page::Pm25Interval => {
                for (j, (night, m)) in crate::settings::pm25::CHOICES.into_iter().enumerate() {
                    select(
                        settings::top(j),
                        &crate::settings::pm25::name(night, m, locale),
                        crate::settings::pm25::chosen(&prefs, j),
                    );
                }
            }
            Page::Screen => {
                self.light_controls(p, false, 0.);
                row(2, Key::ScreenSaver, "");
                row(3, Key::AutoScreenOff, "");
                self.switch_row(
                    p,
                    4,
                    locale.text(Key::ShowBatteryPercent),
                    prefs.percent,
                    true,
                );
            }
            Page::Navigation => {
                self.switch_row(p, 0, locale.text(Key::WrapAround), prefs.wrap, true);
                label(
                    p,
                    60.,
                    260.,
                    Align2::LEFT_CENTER,
                    locale.text(Key::TurnEffect),
                    MUTED,
                );
                for (j, effect) in EFFECTS.into_iter().enumerate() {
                    select(
                        settings::top(j + 2),
                        locale.text(effect_name(effect)),
                        prefs.effect == effect,
                    );
                }
            }
            Page::AutoOff => {
                let period = if prefs.night {
                    format!("{} - {}", clock(prefs.from), clock(prefs.to))
                } else {
                    String::new()
                };
                row(0, Key::AtNight, &period);
                row(1, Key::PluggedIn, &interval(locale, prefs.adapter_min));
                row(2, Key::OnBattery, &interval(locale, prefs.battery_min));
            }
            Page::Night => {
                self.switch_row(p, 0, locale.text(Key::AutoScreenOff), prefs.night, true);
                if prefs.night {
                    row(1, Key::NightFrom, &clock(prefs.from));
                    row(2, Key::NightUntil, &clock(prefs.to));
                }
            }
            Page::OffTimer(adapter) => {
                self.segments(p, Segments::Power, !adapter, 0.);
                for (j, t) in OFF_DELAYS.into_iter().enumerate() {
                    select(
                        settings::top(j + 1),
                        &interval(locale, t),
                        t == if adapter {
                            prefs.adapter_min
                        } else {
                            prefs.battery_min
                        },
                    );
                }
            }
            Page::Saver => {
                row(0, Key::StartAfter, &interval(locale, prefs.saver_min));
                label(
                    p,
                    60.,
                    260.,
                    Align2::LEFT_CENTER,
                    locale.text(Key::ScreenSaver),
                    MUTED,
                );
                for (j, idx) in SAVERS.into_iter().enumerate() {
                    select(
                        settings::top(j + 2),
                        locale.text(
                            [Key::AnalogClock, Key::FlipClock, Key::FlipClockWithReadings]
                                [idx as usize],
                        ),
                        prefs.saver == idx,
                    );
                }
                Button::Secondary.paint(p, settings::row(5), locale.text(Key::Preview), true);
            }
            Page::SaverTimer => {
                for (j, t) in SAVER_DELAYS.into_iter().enumerate() {
                    select(settings::top(j), &interval(locale, t), t == prefs.saver_min);
                }
            }
            _ => (),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pm25_quick_restart_hides_the_old_run_until_the_worker_acknowledges() {
        use crate::touch::Pointer;
        let mut ui = Egui::new().unwrap();
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        ui.nav.page = Page::Pm25;
        ui.nav.can_pm25 = true;
        // Start from a sensor the owner switched off.
        ui.nav.screen.prefs.pm25_enabled = false;
        let tap = |ui: &mut Egui| {
            for down in [true, false] {
                ui.nav.input(Pointer::button(600., 160., down));
            }
        };
        let sample = |run, value| {
            serde_json::json!({
                "version":1,"now_ms":1797336000000_i64, "sensors":{
                    "pm25":{"status":"collecting","pm25_run":run,"value":value},
                    "co2":{"status":"collecting","value":750}
                }
            })
        };
        tap(&mut ui);
        ui.update(&sample(1, 21)).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.values[0].value, Some(21.));
        tap(&mut ui);
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.values[0].message(), Key::Disabled);
        assert_eq!(ui.values[0].value, None);
        tap(&mut ui);
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.pm25_status(), Key::Pm25Starting);
        ui.update(&sample(1, 22)).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.pm25_status(), Key::Pm25Starting);
        assert_eq!(ui.values[0].value, None);
        assert_eq!(ui.values[2].value, Some(750.));
        ui.update(&sample(2, 0)).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.pm25_status(), Key::Measuring);
        assert_eq!(ui.values[0].value, Some(0.));
        // The page shows the reading itself instead of "Measuring".
        ui.update(&sample(2, 12)).unwrap();
        ui.render(&mut frame).unwrap();
        let (text, ink) = ui.pm25_status_text();
        assert!(text.starts_with("12 "), "{text}");
        assert_eq!(ink, Color32::WHITE);
        let mut paused = sample(2, 0);
        paused["sensors"]["pm25"] =
            serde_json::json!({"status":"disabled","pm25_run":2,"pm25_paused":true});
        ui.update(&paused).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.pm25_status(), Key::Pm25NightPause);
        assert_eq!(ui.values[0].message(), Key::Disabled);
    }

    #[test]
    fn pm25_switch_waits_for_the_worker_without_showing_disabled() {
        use crate::touch::Pointer;
        use std::time::Duration;
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Pm25;
        ui.nav.screen.prefs.pm25_enabled = false;
        let sample = |status| {
            serde_json::json!({
                "version":1,"now_ms":1500000000,
                "sensors":{"pm25":{"status":status,"value":11.0}}
            })
        };
        let tap = |ui: &mut Egui, ms| {
            let point = pos2(600., 160.);
            ui.nav
                .input_at(Pointer::Down(point), Duration::from_millis(ms));
            ui.nav
                .input_at(Pointer::Up(point), Duration::from_millis(ms + 50));
        };
        ui.update(&sample("disabled")).unwrap();
        ui.nav.can_pm25 = false;
        assert_eq!(ui.pm25_status(), Key::Pm25ControlUnavailable);
        ui.nav.can_pm25 = true;
        assert_eq!(ui.pm25_status(), Key::Empty);
        tap(&mut ui, 100);
        assert!(ui.nav.screen.prefs.pm25_enabled);
        assert_eq!(ui.pm25_status(), Key::Pm25Starting);
        for (status, expected) in [
            ("disabled", Key::Pm25Starting),
            ("preparing", Key::Pm25Starting),
            ("collecting", Key::Measuring),
            ("stale", Key::NoData),
            ("abnormal", Key::Error),
            ("collecting", Key::Measuring),
        ] {
            ui.update(&sample(status)).unwrap();
            assert!(ui.sample_needs_frame());
            assert_eq!(ui.pm25_status(), expected);
        }
        tap(&mut ui, 500);
        assert!(!ui.nav.screen.prefs.pm25_enabled);
        assert_eq!(ui.pm25_status(), Key::Empty);
    }

    #[test]
    fn timer_values_use_selected_language_and_preserve_numbers() {
        assert_eq!(interval(Locale::Ru, 1), "1 минута");
        assert_eq!(interval(Locale::En, NEVER), "Never");
        assert_eq!(interval(Locale::De, 5), "5 Minuten");
        assert_eq!(interval(Locale::ZhHant, 15), "15 分鐘");
        for locale in Locale::ALL {
            for delay in SAVER_DELAYS.into_iter().filter(|v| *v != NEVER) {
                let display = interval(locale, delay);
                assert!(display.contains(&delay.to_string()));
                assert!(!display.contains('{'));
            }
        }
    }
}
