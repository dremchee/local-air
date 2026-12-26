//! Card and tile grids shared by drawing and touch handling.
use crate::{input::geometry::Area, nav::MENU_TOP};
use air_ui::{container::Grid, layout};

/// The four small sensor cards under the large one, two in a row.
pub const CARD_GRID: Grid = Grid::new((30., 433.), 2, (315., 104.), (30., 46.));
/// Each small card: how far after the large card its sensor comes, and its
/// top left corner.
pub const CARDS: [(usize, f32, f32); 4] = [card(1, 0), card(4, 1), card(2, 2), card(3, 3)];

const fn card(offset: usize, cell: usize) -> (usize, f32, f32) {
    let rect = CARD_GRID.cell(cell);
    (offset, rect.min.x, rect.min.y)
}

impl super::preferences::Preferences {
    pub(crate) fn visible_count(&self) -> usize {
        self.hidden_cards.iter().filter(|&&hidden| !hidden).count()
    }

    /// Keep the group centred when a whole row is absent.
    pub(crate) fn cards_shift(&self) -> f32 {
        match self.visible_count() {
            1 => 150.,
            2 | 3 => 75.,
            _ => 0.,
        }
    }

    /// Preserve the original rotation, closing gaps before assigning cells.
    pub(crate) fn small_cards(&self, selected: usize) -> impl Iterator<Item = (usize, f32, f32)> {
        let hidden = self.hidden_cards;
        let shift = self.cards_shift();
        CARDS
            .into_iter()
            .map(move |(offset, _, _)| (selected + offset) % hidden.len())
            .filter(move |&i| !hidden[i])
            .zip(CARDS)
            .map(move |(i, (_, x, y))| (i, x, y + shift))
    }
}

/// The settings menu: two columns of tiles below the header.
pub const MENU_GRID: Grid = Grid::new(
    (layout::TILE_GAP, MENU_TOP),
    2,
    (layout::TILE_WIDTH, layout::TILE_HEIGHT),
    (layout::TILE_GAP, layout::TILE_GAP),
);

/// The tile of the settings menu before it scrolls.
pub fn menu_tile(index: usize) -> Area {
    MENU_GRID.cell(index)
}
