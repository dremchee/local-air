//! Spacing, shapes and control sizes of the 720 × 720 LCD, in pixels.

/// The side margin of page content.
pub const MARGIN: f32 = 30.;
/// The height of the fixed page header. The body starts below it.
pub const HEADER: f32 = 120.;
/// The width of page content between the margins.
pub const CONTENT_WIDTH: f32 = 660.;
/// The height of a settings row.
pub const ROW: f32 = 80.;
/// The gap between rows, cells and other siblings.
pub const GAP: f32 = 20.;
/// The padding between a row's edge and its text or control.
pub const INSET: f32 = 30.;
/// The corner radius of rows, tiles and buttons.
pub const RADIUS: f32 = 24.;

/// A switch: its track and the knob that slides along it.
pub const SWITCH_WIDTH: f32 = 108.;
pub const SWITCH_HEIGHT: f32 = 60.;
pub const SWITCH_KNOB: f32 = 24.;

/// A settings menu tile and the gap around tiles in the two-column grid.
pub const TILE_WIDTH: f32 = 333.;
pub const TILE_HEIGHT: f32 = 100.;
pub const TILE_GAP: f32 = 18.;
