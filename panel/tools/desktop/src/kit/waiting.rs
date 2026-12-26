//! The Mac window's placeholder while it has no live USB readings.
use super::theme::{DOT_LOST, LABEL, TEXT};
use crate::canvas::Canvas;
use air_display::{Pixel, SIDE};
use egui::{pos2, vec2, Align2, FontId, Rect, Shape, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waiting {
    Connecting,
    Disconnected,
    Readings,
}

impl Waiting {
    pub fn animate(self, ui: &mut air_display::Preview, pixels: &mut [Pixel]) {
        if self == Self::Disconnected {
            ui.loading_strip(&mut pixels[490 * SIDE..550 * SIDE], 36.);
        } else {
            ui.loading_strip(&mut pixels[210 * SIDE..322 * SIDE], 76.);
        }
    }

    pub fn draw(self, russian: bool) -> Vec<Pixel> {
        let (title, hint, status) = match (self, russian) {
            (Self::Connecting, true) => {
                ("Подключение по USB", "Проверяем связь с устройством…", "")
            }
            (Self::Connecting, false) => ("Connecting over USB", "Checking the connection…", ""),
            (Self::Disconnected, true) => (
                "Устройство не подключено",
                "Проверьте кабель и включите отладку по USB.",
                "Поиск устройства продолжается…",
            ),
            (Self::Disconnected, false) => (
                "Device not connected",
                "Check the cable and enable USB debugging.",
                "Searching for a device over USB…",
            ),
            (Self::Readings, true) => (
                "Ожидание показаний",
                "Устройство подключено, но данные ещё не поступили.",
                "Повторяем запрос…",
            ),
            (Self::Readings, false) => (
                "Waiting for readings",
                "The USB device hasn’t sent any sensor data yet.",
                "Retrying automatically…",
            ),
        };
        let mut canvas = Canvas::new();
        canvas.draw([SIDE, SIDE], 1., |ui| {
            let p = ui.painter();
            let center = pos2(360., 360.);
            p.rect_filled(ui.max_rect(), 0., air_ui::color::BACKGROUND);
            if self == Self::Disconnected {
                let icon = center - vec2(0., 94.);
                p.circle_filled(icon, 48., DOT_LOST.linear_multiply(0.12));
                let stroke = Stroke::new(3_f32, DOT_LOST);
                // USB trident, with a circle, square and arrowhead.
                let at = |x, y| icon + vec2(x, y);
                p.line_segment([at(0., 21.), at(0., -19.)], stroke);
                p.circle_filled(at(0., 21.), 5., DOT_LOST);
                p.add(Shape::convex_polygon(
                    vec![at(-6., -16.), at(0., -26.), at(6., -16.)],
                    DOT_LOST,
                    Stroke::NONE,
                ));
                p.line(vec![at(-15., -4.), at(-15., 5.), at(0., 14.)], stroke);
                p.circle_filled(at(-15., -5.), 4., DOT_LOST);
                p.line(vec![at(15., -11.), at(15., -2.), at(0., 7.)], stroke);
                p.rect_filled(
                    Rect::from_center_size(at(15., -12.), vec2(8., 8.)),
                    1.,
                    DOT_LOST,
                );
            }
            for (dy, text, size, color) in [
                (0., title, 34., TEXT),
                (48., hint, 22., LABEL),
                (102., status, 19., DOT_LOST),
            ] {
                p.text(
                    center + vec2(0., dy),
                    Align2::CENTER_CENTER,
                    text,
                    FontId::proportional(size),
                    color,
                );
            }
        });
        canvas.pixels
    }
}
