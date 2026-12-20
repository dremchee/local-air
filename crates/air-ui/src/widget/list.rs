//! A settings page as a list of lines. The page describes its lines once,
//! and the same description paints the page and answers taps, so a row can
//! never be painted in one place and handled in another.
use super::{Button, OptionRow, SwitchRow, Trailing};
use crate::{container::Grid, icon::Icon, label::fit_label, layout, widget::Switch};
use egui::{Align2, Color32, Painter, Pos2};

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
    /// A tile that opens another page, with the current value.
    Link { name: &'a str, value: String },
    /// One choice of several, marked when chosen.
    Choice { name: String, chosen: bool },
    /// Text without a background, such as a status or a section title.
    Note { text: String, color: Color32 },
    /// A text action across the row.
    Button { text: &'a str, kind: Button },
    /// A row the page paints itself, such as a slider. The list leaves it
    /// empty and does not answer taps on it.
    Blank,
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

pub struct List<'a, A> {
    pub grid: Grid,
    pub items: Vec<Item<'a, A>>,
}

impl<A> List<'_, A> {
    /// Paint every line. `switch` gives the knob position of a switch in the
    /// row centred at `y`, so the caller can animate it.
    pub fn paint(&self, p: &Painter, marks: Marks, switch: impl Fn(f32, bool) -> f32) {
        for (index, item) in self.items.iter().enumerate() {
            let row = self.grid.cell(index);
            match &item.line {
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
                Line::Link { name, value } => OptionRow {
                    name,
                    detail: value,
                    trailing: Trailing::Enter(marks.enter),
                }
                .paint(p, row),
                Line::Choice { name, chosen } => OptionRow {
                    name,
                    detail: "",
                    trailing: if *chosen {
                        Trailing::Check(marks.check)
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
                &Line::Button { text, kind } => kind.paint(p, row, text, true),
                Line::Blank => {}
            }
        }
    }

    /// The action of the line a tap from `start` to `end` landed on.
    pub fn tap(&self, start: Pos2, end: Pos2) -> Option<&A> {
        self.items.iter().enumerate().find_map(|(index, item)| {
            let row = self.grid.cell(index);
            let hit = match item.line {
                Line::Switch { available, .. } => available && Switch::hit(row, start, end),
                Line::Link { .. } | Line::Choice { .. } | Line::Button { .. } => {
                    row.contains(start) && row.contains(end)
                }
                Line::Note { .. } | Line::Blank => false,
            };
            hit.then_some(item.action.as_ref()).flatten()
        })
    }
}
