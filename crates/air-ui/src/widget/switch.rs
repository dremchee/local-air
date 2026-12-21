use crate::{color, layout};
use egui::{pos2, vec2, Painter, Pos2, Rect};

/// An on and off switch. `position` runs from 0 (off) to 1 (on) and lets the
/// caller animate the knob.
#[derive(Clone, Copy, Debug)]
pub struct Switch {
    pub on: bool,
    pub position: f32,
}

/// How far the touch area reaches past the track on each side.
const TOUCH_MARGIN: f32 = 10.;

impl Switch {
    /// Paint the track with its left edge at `x` and its middle at `y`.
    pub fn paint(self, p: &Painter, x: f32, y: f32) {
        let height = layout::SWITCH_HEIGHT;
        p.rect_filled(
            Rect::from_min_size(pos2(x, y - height / 2.), vec2(layout::SWITCH_WIDTH, height)),
            height / 2.,
            if self.on {
                color::ACCENT
            } else {
                color::SWITCH_OFF
            },
        );
        p.circle_filled(
            pos2(
                x + height / 2. + (layout::SWITCH_WIDTH - height) * self.position,
                y,
            ),
            layout::SWITCH_KNOB,
            if self.on {
                color::ON_ACCENT
            } else {
                color::TEXT
            },
        );
    }

    /// The left edge of a switch at the end of `row`.
    pub fn left_in(row: Rect) -> f32 {
        row.right() - layout::INSET - layout::SWITCH_WIDTH
    }

    /// The touch area of a switch at the end of `row`: the track widened by
    /// a margin, over the full row height.
    pub fn touch_in(row: Rect) -> Rect {
        Rect::from_min_max(
            pos2(Self::left_in(row) - TOUCH_MARGIN, row.top()),
            pos2(row.right() - layout::INSET + TOUCH_MARGIN, row.bottom()),
        )
    }

    /// Whether a tap from `start` to `end` lands on a switch in `row`.
    pub fn hit(row: Rect, start: impl Into<Pos2>, end: impl Into<Pos2>) -> bool {
        let (start, end) = (start.into(), end.into());
        let touch = Self::touch_in(row);
        touch.contains(start) && touch.contains(end)
    }
}
