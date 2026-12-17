use super::sensor_reset::Sensor;
use super::Describe;
use crate::locale::Key;
use crate::offset::{key_rect, View, KEYS as NUMBERS};
use crate::settings::{self, INSET, MUTED};
use crate::ui::segments::Segments;
use crate::ui::widgets::{interval, keycap, label, Button, BLUE};
use crate::ui::*;

const WHITE: Color32 = Color32::WHITE;
const DARK: Color32 = Color32::from_gray(26);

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
    pub(in crate::ui) fn offset_page(&self, p: &Painter) -> bool {
        let Page::Offset(view) = self.nav.page else {
            return false;
        };
        let prefs = &self.nav.screen.prefs;
        let locale = prefs.locale;
        let e = &self.nav.offset;
        #[cfg(feature = "reset-sim")]
        if let Some(session) = &self.nav.reset_demo {
            if session.confirmation(view, p, locale) {
                return true;
            }
        }
        let title = match view {
            View::Main => Key::Offsets,
            View::Reset => Key::ResetSensors,
            View::ResetCo2 => Key::ResetCo,
            View::ResetTvoc => Key::ResetTvoc,
            View::Co2Confirm => {
                self.co2_confirm_page(p);
                return true;
            }
            View::TvocConfirm => {
                self.tvoc_confirm_page(p);
                return true;
            }
            View::Edit | View::Keyboard => {
                let shift =
                    (720. * e.progress(self.nav.motion.now, view == View::Keyboard)).round();
                if shift < 720. {
                    self.offset_edit(p, -shift)
                }
                if shift > 0. {
                    self.offset_keyboard(p, 720. - shift)
                }
                return true;
            }
        };
        self.image(p, "back", 30., 30.);
        let header = p.text(
            pos2(130., 59.),
            Align2::LEFT_CENTER,
            locale.text(title),
            FontId::proportional(30.),
            WHITE,
        );
        if view == View::ResetCo2 {
            subscript(p, header.right() + 1., 60.)
        }
        match view {
            View::Main => {
                for (i, name) in NAMES.into_iter().enumerate() {
                    let row = settings::row(i);
                    self.option(
                        p,
                        row.top(),
                        locale.text(name),
                        &prefs.offsets.describe(i, prefs.units, locale),
                        None,
                    );
                    if i == 2 {
                        subscript(p, row.left() + INSET + 42., row.center().y);
                    }
                }
            }
            View::Reset => {
                self.option(p, settings::top(0), "tVOC", "", None);
                let co2 = settings::row(1);
                self.option(p, co2.top(), "CO", "", None);
                subscript(p, co2.left() + INSET + 42., co2.center().y);
                let body = p.layout(
                    locale.text(Key::NoOtherSensorReset).to_owned(),
                    FontId::proportional(26.),
                    MUTED,
                    600.,
                );
                p.galley(pos2(60., 320.), body, MUTED);
            }
            View::ResetCo2 | View::ResetTvoc => {
                let co2 = view == View::ResetCo2;
                let sensor = if co2 { Sensor::Co2 } else { Sensor::Tvoc };
                #[cfg(feature = "reset-sim")]
                if let Some(session) = &self.nav.reset_demo {
                    session.page(view, p, locale);
                    return true;
                }
                if let Some(reset) = self.sensor_resets[sensor as usize] {
                    self.sensor_reset_simulation(p, sensor, reset);
                    return true;
                }
                if co2 && self.co2_calibration_page(p) {
                    return true;
                }
                if !co2 {
                    if let Some(startup) = self.tvoc_startup {
                        startup.paint(p, locale);
                        return true;
                    }
                    if self.tvoc_reset_page(p) {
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
                let body = p.layout(message, FontId::proportional(30.), WHITE, 660.);
                p.galley(pos2(30., 120.), body, WHITE);
                Button::Secondary.paint(
                    p,
                    area(60., 620., 600., 80.),
                    locale.text(Key::ResetUnavailable),
                    false,
                );
            }
            View::Edit | View::Keyboard | View::Co2Confirm | View::TvocConfirm => {
                unreachable!()
            }
        }
        true
    }

    fn offset_title(&self, p: &Painter, y: f32) {
        let e = &self.nav.offset;
        let rect = p.text(
            pos2(130., y + 59.),
            Align2::LEFT_CENTER,
            self.nav.screen.prefs.locale.text(NAMES[e.sensor]),
            FontId::proportional(30.),
            WHITE,
        );
        if e.sensor == 2 {
            subscript(p, rect.right() + 1., y + 60.)
        }
    }

    fn offset_edit(&self, p: &Painter, y: f32) {
        let prefs = &self.nav.screen.prefs;
        let locale = prefs.locale;
        let e = &self.nav.offset;
        self.image(p, "back", 30., y + 30.);
        self.offset_title(p, y);
        self.image(p, "confirm", 630., y + 30.);
        if prefs.offsets.set_for(e.sensor) {
            p.circle_filled(pos2(570., y + 60.), 30., DARK);
            self.image(p, "delete", 553., y + 42.);
        }
        self.segments(p, Segments::Sign, e.negative, y);
        if !e.single() {
            self.segments(p, Segments::Amount, e.percent, y);
        }
        self.option(
            p,
            e.input_rect().top() + y,
            locale.text(Key::OffsetMagnitude),
            &format!("{} {}", e.text, e.unit(locale)),
            None,
        );
    }

    fn offset_keyboard(&self, p: &Painter, y: f32) {
        let e = &self.nav.offset;
        let locale = self.nav.screen.prefs.locale;
        let now = self.nav.motion.now;
        let mut mesh = egui::Mesh::with_texture(self.icons["back"].id());
        mesh.add_rect_with_uv(area(30., y + 30., 60., 60.), area(0., 0., 1., 1.), WHITE);
        mesh.rotate(
            egui::emath::Rot2::from_angle(std::f32::consts::FRAC_PI_2),
            pos2(60., y + 60.),
        );
        p.add(mesh);
        self.offset_title(p, y);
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
        p.rect_filled(area(field.right() + 1., y + 166., 2., 38.), 1., BLUE);
        p.rect_filled(
            area(60., y + 225., 600., 2.),
            1.,
            Color32::from_white_alpha(153),
        );
        let color = if e.error {
            Color32::from_rgb(244, 67, 54)
        } else {
            MUTED
        };
        p.text(
            pos2(360. + e.shake(now), y + 247.),
            Align2::CENTER_TOP,
            e.hint(locale),
            FontId::proportional(26.),
            color,
        );
        for (i, digit) in NUMBERS.iter().enumerate() {
            let rect = key_rect(i).translate(vec2(0., y));
            keycap(p, rect, e.pressed == Some(i), false);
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
