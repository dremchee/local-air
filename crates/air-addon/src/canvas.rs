//! What an add-on draws on. It only lists what to draw, the panel does the
//! drawing.
use crate::wire::{self, Align, Color, Draw, Font, Touch};
use std::time::Duration;

/// A finger that moved farther did not tap.
const SLOP: f32 = 20.;

/// The finger on the display, followed from frame to frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Finger {
    /// Where it went down.
    pub from: [f32; 2],
    /// Where it is now.
    pub at: [f32; 2],
    /// It left `from` farther than a tap does.
    pub moved: bool,
}

/// One frame: the touches since the last one and the list of what to draw.
pub struct Canvas {
    now_ms: u64,
    touches: Vec<Touch>,
    tap: Option<[f32; 2]>,
    /// The finger that is down, or was until this frame.
    finger: Option<Finger>,
    /// How far it moved since the last frame.
    motion: [f32; 2],
    pub(crate) draws: Vec<Draw>,
    pub(crate) repaint_ms: u32,
}

impl Canvas {
    pub(crate) fn new(now_ms: u64, touches: Vec<Touch>, held: &mut Option<Finger>) -> Self {
        let mut tap = None;
        let mut finger = *held;
        let mut motion = [0., 0.];
        for touch in &touches {
            match *touch {
                Touch::Down(x, y) => {
                    *held = Some(Finger {
                        from: [x, y],
                        at: [x, y],
                        moved: false,
                    });
                    finger = *held;
                }
                Touch::Move(x, y) | Touch::Up(x, y) => {
                    if let Some(down) = held.as_mut() {
                        motion[0] += x - down.at[0];
                        motion[1] += y - down.at[1];
                        down.at = [x, y];
                        down.moved |= (down.from[0] - x).hypot(down.from[1] - y) > SLOP;
                        finger = Some(*down);
                        if matches!(touch, Touch::Up(..)) {
                            if !down.moved {
                                tap = Some([x, y]);
                            }
                            *held = None;
                        }
                    }
                }
                Touch::Cancel => {
                    *held = None;
                    finger = None;
                }
            }
        }
        Self {
            now_ms,
            touches,
            tap,
            finger,
            motion,
            draws: Vec::new(),
            repaint_ms: wire::NEVER,
        }
    }

    /// The finger that is down, or was lifted just now.
    pub fn finger(&self) -> Option<Finger> {
        self.finger
    }

    /// How far a finger that went down inside the rectangle moved since the
    /// last frame: for lists and anything else that follows it.
    pub fn drag(&self, x: f32, y: f32, width: f32, height: f32) -> [f32; 2] {
        let inside = |f: Finger| within(f.from, x, y, width, height) && f.moved;
        match self.finger.is_some_and(inside) {
            true => self.motion,
            false => [0., 0.],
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
        self.tap.is_some_and(|at| within(at, x, y, width, height))
    }

    /// A switch of 104 × 56 from its left top corner. True when the finger
    /// turned it.
    pub fn toggle(&mut self, x: f32, y: f32, on: &mut bool) -> bool {
        let turned = self.tap.is_some_and(|at| within(at, x, y, 104., 56.));
        *on ^= turned;
        let (ground, knob, at) = match *on {
            true => (Color::WHITE, Color::BLACK, x + 76.),
            false => (Color::FAINT, Color::GRAY, x + 28.),
        };
        self.rect(x, y, 104., 56., 28., ground);
        self.circle(at, y + 28., 22., knob);
        turned
    }

    /// A track from `x` to `x + width` at `y` with a knob for `value` between
    /// `min` and `max`. True when the finger moved it.
    pub fn slider(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        value: &mut f32,
        min: f32,
        max: f32,
    ) -> bool {
        let span = (max - min).max(f32::MIN_POSITIVE);
        let held = self
            .finger
            .filter(|f| within(f.from, x - 30., y - 40., width + 60., 80.));
        let before = *value;
        if let Some(finger) = held {
            *value = min + span * ((finger.at[0] - x) / width).clamp(0., 1.);
        }
        let share = ((*value - min) / span).clamp(0., 1.);
        self.line(&[[x, y], [x + width, y]], 6., Color::FAINT);
        self.line(&[[x, y], [x + width * share, y]], 6., Color::WHITE);
        self.circle(x + width * share, y, 18., Color::WHITE);
        *value != before
    }

    /// A part of a circle around `x`, `y`, `stroke` wide: from `start` for
    /// `sweep` degrees, clockwise from three o'clock.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(
        &mut self,
        x: f32,
        y: f32,
        radius: f32,
        start: f32,
        sweep: f32,
        stroke: f32,
        color: Color,
    ) {
        let sweep = sweep.clamp(-360., 360.);
        // A corner every few degrees, which looks round at this size.
        let steps = (sweep.abs() / 4.).ceil().max(1.) as usize;
        let points: Vec<_> = (0..=steps)
            .map(|i| {
                let angle = (start + sweep * i as f32 / steps as f32).to_radians();
                [x + radius * angle.cos(), y + radius * angle.sin()]
            })
            .collect();
        self.line(&points, stroke, color);
    }
}

fn within([px, py]: [f32; 2], x: f32, y: f32, width: f32, height: f32) -> bool {
    (x..=x + width).contains(&px) && (y..=y + height).contains(&py)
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
    fn a_slider_and_a_list_follow_the_finger() {
        let mut held = None;
        let mut value = 0.;
        let mut frame = Canvas::new(0, vec![Touch::Down(100., 50.)], &mut held);
        assert!(frame.slider(0., 50., 200., &mut value, 0., 10.));
        assert_eq!(value, 5.);
        let mut frame = Canvas::new(1, vec![Touch::Move(150., 90.)], &mut held);
        assert!(frame.slider(0., 50., 200., &mut value, 0., 10.));
        assert_eq!(value, 7.5);
        assert_eq!(frame.drag(0., 0., 200., 100.), [50., 40.]);
        // A finger that went down elsewhere is not its own.
        assert_eq!(frame.drag(300., 0., 200., 100.), [0., 0.]);
        let frame = Canvas::new(2, vec![Touch::Up(150., 90.)], &mut held);
        assert_eq!(frame.tap(), None);
        let frame = Canvas::new(3, Vec::new(), &mut held);
        assert_eq!(frame.finger(), None);
    }

    #[test]
    fn a_tap_turns_a_switch() {
        let mut held = None;
        let touches = vec![Touch::Down(10., 10.), Touch::Up(10., 10.)];
        let mut on = false;
        assert!(Canvas::new(0, touches, &mut held).toggle(0., 0., &mut on));
        assert!(on);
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
