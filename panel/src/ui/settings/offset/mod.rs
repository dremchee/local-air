mod calibration;
#[cfg(feature = "reset-sim")]
mod demo;
mod sensor_reset;
mod tvoc_reset;

use crate::app::progress::ResetSensor;
use crate::app::segments::Segments;
use crate::locale::Key;
use crate::offset::{key_area, View, KEYS as NUMBERS};
use crate::screen::pages::interval;
use crate::ui::settings::{self, INSET, MUTED};
use crate::ui::widgets::{label, Button};
use crate::ui::*;

const WHITE: Color32 = Color32::WHITE;

fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

// The panel's Roboto has no Unicode subscript two.
fn subscript(p: &Painter, x: f32, y: f32) {
    p.text(
        pos2(x, y + 6.),
        Align2::LEFT_CENTER,
        "2",
        FontId::proportional(22.),
        WHITE,
    );
}

impl Egui {
    pub(in crate::ui) fn offset_page(&self, app: &App, p: &Painter) -> bool {
        let Page::Offset(view) = app.navigation.page else {
            return false;
        };
        let prefs = &app.screen.prefs;
        let locale = prefs.locale;
        let e = &app.editors.offset;
        #[cfg(feature = "reset-sim")]
        if let Some(session) = &app.sensors.reset_demo {
            if session.confirmation(app, view, p, self) {
                return true;
            }
        }
        let title = match view {
            View::Sensors => Key::Sensors,
            View::Visible => Key::HomeSensors,
            View::Main => Key::Offsets,
            View::Reset => Key::ResetSensors,
            View::ResetCo2 => Key::ResetCo,
            View::ResetTvoc => Key::ResetTvoc,
            View::Co2Confirm => {
                self.co2_confirm_page(app, p);
                return true;
            }
            View::TvocConfirm => {
                self.tvoc_confirm_page(app, p);
                return true;
            }
            View::Edit | View::Keyboard => {
                let shift =
                    (720. * e.progress(app.navigation.motion.now, view == View::Keyboard)).round();
                if shift < 720. {
                    self.offset_edit(app, p, -shift)
                }
                if shift > 0. {
                    self.offset_keyboard(app, p, 720. - shift)
                }
                return true;
            }
        };
        let header = air_ui::widget::Header::new(locale.text(title), self.icon("back")).paint(p);
        if view == View::ResetCo2 {
            subscript(p, header.right() + 1., 60.)
        }
        match view {
            View::Sensors | View::Visible | View::Main | View::Reset => {
                let co2 = if view == View::Reset { 1 } else { 2 };
                if let Some(list) = app.offset_list(view) {
                    let switch = |y, on| app.navigation.motion.switch(y, on);
                    list.paint_with(p, self.marks(), switch, |i, row| {
                        if view != View::Sensors && i == co2 {
                            subscript(p, row.left() + INSET + 42., row.center().y);
                        }
                    });
                }
                if view == View::Visible && prefs.visible_count() == 1 {
                    typography::NOTE
                        .layout(p, locale.text(Key::KeepOneSensor), 600., MUTED)
                        .paint(p, pos2(60., 620.));
                }
                if view == View::Reset {
                    typography::NOTE
                        .layout(p, locale.text(Key::NoOtherSensorReset), 600., MUTED)
                        .paint(p, pos2(60., 320.));
                }
            }
            View::ResetCo2 | View::ResetTvoc => {
                let co2 = view == View::ResetCo2;
                let sensor = if co2 {
                    ResetSensor::Co2
                } else {
                    ResetSensor::Tvoc
                };
                #[cfg(feature = "reset-sim")]
                if let Some(session) = &app.sensors.reset_demo {
                    session.page(view, p, locale);
                    return true;
                }
                if let Some(reset) = app.station.sensor_resets[sensor as usize] {
                    self.sensor_reset_simulation(app, p, sensor, reset);
                    return true;
                }
                if co2 && self.co2_calibration_page(app, p) {
                    return true;
                }
                if !co2 {
                    if let Some(startup) = app.station.tvoc_startup {
                        startup.paint(p, locale);
                        return true;
                    }
                    if self.tvoc_reset_page(app, p) {
                        return true;
                    }
                }
                let duration = if co2 {
                    interval(locale, 5)
                } else {
                    locale.text(Key::FourHours).to_owned()
                };
                let info = locale
                    .text(Key::SensorResetDuration)
                    .replace("{duration}", &duration);
                let unavailable = locale.text(Key::SensorResetUnsupported);
                let message = format!("{info}\n\n{unavailable}");
                typography::BODY
                    .layout(p, &message, 660., WHITE)
                    .paint(p, pos2(30., 120.));
                air_ui::widget::footer::Action {
                    text: locale.text(Key::ResetUnavailable),
                    kind: Button::Secondary,
                    enabled: false,
                }
                .paint(p, settings::FOOTER);
            }
            View::Edit | View::Keyboard | View::Co2Confirm | View::TvocConfirm => {
                unreachable!()
            }
        }
        true
    }

