//! Painting of a list with egui.
use super::{Line, List, Tone};
use crate::{
    color,
    icon::Icon,
    label::fit_label,
    layout,
    widget::{InfoRow, OptionRow, PickRow, PlainRow, Switch, SwitchRow, Trailing},
};
use egui::{Align2, Color32, Painter, Rect};

impl Tone {
    pub const fn color(self) -> Color32 {
        match self {
            Self::Text => color::TEXT,
            Self::Muted => color::MUTED,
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
}
