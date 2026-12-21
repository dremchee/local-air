//! Settings pages. The layout is shared with touch handling in `app`.
mod about;
mod datetime;
mod language;
mod location;
mod offset;
mod power;
mod reset;
mod screen;
mod units;
mod update;
mod weather;
pub(crate) use crate::app::settings::{
    top, FOOTER_EDGE, GAP, INSET, LEFT, LIST_CELLS, LIST_ROWS, PITCH, TOP, WIDTH,
};
use crate::{app::settings as layout, input::geometry::rect};
pub use air_ui::color::{MUTED, SURFACE};
use egui::Rect;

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
    LIST_CELLS.cell(index).into()
}
