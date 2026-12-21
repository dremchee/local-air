//! Settings pages. The layout is shared with touch handling in `app`.
pub mod about;
pub mod datetime;
mod language;
pub mod location;
pub mod offset;
pub mod pm25;
mod power;
pub mod reset;
pub mod screen;
pub mod units;
mod update;
pub mod weather;
pub use crate::app::settings::*;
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
