//! A settings page as a list of lines. The page describes its lines once,
//! and the same description paints the page and answers taps, so a row can
//! never be painted in one place and handled in another.
use super::{Button, InfoRow, OptionRow, PickRow, PlainRow, SwitchRow, Trailing};
use crate::{container::Grid, icon::Icon, label::fit_label, layout, widget::Switch};
use egui::{Align2, Color32, Painter, Pos2, Rect};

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
    Note { text: String, color: Color32 },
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

impl Line<'_> {
    /// Paint the line in `row`. `switch` gives the knob position of a switch
    /// in the row centred at `y`.
    pub fn paint(&self, p: &Painter, row: Rect, marks: Marks, switch: impl Fn(f32, bool) -> f32) {
        match self {
            &Line::Switch {
                name,
                on,
                available,
            } => SwitchRow {
                name,
                switch: Switch {
                    on,
                    position: switch(row.center().y, on),
                },
                available,
            }
            .paint(p, row),
            Line::Plain { name, value } => PlainRow {
                name,
                detail: value,
            }
            .paint(p, row),
            Line::Link { name, value } => OptionRow {
                name,
                detail: value,
                trailing: Trailing::Enter(marks.enter),
            }
            .paint(p, row),
            Line::Choice {
                name,
                detail,
                chosen,
            } => OptionRow {
                name,
                detail,
                trailing: if *chosen {
                    Trailing::Check(marks.check)
                } else if !detail.is_empty() {
                    Trailing::Enter(marks.enter)
                } else {
                    Trailing::None
                },
            }
            .paint(p, row),
            Line::Note { text, color } => fit_label(
                p,
                row.left() + layout::INSET,
                row.center().y,
                Align2::LEFT_CENTER,
                text,
                *color,
                row.width() - 2. * layout::INSET,
            ),
            Line::Info {
                name,
                value,
                dimmed,
            } => InfoRow {
                name,
                value,
                dimmed: *dimmed,
            }
            .paint(p, row),
            Line::Pick {
                name,
                detail,
                picked,
            } => PickRow {
                name,
                detail,
                picked: *picked,
            }
            .paint(p, row),
            &Line::Button {
                text,
                kind,
                enabled,
            } => kind.paint(p, row, text, enabled),
            Line::Blank | Line::Custom => {}
        }
    }
}

/// A line and what a tap on it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Item<'a, A> {
    pub line: Line<'a>,
    pub action: Option<A>,
}

impl<'a, A> Item<'a, A> {
    pub fn new(line: Line<'a>, action: A) -> Self {
        Self {
            line,
            action: Some(action),
        }
    }

    /// A line that does not react to taps.
    pub fn still(line: Line<'a>) -> Self {
        Self { line, action: None }
    }
}

/// Icons the list draws at the end of rows.
#[derive(Clone, Copy, Debug)]
pub struct Marks {
    pub check: Icon,
    pub enter: Icon,
}

/// The part of the screen a scrolling list shows, and how far its rows have
/// moved up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub area: Rect,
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
}

impl<'a, A> List<'a, A> {
    pub fn new(grid: Grid, items: Vec<Item<'a, A>>) -> Self {
        Self {
            grid,
            items,
            viewport: None,
            paint_hidden: false,
            first: 0,
        }
    }

    /// The list scrolled by `offset` inside `area`.
    pub fn scrolled(self, area: Rect, offset: f32) -> Self {
        Self {
            viewport: Some(Viewport { area, offset }),
            ..self
        }
    }

    /// The items start at row `first`.
    pub fn starting_at(self, first: usize) -> Self {
        Self { first, ..self }
    }

    /// Where the row of a line is now, after scrolling.
    pub fn row(&self, index: usize) -> Rect {
        let offset = self.viewport.map_or(0., |v| v.offset);
        self.grid.shifted(-offset).cell(self.first + index)
    }

    /// The item under `pos` in a scrolling list. A row includes its top edge
    /// and the gap below it does not count.
    fn index_at(&self, viewport: Viewport, pos: Pos2) -> Option<usize> {
        let area = viewport.area;
        let y = pos.y + viewport.offset - self.grid.origin.y;
        (area.contains(pos)
            && pos.y < area.bottom()
            && pos.x < area.right()
            && y >= 0.
            && y % self.grid.pitch() < self.grid.cell.y)
            .then_some((y / self.grid.pitch()) as usize)
            .and_then(|row| row.checked_sub(self.first))
    }

    /// Paint the lines. Rows outside the painter's clip are skipped.
    /// `switch` gives the knob position of a switch in the row centred at
    /// `y`, so the caller can animate it.
    pub fn paint(&self, p: &Painter, marks: Marks, switch: impl Fn(f32, bool) -> f32) {
        self.paint_with(p, marks, switch, |_, _| {});
    }

