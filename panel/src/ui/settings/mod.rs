//! Settings pages. The layout is shared with touch handling in `app`.
mod about;
pub mod datetime;
mod language;
pub mod location;
pub mod offset;
mod power;
mod reset;
mod screen;
mod units;
mod update;
pub mod weather;
pub(crate) use crate::app::settings::{
    dialog_choice, footer_tapped, switch_hit, top, FOOTER_EDGE, GAP, HEIGHT, LEFT, LIST_CELLS,
    LIST_ROWS, MUTED, PITCH, TOP, WIDTH,
};
use crate::{app::settings as layout, ui::geometry::rect};
pub use air_ui::color::SURFACE;
use egui::Rect;

pub const INSET: f32 = air_ui::layout::INSET;
pub const RADIUS: f32 = air_ui::layout::RADIUS;
// The shared areas as egui rectangles.
pub(crate) const FOOTER: Rect = rect(layout::FOOTER);
pub const LIST: Rect = rect(layout::LIST);

pub const fn at(y: f32) -> Rect {
    rect(layout::at(y))
}
pub const fn row(index: usize) -> Rect {
    rect(layout::row(index))
}
pub fn cell(index: usize) -> Rect {
    LIST_CELLS.cell(index)
}
