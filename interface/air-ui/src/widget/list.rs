//! A settings page as a list of lines. The page describes its lines once,
//! and the same description paints the page and answers taps, so a row can
//! never be painted in one place and handled in another.
//!
//! This file names no egui types. Painting is in `paint`.
mod paint;
mod rows;
mod tree;

use super::{Button, Switch};
use crate::{
    container::Grid,
    geometry::{Area, Point},
};
pub use paint::Marks;
pub use rows::Rows;
pub use tree::Node;

/// The color of a note by its role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Text,
    Muted,
    Warning,
    /// The muted gray of the MQTT pages.
    MutedMqtt,
}

/// One line of a settings list. Each takes one row of the grid.
#[derive(Clone, Debug, PartialEq)]
pub enum Line<'a> {
    /// A switch at the end of the row. Only the switch reacts to taps, and
    /// only while it is available.
    Switch {
        name: &'a str,
        on: bool,
        available: bool,
    },
    /// A name and a value without a background, that taps do not change.
    Plain { name: &'a str, value: String },
    /// A tile that opens another page, with the current value.
    Link { name: &'a str, value: String },
    /// One choice of several, marked when chosen. A choice with a detail
    /// shows the enter mark while it is not chosen.
    Choice {
        name: String,
        detail: &'a str,
        chosen: bool,
    },
    /// A name and a value on a tile, with nothing to open. A dimmed line
    /// is an option the device cannot use.
    Info {
        name: &'a str,
        value: String,
        dimmed: bool,
    },
    /// One choice in a long list with a value on the right. The chosen row
    /// is filled.
    Pick {
        name: String,
        detail: String,
        picked: bool,
    },
    /// Text without a background, such as a status or a section title.
    Note { text: String, tone: Tone },
    /// One smaller line in the middle of the row, such as the state of a
    /// background task.
    Notice { text: String, tone: Tone },
    /// A wrapped supporting note.
    Paragraph { text: String, tone: Tone },
    /// A text action across the row. A dimmed button still reports taps:
    /// the page decides whether the action can run now.
    Button {
        text: &'a str,
        kind: Button,
        enabled: bool,
    },
    /// A row the page paints itself, such as a slider. The list leaves it
    /// empty and does not answer taps on it.
    Blank,
    /// A row the page paints itself in `paint_with`, such as a Wi-Fi
    /// network, that answers taps anywhere in the row.
    Custom,
}

/// A line and what a tap on it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Item<'a, A> {
    pub line: Line<'a>,
    pub action: Option<A>,
    /// The name of a row that `Rows` moves when the list changes. Keys are
    /// unique within a list.
    pub key: Option<&'static str>,
    /// The key of the row this one slides out from under when it appears,
    /// and back under when it leaves. Other rows fade in place.
    pub under: Option<&'static str>,
}

impl<'a, A> Item<'a, A> {
    pub fn new(line: Line<'a>, action: A) -> Self {
        Self {
            line,
            action: Some(action),
            key: None,
            under: None,
        }
    }

    /// A line that does not react to taps.
    pub fn still(line: Line<'a>) -> Self {
        Self {
            line,
            action: None,
            key: None,
            under: None,
        }
    }

    pub fn key(self, key: &'static str) -> Self {
        Self {
            key: Some(key),
            ..self
        }
    }

    pub fn under(self, key: &'static str) -> Self {
        Self {
            under: Some(key),
            ..self
        }
    }
}

/// The part of the screen a scrolling list shows, and how far its rows have
/// moved up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub area: Area,
    pub offset: f32,
}

/// The lines of a page in one column of `grid`.
pub struct List<'a, A> {
    pub grid: Grid,
    pub items: Vec<Item<'a, A>>,
    /// Set for a list that scrolls. Taps then count only inside the area.
    pub viewport: Option<Viewport>,
    /// Paint rows outside the painter's clip too. Their pixels are dropped,
    /// but their text still enters the font atlas, as on stock pages that
    /// laid out every row; a later glyph then lands where it always did.
    pub paint_hidden: bool,
    /// The row of the first item. A long list builds only the lines it
    /// shows, starting here.
    pub first: usize,
    /// Where a tree put its lines. They replace the rows of the grid.
    places: Option<Vec<Area>>,
}

impl<'a, A> List<'a, A> {
    pub fn new(grid: Grid, items: Vec<Item<'a, A>>) -> Self {
        Self {
            grid,
            items,
            viewport: None,
            paint_hidden: false,
            first: 0,
            places: None,
        }
    }

    /// The list scrolled by `offset` inside `area`.
    pub fn scrolled(self, area: impl Into<Area>, offset: f32) -> Self {
        Self {
            viewport: Some(Viewport {
                area: area.into(),
                offset,
            }),
            ..self
        }
    }

    /// The items start at row `first`.
    pub fn starting_at(self, first: usize) -> Self {
        Self { first, ..self }
    }

    /// Where the row of a line is now, after scrolling.
    pub fn row(&self, index: usize) -> Area {
        let offset = self.viewport.map_or(0., |v| v.offset);
        match &self.places {
            Some(places) => places[index].lowered(-offset),
            None => self.grid.shifted(-offset).cell(self.first + index),
        }
    }

