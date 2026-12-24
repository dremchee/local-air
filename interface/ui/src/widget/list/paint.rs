//! Painting of a list with egui.
use super::{Line, List, Rows, Tone};
use crate::{
    color,
    icon::Icon,
    label::{fit_font, fit_label},
    layout,
    text::NOTE,
    widget::{InfoRow, OptionRow, PickRow, PlainRow, Switch, SwitchRow, Trailing},
};
use egui::{vec2, Align2, Color32, Painter, Rect};
use std::time::Duration;

impl Tone {
    pub const fn color(self) -> Color32 {
        match self {
            Self::Text => color::TEXT,
            Self::Muted => color::MUTED,
            Self::Warning => color::WARNING,
            Self::MutedMqtt => color::variant::MUTED_MQTT_LIST,
        }
    }
}

/// Icons the list draws at the end of rows.
#[derive(Clone, Copy, Debug)]
pub struct Marks {
    pub check: Icon,
    pub enter: Icon,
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
            Line::Note { text, tone } => fit_label(
                p,
                row.left() + layout::INSET,
                row.center().y,
                Align2::LEFT_CENTER,
                text,
                tone.color(),
                row.width() - 2. * layout::INSET,
            ),
            Line::Notice { text, tone } => {
                let width = row.width() - 2. * layout::INSET;
                p.text(
                    row.center(),
                    Align2::CENTER_CENTER,
                    text,
                    fit_font(p, text, NOTE.size, width),
                    tone.color(),
                );
            }
            Line::Paragraph { text, tone } => {
                let width = row.width() - 2. * layout::INSET;
                NOTE.layout(p, text, width, tone.color())
                    .paint(p, row.left_top() + vec2(layout::INSET, 0.));
            }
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

/// The part of the painter below `edge`.
fn below(p: &Painter, edge: f32) -> Painter {
    let mut clip = p.clip_rect();
    clip.min.y = clip.min.y.max(edge);
    p.with_clip_rect(clip)
}

impl<A> List<'_, A> {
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
            let row = Rect::from(self.row(index));
            if !self.shows(p, row) {
                continue;
            }
            item.line.paint(p, row, marks, &switch);
            after(index, row);
        }
    }

    /// Paint the lines on their way to their places. Without motion this is
    /// the same as `paint`.
    pub fn paint_moving(
        &self,
        p: &Painter,
        marks: Marks,
        switch: impl Fn(f32, bool) -> f32,
        rows: &Rows,
        now: Duration,
    ) {
        if !rows.moving(now) {
            return self.paint(p, marks, switch);
        }
        let faded = |alpha| {
            let mut layer = p.clone();
            layer.multiply_opacity(alpha);
            layer
        };
        for (left, area, alpha) in rows.left(now).filter(|(left, ..)| left.edge.is_none()) {
            let row = Rect::from(area);
            if self.shows(p, row) {
                left.line
                    .paint(&faded(alpha), row, marks, |_, on| f32::from(on));
            }
        }
        // From back to front: rows that fade in, rows sliding out from under
        // another row, the lowest first, and solid rows that cover both.
        let mut fading = Vec::new();
        let mut sliding = Vec::new();
        let mut solid = Vec::new();
        for (index, item) in self.items.iter().enumerate() {
            let (shift, alpha) = rows.place(item.key, now);
            let cover = item.under.filter(|_| shift != 0.);
            let edge = cover.and_then(|key| Some(self.row(self.find(key)?).max.y));
            let layer = match edge {
                Some(edge) => {
                    sliding.push((below(p, edge), index, shift));
                    continue;
                }
                None if alpha < 1. => &mut fading,
                None => &mut solid,
            };
            layer.push((faded(alpha), index, shift));
        }
        let line = |(layer, index, shift): &(Painter, usize, f32)| {
            let place = self.row(*index);
            let row = Rect::from(place.lowered(*shift));
            if self.shows(layer, row) {
                // The page knows a switch by the place of its row.
                let knob = |_, on| switch(place.center().y, on);
                self.items[*index].line.paint(layer, row, marks, knob);
            }
        };
        fading.iter().for_each(line);
        let mut leaving: Vec<_> = rows.left(now).collect();
        leaving.reverse();
        for (left, area, _) in leaving {
            let Some(edge) = left.edge else { continue };
            let (layer, row) = (below(p, edge), Rect::from(area));
            if self.shows(&layer, row) {
                left.line.paint(&layer, row, marks, |_, on| f32::from(on));
            }
        }
        sliding.iter().rev().for_each(line);
        solid.iter().for_each(line);
    }

    /// Whether to paint `row`. Rows that only touch the clip edge are
    /// skipped too.
    fn shows(&self, p: &Painter, row: Rect) -> bool {
        let clip = p.clip_rect();
        self.paint_hidden
            || (row.top() < clip.bottom()
                && row.bottom() > clip.top()
                && row.left() < clip.right()
                && row.right() > clip.left())
    }
}
