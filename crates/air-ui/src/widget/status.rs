//! The status bar of the home row: page dots and the battery.
use crate::{color, icon::Icon, text};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Rect};

/// The middle of the status bar.
const Y: f32 = 36.;

/// One dot per page of the home row. `selected` is the page in view, or a
/// position between two pages while the row slides, which lights both.
pub struct PageDots {
    pub first: i8,
    pub last: i8,
    pub selected: f32,
}

impl PageDots {
    const PITCH: f32 = 18.;
    const RADIUS: f32 = 5.;

    pub fn paint(&self, p: &Painter) {
        let middle = f32::from(self.first + self.last) / 2.;
        for index in self.first..=self.last {
            let x = 360. + Self::PITCH * (index as f32 - middle);
            let weight = (1. - (index as f32 - self.selected).abs()).max(0.);
            p.circle_filled(
                pos2(x, Y),
                Self::RADIUS,
                Color32::from_white_alpha((76. + 166. * weight) as u8),
            );
        }
    }
}

/// The battery at the right of the status bar: its level as a filled frame,
/// green while charging, a dash when unknown, and the percentage if asked.
pub struct Battery {
    pub frame: Icon,
    /// The bolt shown while charging.
    pub bolt: Icon,
    pub level: Option<u8>,
    pub charging: bool,
    pub percent: bool,
}

impl Battery {
    pub fn paint(&self, p: &Painter) {
        self.frame.paint(p, pos2(643., 24.));
        let mut right = 633.;
        if self.charging {
            self.bolt.paint(p, pos2(617., 25.));
            right -= 26.;
        }
        let Some(level) = self.level else {
            // Distinguish an unavailable reading from a measured 0%.
            p.rect_filled(
                Rect::from_center_size(pos2(668., Y), vec2(16., 3.)),
                1.,
                color::TEXT,
            );
            return;
        };
        if self.percent {
            p.text(
                pos2(right, Y),
                Align2::RIGHT_CENTER,
                format!("{level}%"),
                FontId::proportional(text::LABEL),
                color::TEXT,
            );
        }
        if level > 0 {
            p.rect_filled(
                Rect::from_min_size(pos2(648., 29.), vec2(level.min(100) as f32 * 0.4, 14.)),
                3.,
                if self.charging {
                    color::CHARGING
                } else {
                    color::TEXT
                },
            );
        }
    }
}
