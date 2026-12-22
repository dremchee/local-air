//! A drawing of an add-on program: checked commands in the order they are
//! painted and the areas that take a tap. Lengths are pixels of the canvas,
//! from its top left corner.
use crate::Text;

/// The longest side of a canvas.
pub const MAX_SIDE: f32 = 720.;
pub const MAX_COMMANDS: usize = 1024;
pub const MAX_HITS: usize = 32;

/// Red, green, blue and opacity.
pub type Color = [u8; 4];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Canvas {
    pub width: f32,
    pub height: f32,
    pub commands: Vec<Command>,
    pub hits: Vec<Hit>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    pub color: Color,
    pub width: f32,
}

/// How a shape is filled and outlined.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Style {
    pub fill: Option<Color>,
    pub pen: Option<Pen>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: String,
    pub at: [f32; 2],
    pub size: [f32; 2],
}
