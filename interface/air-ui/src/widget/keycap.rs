use crate::color;
use egui::{Painter, Rect};

/// The corner radius of keyboard keys.
const RADIUS: f32 = 6.;

/// A keyboard key face. `flash` runs from 0 to 1 while a press fades out.
#[derive(Clone, Copy, Debug)]
pub struct Keycap {
    pub selected: bool,
    pub flash: f32,
}

impl Keycap {
    pub fn paint(self, p: &Painter, rect: Rect) {
        let (idle, flash) = if self.selected {
            (color::ACCENT, color::KEY_FLASH_SELECTED)
        } else {
            (color::SURFACE, color::KEY_FLASH)
        };
        p.rect_filled(rect, RADIUS, idle.lerp_to_gamma(flash, self.flash));
    }
}
