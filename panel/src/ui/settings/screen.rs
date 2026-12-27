use crate::app::segments::Segments;
use crate::locale::Key;
use crate::settings::pm25;
use crate::ui::settings::MUTED;
use crate::ui::widgets::{fit_label, rect};
use crate::ui::*;
#[cfg(test)]
use crate::{
    locale::Locale,
    screen::{pages::interval, NEVER, SAVER_DELAYS},
};
use air_ui::widget::list::{Line, Tone};

const WHITE: Color32 = Color32::WHITE;

impl Egui {
    fn pm25_status(&self, app: &App) -> Key {
        if !app.sensors.can_pm25 {
            return Key::Pm25ControlUnavailable;
        }
        if !app.screen.prefs.pm25.enabled || app.screen.save_error {
            // Save failures already have a persistent banner.
            return Key::Empty;
        }
        if app.about.readings.paused(app) {
            return Key::Pm25NightPause;
        }
        // The switch changes immediately. The worker reads the saved preference
        // asynchronously, so the latest sample can still predate the tap.
        match app.station.values[0].state.as_str() {
            "disabled" | "initializing" | "preparing" => Key::Pm25Starting,
            _ => app.station.values[0].message(),
        }
    }

    /// The current reading when there is one, otherwise the status.
    fn pm25_status_text(&self, app: &App) -> (String, Tone) {
        let key = self.pm25_status(app);
        let current = &app.station.values[0];
        let prefs = &app.screen.prefs;
        match current.value {
            Some(value) if key == current.message() => (
                format!(
                    "{} {}",
                    prefs.units.format(Sensor::Pm25, value),
                    prefs.units.localized_label(Sensor::Pm25, prefs.locale)
                ),
                Tone::Text,
            ),
            _ => (prefs.locale.text(key).into(), Tone::Muted),
        }
    }

    fn light_controls(&self, app: &App, p: &Painter, quick: bool, dx: f32) {
        let s = &app.screen;
        let auto = s.prefs.automatic;
        let y = if quick {
            379. + (381. * (1. - app.navigation.motion.light(true).0)).round()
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
            self.toggle(app, p, dx + 492., y, auto);
        } else {
            self.switch_row(
                app,
                p,
                0,
                s.prefs.locale.text(Key::AutoBrightness),
                auto,
                true,
            );
        }
        let manual = 1. - app.navigation.motion.switch(y, auto);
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
                if auto { color::ICON_DISABLED } else { WHITE },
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
                color::TRACK_DISABLED
            } else {
                color::TRACK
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
        if manual > 0. {
            let mut handle = p.clone();
            handle.multiply_opacity(manual);
            self.image(&handle, "slider", knob.round() - 32., y - 32.);
        }
    }