    fn place(&self, index: usize) -> Area {
        match &self.places {
            Some(places) => places[index],
            None => self.grid.cell(self.first + index),
        }
    }

    /// The item under `pos` in a scrolling list. A row includes its top edge
    /// and the gap below it does not count.
    fn index_at(&self, viewport: Viewport, pos: Point) -> Option<usize> {
        let area = viewport.area;
        if self.places.is_some() {
            let inside = |row: Area| row.contains(pos) && pos.y < row.max.y;
            return (area.contains(pos) && pos.y < area.max.y && pos.x < area.max.x)
                .then(|| (0..self.items.len()).find(|&index| inside(self.row(index))))?;
        }
        let y = pos.y + viewport.offset - self.grid.origin.y;
        (area.contains(pos)
            && pos.y < area.max.y
            && pos.x < area.max.x
            && y >= 0.
            && y % self.grid.pitch() < self.grid.cell.y)
            .then_some((y / self.grid.pitch()) as usize)
            .and_then(|row| row.checked_sub(self.first))
    }

    /// The bottom of the last line without scrolling.
    pub fn bottom(&self) -> f32 {
        let last = self.items.len().checked_sub(1);
        last.map_or(self.grid.origin.y, |last| self.place(last).max.y)
    }

    /// How far the list can scroll inside its area.
    pub fn scroll_limit(&self) -> f32 {
        self.viewport
            .map_or(0., |v| (self.bottom() - v.area.max.y).max(0.))
    }

    /// The action of the line a tap from `start` to `end` landed on.
    pub fn tap(&self, start: impl Into<Point>, end: impl Into<Point>) -> Option<&A> {
        let (start, end) = (start.into(), end.into());
        let index = match self.viewport {
            Some(viewport) => {
                let index = self.index_at(viewport, start)?;
                (self.index_at(viewport, end)? == index).then_some(index)?
            }
            None => (0..self.items.len()).find(|&index| {
                let row = self.row(index);
                row.contains(start) && row.contains(end)
            })?,
        };
        let item = self.items.get(index)?;
        let hit = match item.line {
            Line::Switch { available, .. } => available && Switch::hit(self.row(index), start, end),
            Line::Link { .. }
            | Line::Choice { .. }
            | Line::Pick { .. }
            | Line::Button { .. }
            | Line::Custom => true,
            Line::Plain { .. }
            | Line::Info { .. }
            | Line::Note { .. }
            | Line::Notice { .. }
            | Line::Paragraph { .. }
            | Line::Blank => false,
        };
        hit.then_some(item.action.as_ref()).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::point;

    fn list() -> List<'static, usize> {
        let grid = Grid::new((30., 120.), 1, (660., 80.), (0., 20.));
        let items = (0..3)
            .map(|i| {
                let line = Line::Choice {
                    name: i.to_string(),
                    detail: "",
                    chosen: false,
                };
                Item::new(line, i)
            })
            .collect();
        List::new(grid, items)
    }

    #[test]
    fn a_scrolled_list_answers_taps_only_inside_its_area() {
        let area = Area::new(30., 120., 660., 600.);
        let list = list().scrolled(area, 50.);
        let tap = |y| list.tap(point(360., y), point(360., y)).copied();
        // The first row now spans 70..150 but shows only below 120.
        assert_eq!(tap(100.), None);
        assert_eq!(tap(130.), Some(0));
        // The gap between rows and the space after the last row.
        assert_eq!(tap(160.), None);
        assert_eq!(tap(200.), Some(1));
        assert_eq!(tap(400.), None);
        assert_eq!(list.tap(point(360., 130.), point(360., 200.)), None);
        assert_eq!(list.tap(point(700., 200.), point(700., 200.)), None);
        assert_eq!(list.row(1).min.y, 170.);
    }

    #[test]
    fn a_list_starting_later_keeps_rows_where_they_were() {
        let area = Area::new(30., 120., 660., 600.);
        let later = list().starting_at(5).scrolled(area, 500.);
        assert_eq!(later.row(0), later.grid.shifted(-500.).cell(5));
        // Row 5 spans 120..200 on screen; the item index comes back.
        assert_eq!(
            later.tap(point(360., 130.), point(360., 130.)).copied(),
            Some(0)
        );
        assert_eq!(
            later.tap(point(360., 230.), point(360., 230.)).copied(),
            Some(1)
        );
        // Rows before the first item have no line.
        let earlier = list().starting_at(5).scrolled(area, 400.);
        assert_eq!(earlier.tap(point(360., 130.), point(360., 130.)), None);
    }

    #[test]
    fn a_still_list_needs_both_ends_inside_one_row() {
        let list = list();
        assert_eq!(
            list.tap(point(360., 130.), point(360., 190.)).copied(),
            Some(0)
        );
        assert_eq!(list.tap(point(360., 130.), point(360., 230.)), None);
        assert_eq!(list.tap(point(10., 130.), point(10., 130.)), None);
    }
}
