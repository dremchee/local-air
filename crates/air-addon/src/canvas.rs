//! What an add-on draws on. It only lists what to draw, the panel does the
//! drawing.
use crate::wire::{self, Align, Color, Draw, Font, Touch};
use std::time::Duration;

/// A finger that moved farther did not tap.
const SLOP: f32 = 20.;

/// One frame: the touches since the last one and the list of what to draw.
pub struct Canvas {
    now_ms: u64,
    touches: Vec<Touch>,
    tap: Option<[f32; 2]>,
    pub(crate) draws: Vec<Draw>,
    pub(crate) repaint_ms: u32,
}

impl Canvas {
    pub(crate) fn new(now_ms: u64, touches: Vec<Touch>, down: &mut Option<[f32; 2]>) -> Self {
        let mut tap = None;
        let near = |a: [f32; 2], x: f32, y: f32| (a[0] - x).hypot(a[1] - y) <= SLOP;
        for touch in &touches {
            match *touch {
                Touch::Down(x, y) => *down = Some([x, y]),
                Touch::Move(x, y) => {
                    if down.is_some_and(|at| !near(at, x, y)) {
                        *down = None;
                    }
                }
                Touch::Up(x, y) => {
                    if down.take().is_some_and(|at| near(at, x, y)) {
                        tap = Some([x, y]);
                    }
                }
                Touch::Cancel => *down = None,
            }
        }
        Self {
            now_ms,
            touches,
            tap,
            draws: Vec::new(),
            repaint_ms: wire::NEVER,
        }
    }

    /// A steady clock.
    pub fn now(&self) -> Duration {
        Duration::from_millis(self.now_ms)
    }

    /// Ask for a frame after `delay` even without a touch or a new reading.
    pub fn repaint_after(&mut self, delay: Duration) {
        let ms = u32::try_from(delay.as_millis()).unwrap_or(wire::NEVER);
        self.repaint_ms = self.repaint_ms.min(ms);
    }

    /// The touches since the last frame.
    pub fn touches(&self) -> &[Touch] {
        &self.touches
    }

    /// Where the finger tapped, if it did.
    pub fn tap(&self) -> Option<[f32; 2]> {
        self.tap
    }

    /// A line of text with its middle at `x`, `y`.
    pub fn text(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Center, Font::Body, 0., text);
    }

    /// A line of text that starts at `x`.
    pub fn text_left(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Left, Font::Body, 0., text);
    }

    /// A line of text that ends at `x`.
    pub fn text_right(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Right, Font::Body, 0., text);
    }

    /// Text in the condensed digits of the panel, with its middle at `x`, `y`.
    /// The font has no letters for words.
    pub fn digits(&mut self, x: f32, y: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Center, Font::Digits, 0., text);
    }

    /// Text wrapped to lines no wider than `width`, all of it centred on `x`,
    /// `y`.
    pub fn paragraph(&mut self, x: f32, y: f32, width: f32, size: f32, color: Color, text: &str) {
        self.write([x, y], size, color, Align::Center, Font::Body, width, text);
    }

    #[allow(clippy::too_many_arguments)]
    fn write(
        &mut self,
        at: [f32; 2],
        size: f32,
        color: Color,
        align: Align,
        font: Font,
        width: f32,
        text: &str,
    ) {
        self.draws.push(Draw::Text {
            at,
            size,
            color,
            align,
            font,
            width,
            text: text.into(),
        });
    }

    /// A filled rectangle from its left top corner, with rounded corners.
    pub fn rect(&mut self, x: f32, y: f32, width: f32, height: f32, radius: f32, color: Color) {
        self.frame(x, y, width, height, radius, 0., color);
    }

    /// The outline of a rectangle, `stroke` wide. A `stroke` of 0 fills it.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        stroke: f32,
        color: Color,
    ) {
        self.draws.push(Draw::Rect {
            rect: [x, y, width, height],
            radius,
            stroke,
            color,
        });
    }

    /// A filled circle around `x`, `y`.
    pub fn circle(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        self.ring(x, y, radius, 0., color);
    }

    /// The outline of a circle, `stroke` wide. A `stroke` of 0 fills it.
    pub fn ring(&mut self, x: f32, y: f32, radius: f32, stroke: f32, color: Color) {
        self.draws.push(Draw::Circle {
            center: [x, y],
            radius,
            stroke,
            color,
        });
    }

    /// A line through `points`, `stroke` wide.
    pub fn line(&mut self, points: &[[f32; 2]], stroke: f32, color: Color) {
        self.draws.push(Draw::Line {
            points: points.into(),
            stroke,
            color,
        });
    }

    /// A button with a label. True when the finger tapped it.
    pub fn button(&mut self, x: f32, y: f32, width: f32, height: f32, label: &str) -> bool {
        self.rect(x, y, width, height, 16., Color::FAINT);
        let (cx, cy) = (x + width / 2., y + height / 2.);
        self.text(cx, cy, 32., Color::WHITE, label);
        self.tap
            .is_some_and(|[px, py]| (x..=x + width).contains(&px) && (y..=y + height).contains(&py))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_presses_the_button_under_it_even_across_frames() {
        let mut down = None;
        let mut first = Canvas::new(0, vec![Touch::Down(100., 100.)], &mut down);
        assert!(!first.button(0., 0., 200., 200., "a"));
        let mut second = Canvas::new(1, vec![Touch::Up(105., 100.)], &mut down);
        assert!(second.button(0., 0., 200., 200., "a"));
        assert!(!second.button(300., 0., 200., 200., "b"));
    }

    #[test]
    fn a_swipe_is_no_tap() {
        let touches = vec![
            Touch::Down(100., 100.),
            Touch::Move(400., 100.),
            Touch::Up(100., 100.),
        ];
        assert_eq!(Canvas::new(0, touches, &mut None).tap(), None);
    }
}
