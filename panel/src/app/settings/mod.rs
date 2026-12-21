//! The rows and buttons shared by the settings pages. Touch handling uses
//! these areas, and the pages paint into the same ones.
pub mod about;
pub mod datetime;
mod language;
pub mod location;
pub mod offset;
pub mod pm25;
pub mod reset;
pub mod screen;
pub mod units;
mod update;
pub mod weather;
mod web;

use crate::input::geometry::{Area, Point};
use air_ui::{
    container::Grid,
    layout,
    widget::{footer, InfoButton, Switch},
};

pub(crate) const FOOTER: Area = row(5);
pub(crate) const FOOTER_EDGE: f32 = top(5) - GAP;
pub const LEFT: f32 = layout::MARGIN;
pub const TOP: f32 = layout::HEADER;
pub const WIDTH: f32 = layout::CONTENT_WIDTH;
pub const HEIGHT: f32 = layout::ROW;
pub const GAP: f32 = layout::GAP;
pub const PITCH: f32 = HEIGHT + GAP;
pub const INSET: f32 = layout::INSET;
pub use air_ui::color::MUTED;
pub const LIST: Area = Area::new(LEFT, TOP, WIDTH, crate::SIDE as f32 - TOP);
/// The settings list: full-width rows one under another.
pub const LIST_ROWS: Grid = Grid::new((LEFT, TOP), 1, (WIDTH, HEIGHT), (0., GAP));
/// Two cells side by side on each row of the list.
pub const LIST_CELLS: Grid = Grid::new((LEFT, TOP), 2, ((WIDTH - GAP) / 2., HEIGHT), (GAP, GAP));

pub const fn top(index: usize) -> f32 {
    LIST_ROWS.top(index)
}

/// A row with its top at `y`.
pub const fn at(y: f32) -> Area {
    Area::new(LEFT, y, WIDTH, HEIGHT)
}

pub const fn row(index: usize) -> Area {
    at(top(index))
}

/// Cancel on the left, confirmation on the right. The same areas drive both
/// touch handling and painting, including sensor reset dialogs.
pub(crate) fn dialog_buttons() -> (Area, Area) {
    let (cancel, confirm) = footer::buttons(FOOTER.into());
    (cancel.into(), confirm.into())
}

/// Whether a tap started and ended on the button in the page header.
pub(crate) fn info_tapped(start: Point, end: Point) -> bool {
    let area = InfoButton::touch();
    start.inside(area) && end.inside(area)
}

/// Whether a tap stayed on the single button across the footer.
pub(crate) fn footer_tapped(start: Point, end: Point) -> bool {
    footer::tapped(FOOTER.into(), start, end)
}

pub(crate) fn dialog_choice(start: Point, end: Point) -> Option<bool> {
    footer::choice(FOOTER.into(), start, end)
}

pub fn hit(index: usize, start: Point, end: Point) -> bool {
    let r = row(index);
    start.inside(r) && end.inside(r)
}

pub fn switch_hit(index: usize, start: Point, end: Point) -> bool {
    Switch::hit(row(index).into(), start, end)
}

pub fn list_index(pos: Point, scroll: f32) -> Option<usize> {
    let y = pos.y + scroll - TOP;
    (pos.inside(LIST) && pos.y < LIST.max.y && pos.x < LIST.max.x && y >= 0. && y % PITCH < HEIGHT)
        .then_some((y / PITCH) as usize)
}