    pub(in crate::ui) fn quick_light(&self, app: &App, p: &Painter, dx: f32, open: bool) {
        let (position, alpha) = app.navigation.motion.light(open);
        let closed = Pos2::from(nav::QUICK_LIGHT.icon);
        let open_at = closed - vec2(nav::LIGHT_SHIFT, nav::LIGHT_RISE);
        self.image(
            p,
            if app.screen.prefs.automatic {
                "quick-brightness-auto"
            } else {
                "quick-brightness"
            },
            dx + (closed.x + (open_at.x - closed.x) * position).round(),
            (closed.y + (open_at.y - closed.y) * position).round(),
        );
        if alpha > 0. {
            let mut layer = p.clone();
            layer.multiply_opacity(alpha);
            self.light_controls(app, &layer, true, dx);
            let icon = &self.icons["dropdown"];
            layer.image(
                icon.id(),
                Rect::from_min_size(pos2(dx + 345., 634.), vec2(30., 26.)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                WHITE,
            );
        }
    }

    pub(in crate::ui) fn display_page(&self, app: &App, p: &Painter) -> bool {
        let page = app.navigation.page;
        let prefs = app.screen.prefs;
        let locale = prefs.locale;
        let title = match page {
            Page::Light if !app.navigation.motion.sliding_light() => {
                self.header(app, p);
                self.quick_light(app, p, 0., true);
                return true;
            }
            Page::Pm25 => Key::Pm25Sensor,
            Page::Pm25Interval => Key::Pm25NightInterval,
            Page::Pm25Window => Key::AtNight,
            Page::Screen => Key::Screen,
            Page::AutoOff | Page::OffTimer(_) => Key::AutoScreenOff,
            Page::Night => Key::AutoScreenOff,
            Page::SaverOptions(view) => {
                self.page_header(p, locale.text(view.title()));
                self.settings_list(app, p, &crate::screen::options::list(view, &prefs));
                return true;
            }
            Page::Saver => Key::ScreenSaver,
            Page::SaverTimer => Key::SaverDelay,
            Page::Navigation => Key::Navigation,
            _ => return false,
        };
        self.page_header(p, locale.text(title));
        if let Some(mut list) = pm25::list(page, &prefs, app.sensors.can_pm25) {
            if page == Page::Pm25 {
                let (text, tone) = self.pm25_status_text(app);
                if let Some(status) = list.items.last_mut() {
                    status.line = Line::Note { text, tone };
                }
            }
            self.settings_list(app, p, &list);
            return true;
        }
        // Rows the list leaves blank.
        match page {
            Page::Screen => self.light_controls(app, p, false, 0.),
            Page::OffTimer(adapter) => self.segments(app, p, Segments::Power, !adapter, 0.),
            _ => {}
        }
        let savers: Vec<_> = app.addons.savers().collect();
        if let Some(mut list) = crate::screen::pages::list(page, &prefs, &savers) {
            let mut within = p.clone();
            if page == Page::Saver && !savers.is_empty() {
                list = list.scrolled(crate::settings::LIST, app.visual_scroll());
                // The rows that scroll up stay below the title.
                within = p.with_clip_rect(Rect::from(crate::settings::LIST));
            }
            if page == Page::Saver {
                use crate::screen::{
                    options::MORE_WIDTH,
                    pages::{saver_name, Action},
                };
                let marks = self.marks();
                let own = app.addon_saver_active();
                list.paint_with(
                    &within,
                    marks,
                    |_, on| f32::from(on),
                    |index, row| {
                        let Some(Action::Saver(kind)) = list.items[index].action else {
                            return;
                        };
                        if !matches!(list.items[index].line, Line::Custom) {
                            return;
                        }
                        let chosen = !own && prefs.saver_kind() == kind;
                        let more = row.right() - MORE_WIDTH / 2.;
                        let y = row.center().y;
                        within.rect_filled(row, air_ui::layout::RADIUS, color::SURFACE);
                        let left = row.left() + air_ui::layout::INSET;
                        fit_label(
                            &within,
                            left,
                            y,
                            Align2::LEFT_CENTER,
                            locale.text(saver_name(kind)),
                            WHITE,
                            row.width() - MORE_WIDTH - 104.,
                        );
                        if chosen {
                            marks
                                .check
                                .paint(&within, pos2(more - 84., row.top() + 29.));
                        }
                        for dx in [-13., 0., 13.] {
                            within.circle_filled(pos2(more + dx, y), 3.5, Color32::from_gray(215));
                        }
                    },
                );
            } else {
                self.settings_list(app, &within, &list);
            }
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
        let mut ui = Preview::new().unwrap();
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        ui.app.navigation.page = Page::Pm25;
        ui.app.sensors.can_pm25 = true;
        // Start from a sensor the owner switched off.
        ui.app.screen.prefs.pm25.enabled = false;
        let tap = |ui: &mut Preview| {
            for down in [true, false] {
                ui.app.input(Pointer::button(600., 160., down));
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
        ui.app.observe(&sample(1, 21)).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.app.station.values[0].value, Some(21.));
        tap(&mut ui);
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.app.station.values[0].message(), Key::Disabled);
        assert_eq!(ui.app.station.values[0].value, None);
        tap(&mut ui);
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.egui.pm25_status(&ui.app), Key::Pm25Starting);
        ui.app.observe(&sample(1, 22)).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.egui.pm25_status(&ui.app), Key::Pm25Starting);
        assert_eq!(ui.app.station.values[0].value, None);
        assert_eq!(ui.app.station.values[2].value, Some(750.));
        ui.app.observe(&sample(2, 0)).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.egui.pm25_status(&ui.app), Key::Measuring);
        assert_eq!(ui.app.station.values[0].value, Some(0.));
        // The page shows the reading itself instead of "Measuring".
        ui.app.observe(&sample(2, 12)).unwrap();
        ui.render(&mut frame).unwrap();
        let (text, ink) = ui.egui.pm25_status_text(&ui.app);
        assert!(text.starts_with("12 "), "{text}");
        assert_eq!(ink, Tone::Text);
        let mut paused = sample(2, 0);
        paused["sensors"]["pm25"] =
            serde_json::json!({"status":"disabled","pm25_run":2,"pm25_paused":true});
        ui.app.observe(&paused).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.egui.pm25_status(&ui.app), Key::Pm25NightPause);
        assert_eq!(ui.app.station.values[0].message(), Key::Disabled);
    }

    #[test]
    fn pm25_switch_waits_for_the_worker_without_showing_disabled() {
        use crate::touch::Pointer;
        use std::time::Duration;
        let mut ui = Preview::new().unwrap();
        ui.app.navigation.page = Page::Pm25;
        ui.app.screen.prefs.pm25.enabled = false;
        let sample = |status| {
            serde_json::json!({
                "version":1,"now_ms":1500000000,
                "sensors":{"pm25":{"status":status,"value":11.0}}
            })
        };
        let tap = |ui: &mut Preview, ms| {
            let point = pos2(600., 160.);
            ui.app
                .input_at(Pointer::Down(point.into()), Duration::from_millis(ms));
            ui.app
                .input_at(Pointer::Up(point.into()), Duration::from_millis(ms + 50));
        };
        ui.app.observe(&sample("disabled")).unwrap();
        ui.app.sensors.can_pm25 = false;
        assert_eq!(ui.egui.pm25_status(&ui.app), Key::Pm25ControlUnavailable);
        ui.app.sensors.can_pm25 = true;
        assert_eq!(ui.egui.pm25_status(&ui.app), Key::Empty);
        tap(&mut ui, 100);
        assert!(ui.app.screen.prefs.pm25.enabled);
        assert_eq!(ui.egui.pm25_status(&ui.app), Key::Pm25Starting);
        for (status, expected) in [
            ("disabled", Key::Pm25Starting),
            ("preparing", Key::Pm25Starting),
            ("collecting", Key::Measuring),
            ("stale", Key::NoData),
            ("abnormal", Key::Error),
            ("collecting", Key::Measuring),
        ] {
            ui.app.observe(&sample(status)).unwrap();
            assert!(ui.egui.sample_needs_frame(&ui.app));
            assert_eq!(ui.egui.pm25_status(&ui.app), expected);
        }
        tap(&mut ui, 500);
        assert!(!ui.app.screen.prefs.pm25.enabled);
        assert_eq!(ui.egui.pm25_status(&ui.app), Key::Empty);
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
