//! A drawing of an add-on program: checked commands in the order they are
//! painted and the areas that take a tap. Lengths are pixels of the canvas,
//! from its top left corner.
use crate::Text;
use serde::{Deserialize, Serialize};

/// The longest side of a canvas.
pub const MAX_SIDE: f32 = 720.;
pub const MAX_COMMANDS: usize = 1024;
pub const MAX_HITS: usize = 32;

/// Red, green, blue and opacity.
pub type Color = [u8; 4];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    pub width: f32,
    pub height: f32,
    pub commands: Vec<Command>,
    pub hits: Vec<Hit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pen {
    pub color: Color,
    pub width: f32,
}

/// How a shape is filled and outlined.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub fill: Option<Color>,
    pub pen: Option<Pen>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    Clear(Color),
    Line {
        from: [f32; 2],
        to: [f32; 2],
        pen: Pen,
    },
    /// Degrees clockwise from the positive x axis. A negative sweep goes
    /// the other way.
    Arc {
        center: [f32; 2],
        radius: f32,
        start: f32,
        sweep: f32,
        pen: Pen,
    },
    Rect {
        at: [f32; 2],
        size: [f32; 2],
        /// The radius of the corners.
        radius: f32,
        style: Style,
    },
    Circle {
        center: [f32; 2],
        radius: f32,
        style: Style,
    },
    /// One line of text, centered on `at` vertically.
    Text {
        at: [f32; 2],
        text: Text,
        size: f32,
        align: TextAlign,
        color: Color,
    },
    Icon {
        file: String,
        at: [f32; 2],
        size: f32,
    },
}

/// A rectangle that takes a tap.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    pub id: String,
    pub at: [f32; 2],
    pub size: [f32; 2],
}

/// Coordinates, lengths and angles, far outside of any canvas.
const MAX_NUMBER: f32 = 10_000.;

impl Canvas {
    /// Whether the drawing keeps every limit an add-on program has. One that
    /// comes from another process may not.
    pub fn fits(&self) -> bool {
        let side = |side: f32| side > 0. && side <= MAX_SIDE;
        side(self.width)
            && side(self.height)
            && self.commands.len() <= MAX_COMMANDS
            && self.commands.iter().all(Command::fits)
            && self.hits.len() <= MAX_HITS
            && self
                .hits
                .iter()
                .all(|hit| numbers(&hit.at) && numbers(&hit.size))
    }
}

fn numbers(values: &[f32]) -> bool {
    values
        .iter()
        .all(|value| value.is_finite() && value.abs() <= MAX_NUMBER)
}

fn sizes(values: &[f32]) -> bool {
    numbers(values) && values.iter().all(|&value| value >= 0.)
}

impl Pen {
    fn fits(&self) -> bool {
        self.width > 0. && self.width <= MAX_SIDE
    }
}

impl Command {
    fn fits(&self) -> bool {
        let pen = |style: &Style| style.pen.is_none_or(|pen| pen.fits());
        match self {
            Self::Clear(_) => true,
            Self::Line { from, to, pen } => numbers(from) && numbers(to) && pen.fits(),
            Self::Arc {
                center,
                radius,
                start,
                sweep,
                pen,
            } => numbers(center) && sizes(&[*radius]) && numbers(&[*start, *sweep]) && pen.fits(),
            Self::Rect {
                at,
                size,
                radius,
                style,
            } => numbers(at) && sizes(size) && sizes(&[*radius]) && pen(style),
            Self::Circle {
                center,
                radius,
                style,
            } => numbers(center) && sizes(&[*radius]) && pen(style),
            Self::Text { at, text, size, .. } => {
                numbers(at)
                    && (8. ..=400.).contains(size)
                    && [&text.en, &text.ru].iter().all(|t| t.len() <= 256)
            }
            Self::Icon { at, size, .. } => numbers(at) && (16. ..=240.).contains(size),
        }
    }
}
