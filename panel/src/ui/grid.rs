//! Card and tile grids shared by drawing and touch handling.
use crate::{input::geometry::Area, nav::MENU_TOP};
use air_ui::{container::Grid, layout};
use egui::{pos2, vec2};

/// The four small sensor cards under the large one, two in a row.
pub const CARD_GRID: Grid = Grid {
    origin: pos2(30., 433.),
    columns: 2,
    cell: vec2(315., 104.),
    gap: vec2(30., 46.),
};
/// Each small card: how far after the large card its sensor comes, and its
/// top left corner.
pub const CARDS: [(usize, f32, f32); 4] = [card(1, 0), card(4, 1), card(2, 2), card(3, 3)];

const fn card(offset: usize, cell: usize) -> (usize, f32, f32) {
    let rect = CARD_GRID.cell(cell);
    (offset, rect.min.x, rect.min.y)
}

/// The settings menu: two columns of tiles below the header.
pub const MENU_GRID: Grid = Grid {
    origin: pos2(layout::TILE_GAP, MENU_TOP),
    columns: 2,
    cell: vec2(layout::TILE_WIDTH, layout::TILE_HEIGHT),
    gap: vec2(layout::TILE_GAP, layout::TILE_GAP),
};

/// The tile of the settings menu before it scrolls.
pub fn menu_tile(index: usize) -> Area {
    MENU_GRID.cell(index).into()
}
