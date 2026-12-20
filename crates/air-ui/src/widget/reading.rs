//! A sensor reading: its name, value and unit, with the air quality bar.
use crate::{color, text};
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Painter, Rect};

/// The selected reading at the top of the home screen, or one of the small
/// readings below it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Large,
    Small,
}

pub struct Reading<'a> {
    pub size: Size,
    pub name: &'a str,
    /// Lowered text after the name, such as the 2 of CO₂.
    pub subscript: Option<&'a str>,
    /// The formatted value, `--` without one.
    pub value: &'a str,
    pub unit: &'a str,
    /// Whether the value is current. Other values are muted.
    pub active: bool,
}

/// Where the parts of a reading landed, for elements placed beside them.
pub struct Placed {
    pub name: Rect,
    pub value: Rect,
    pub unit: Rect,
}

impl Reading<'_> {
    /// Paint the reading with its top left corner at `x`, `y`.
    pub fn paint(&self, p: &Painter, x: f32, y: f32) -> Placed {
        let large = self.size == Size::Large;
        let at = |x, y, size, family: FontFamily, s: &str, color: Color32| {
            p.text(
                pos2(x, y),
                Align2::LEFT_CENTER,
                s,
                FontId::new(size, family),
                color,
            )
        };
        let normal = FontFamily::Proportional;
        let caption = if large { 36. } else { text::LABEL };
        let name = at(
            x + 4.,
            y + if large { 20. } else { 15. },
            caption,
            normal.clone(),
            self.name,
            color::TEXT,
        );
        if let Some(subscript) = self.subscript {
            at(
                name.right() + 1.,
                y + 27.,
                22.,
                normal.clone(),
                subscript,
                color::TEXT,
            );
        }
        let size = match self.size {
            Size::Small => 60.,
            Size::Large if self.value.len() > 4 => 164.,
            Size::Large => 200.,
        };
        let value = at(
            x + if large { -9. } else { 4. },
            y + if large { 143. } else { 63. },
            size,
            text::digits(),
            self.value,
            if self.active {
                color::TEXT
            } else {
                color::MUTED
            },
        );
        let unit = at(
            value.right() + if large { 20. } else { 15. },
            y + if large { 191. } else { 71. },
            caption,
            normal,
            self.unit,
            color::MUTED,
        );
        Placed { name, value, unit }
    }

    /// The air quality bar under a reading whose top is at `x`, `y`.
    pub fn bar(p: &Painter, size: Size, x: f32, y: f32, color: Color32) {
        let large = size == Size::Large;
        p.rect_filled(
            Rect::from_min_size(
                pos2(x, y + if large { 294. } else { 98. }),
                vec2(if large { 660. } else { 315. }, 6.),
            ),
            3.,
            color,
        );
    }
}