    /// Paint the lines, and after each painted row call `after` with its
    /// index and rect, so the page can draw over the row, such as a
    /// progress indicator, before the next row is painted.
    pub fn paint_with(
        &self,
        p: &Painter,
        marks: Marks,
        switch: impl Fn(f32, bool) -> f32,
        mut after: impl FnMut(usize, Rect),
    ) {
        for (index, item) in self.items.iter().enumerate() {
            let row = self.row(index);
            // Rows that only touch the clip edge are skipped too.
            let clip = p.clip_rect();
            if !self.paint_hidden
                && (row.top() >= clip.bottom()
                    || row.bottom() <= clip.top()
                    || row.left() >= clip.right()
                    || row.right() <= clip.left())
            {
                continue;
            }
            item.line.paint(p, row, marks, &switch);
            after(index, row);
        }
    }

    /// The action of the line a tap from `start` to `end` landed on.
    pub fn tap(&self, start: impl Into<Pos2>, end: impl Into<Pos2>) -> Option<&A> {
        let (start, end) = (start.into(), end.into());
        if let Some(viewport) = self.viewport {
            let index = self.index_at(viewport, start)?;
            if self.index_at(viewport, end)? != index {
                return None;
            }
            let item = self.items.get(index)?;
            let hit = match item.line {
                Line::Switch { available, .. } => {
                    available && Switch::hit(self.row(index), start, end)
                }
                Line::Link { .. }
                | Line::Choice { .. }
                | Line::Pick { .. }
                | Line::Button { .. }
                | Line::Custom => true,
                Line::Plain { .. } | Line::Info { .. } | Line::Note { .. } | Line::Blank => false,
            };
            return hit.then_some(item.action.as_ref()).flatten();
        }
        self.items.iter().enumerate().find_map(|(index, item)| {
            let row = self.grid.cell(self.first + index);
            let hit = match item.line {
                Line::Switch { available, .. } => available && Switch::hit(row, start, end),
                Line::Link { .. }
                | Line::Choice { .. }
                | Line::Pick { .. }
                | Line::Button { .. }
                | Line::Custom => row.contains(start) && row.contains(end),
                Line::Plain { .. } | Line::Info { .. } | Line::Note { .. } | Line::Blank => false,
            };
            hit.then_some(item.action.as_ref()).flatten()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn list() -> List<'static, usize> {
        let grid = Grid {
            origin: pos2(30., 120.),
            columns: 1,
            cell: vec2(660., 80.),
            gap: vec2(0., 20.),
        };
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
        let area = Rect::from_min_max(pos2(30., 120.), pos2(690., 720.));
        let list = list().scrolled(area, 50.);
        let tap = |y| list.tap(pos2(360., y), pos2(360., y)).copied();
        // The first row now spans 70..150 but shows only below 120.
        assert_eq!(tap(100.), None);
        assert_eq!(tap(130.), Some(0));
        // The gap between rows and the space after the last row.
        assert_eq!(tap(160.), None);
        assert_eq!(tap(200.), Some(1));
        assert_eq!(tap(400.), None);
        assert_eq!(list.tap(pos2(360., 130.), pos2(360., 200.)), None);
        assert_eq!(list.tap(pos2(700., 200.), pos2(700., 200.)), None);
        assert_eq!(list.row(1).top(), 170.);
    }

    #[test]
    fn a_list_starting_later_keeps_rows_where_they_were() {
        let area = Rect::from_min_max(pos2(30., 120.), pos2(690., 720.));
        let later = list().starting_at(5).scrolled(area, 500.);
        assert_eq!(later.row(0), later.grid.shifted(-500.).cell(5));
        // Row 5 spans 120..200 on screen; the item index comes back.
        assert_eq!(
            later.tap(pos2(360., 130.), pos2(360., 130.)).copied(),
            Some(0)
        );
        assert_eq!(
            later.tap(pos2(360., 230.), pos2(360., 230.)).copied(),
            Some(1)
        );
        // Rows before the first item have no line.
        let earlier = list().starting_at(5).scrolled(area, 400.);
        assert_eq!(earlier.tap(pos2(360., 130.), pos2(360., 130.)), None);
    }

    #[test]
    fn a_still_list_needs_both_ends_inside_one_row() {
        let list = list();
        assert_eq!(
            list.tap(pos2(360., 130.), pos2(360., 190.)).copied(),
            Some(0)
        );
        assert_eq!(list.tap(pos2(360., 130.), pos2(360., 230.)), None);
        assert_eq!(list.tap(pos2(10., 130.), pos2(10., 130.)), None);
    }
}