    fn offset_title(&self, app: &App, p: &Painter, y: f32) {
        let e = &app.editors.offset;
        let rect = p.text(
            pos2(130., y + 59.),
            Align2::LEFT_CENTER,
            app.screen
                .prefs
                .locale
                .text(crate::sensor::name(crate::SENSORS[e.sensor])),
            FontId::proportional(air_ui::text::LABEL),
            WHITE,
        );
        if crate::SENSORS[e.sensor].formula().is_some() {
            subscript(p, rect.right() + 1., y + 60.)
        }
    }

    fn offset_edit(&self, app: &App, p: &Painter, y: f32) {
        let prefs = &app.screen.prefs;
        let locale = prefs.locale;
        let e = &app.editors.offset;
        self.image(p, "back", 30., y + 30.);
        self.offset_title(app, p, y);
        self.image(p, "confirm", 630., y + 30.);
        if prefs.offsets.set_for(e.sensor) {
            p.circle_filled(pos2(570., y + 60.), 30., color::KNOB_DARK);
            self.image(p, "delete", 553., y + 42.);
        }
        self.segments(app, p, Segments::Sign, e.negative, y);
        if !e.single() {
            self.segments(app, p, Segments::Amount, e.percent, y);
        }
        self.option(
            p,
            e.input_area().min.y + y,
            locale.text(Key::OffsetMagnitude),
            &format!("{} {}", e.text, e.unit(locale)),
            None,
        );
    }

    fn offset_keyboard(&self, app: &App, p: &Painter, y: f32) {
        let e = &app.editors.offset;
        let locale = app.screen.prefs.locale;
        let now = app.navigation.motion.now;
        self.back(p, y + 30., true);
        self.offset_title(app, p, y);
        label(
            p,
            660.,
            y + 60.,
            Align2::RIGHT_CENTER,
            e.unit(locale),
            MUTED,
        );
        let field = p.text(
            pos2(360., y + 185.),
            Align2::CENTER_CENTER,
            &e.text,
            FontId::proportional(34.),
            WHITE,
        );
        p.rect_filled(area(field.right() + 1., y + 166., 2., 38.), 1., ACCENT);
        p.rect_filled(area(60., y + 225., 600., 2.), 1., color::UNDERLINE);
        let color = if e.error { color::ERROR } else { MUTED };
        p.text(
            pos2(360. + e.shake(now), y + 247.),
            Align2::CENTER_TOP,
            e.hint(locale),
            FontId::proportional(26.),
            color,
        );
        for (i, digit) in NUMBERS.iter().enumerate() {
            let rect = Rect::from(key_area(i).lowered(y));
            self.keycap(app, p, rect, e.pressed == Some(i), false);
            if i == 11 {
                self.backspace_icon(p, rect);
            } else {
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    *digit,
                    FontId::proportional(34.),
                    WHITE,
                );
            }
        }
    }
}
