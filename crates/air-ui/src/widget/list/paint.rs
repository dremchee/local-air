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
        for (line, area, alpha) in rows.left(now) {
            let row = Rect::from(area);
            if self.shows(p, row) {
                line.paint(&faded(alpha), row, marks, |_, on| f32::from(on));
            }
        }
        // Rows that fade in stay below the solid rows sliding over them.
        for fading in [true, false] {
            for (index, item) in self.items.iter().enumerate() {
                let (shift, alpha) = rows.place(item.key, now);
                let place = self.row(index);
                let row = Rect::from(place.lowered(shift));
                if (alpha < 1.) != fading || !self.shows(p, row) {
                    continue;
                }
                // The page knows a switch by the place of its row.
                let knob = |_, on| switch(place.center().y, on);
                if fading {
                    item.line.paint(&faded(alpha), row, marks, knob);
                } else {
                    item.line.paint(p, row, marks, knob);
                }
            }
        }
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
