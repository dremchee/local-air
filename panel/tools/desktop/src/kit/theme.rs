//! The colors and sizes of the window. Buttons and states take the colors of
//! the display.
use egui::Color32;

pub use air_ui::color::{
    ACCENT, DANGER, ERROR_TEXT, INFO_BRIGHT, KEY_FLASH_SELECTED as ACCENT_HOVER, ON_ACCENT,
    ON_DANGER, SUCCESS, SURFACE, TEXT as ON_SURFACE, WARNING,
};

pub const BACKGROUND: Color32 = Color32::from_rgb(13, 13, 13);
/// An open list.
pub const POPUP: Color32 = Color32::from_rgb(24, 24, 24);
/// A line between groups, and the edge of an open list.
pub const DIVIDER: Color32 = Color32::from_rgb(57, 57, 57);
/// A line inside a group, and the item under the pointer.
pub const FAINT: Color32 = Color32::from_rgb(41, 41, 41);
/// The edge of a notice, the rail of a slider and an item that cannot be
/// chosen.
pub const DIM: Color32 = Color32::from_rgb(80, 80, 80);

// Text, from the quietest to the strongest.

/// The name of a control and secondary text.
pub const LABEL: Color32 = Color32::from_rgb(161, 161, 161);
/// The name of a group.
pub const NAME: Color32 = Color32::from_rgb(215, 215, 215);
/// A value, and what lies under the pointer.
pub const TEXT: Color32 = Color32::from_rgb(241, 241, 241);
/// The chosen tab and a value under the pointer.
pub const STRONG: Color32 = Color32::WHITE;

/// A knob and a box that is on.
pub const KNOB: Color32 = Color32::from_rgb(235, 235, 235);
/// The part of a rail before the knob.
pub const RAIL: Color32 = Color32::from_rgb(222, 222, 222);

/// The dot of a monitor that stopped answering.
pub const DOT_LOST: Color32 = Color32::from_rgb(232, 170, 70);

// The side panel, in points.

pub const WIDTH: f32 = 360.;
/// Where its text starts and ends.
pub const LEFT: f32 = 24.;
pub const RIGHT: f32 = 336.;
/// The middle of a chevron at the right edge, and the end of a value before
/// it.
pub const CHEVRON: f32 = RIGHT - 6.;
pub const VALUE: f32 = RIGHT - 24.;

// The heights of the blocks.

/// The line under the tabs of the panel.
pub const TABS: f32 = 60.;
/// The name of a group.
pub const HEAD: f32 = 40.;
/// A control in a row of its own.
pub const ROW: f32 = 48.;
/// A name and a value, closer than a control.
pub const FACT: f32 = 40.;
/// A slider under its name.
pub const SLIDER: f32 = 72.;
pub const BUTTON: f32 = 32.;
/// An item of an open list.
pub const ITEM: f32 = 30.;

/// Between two buttons.
pub const GAP: f32 = 8.;
/// From the middle of a line of text down to its baseline.
pub const BASE: f32 = 5.;
/// Of buttons, lists and notices.
pub const RADIUS: f32 = 4.;
/// The thickness of a line.
pub const LINE: f32 = 0.75;

// The sizes of the text.

pub const FONT: f32 = 14.;
/// The bars around the display.
pub const FONT_BAR: f32 = 13.;
/// The log.
pub const FONT_LOG: f32 = 12.;
