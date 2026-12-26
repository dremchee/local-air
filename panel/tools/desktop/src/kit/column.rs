use super::{
    button::{button, Style},
    checkbox::checkbox,
    entry::entry,
    icon::chevron,
    label_area,
    menu::menu,
    slider::slider,
    tabs::{tabs, TabBar},
    text::{text, text_right, wrapped},
    theme::{
        BASE, BUTTON, CHEVRON, DIVIDER, FACT, FAINT, GAP, HEAD, LABEL, LEFT, LINE, NAME, RIGHT,
        ROW, SLIDER, TEXT, WIDTH,
    },
};
use crate::log::Entry;
use egui::{pos2, vec2, Color32, Rangef, Rect, Stroke, Ui};
use std::ops::RangeInclusive;

/// A thin line across `x` at `y`.
pub fn line(ui: &Ui, x: impl Into<Rangef>, y: f32, color: Color32) {
    let line = Rect::from_x_y_ranges(x, y..=y + LINE);
    ui.painter().rect_filled(line, 0., color);
}

/// A line across the panel.
pub fn divider(ui: &Ui, y: f32, color: Color32) {
    line(ui, 0.0..=WIDTH, y, color);
}

/// The blocks of a tab, one under another. Each takes its height and a line
/// divides it from the one above, so blocks can be added, moved and folded
/// without counting coordinates.
pub struct Column<'a> {
    pub ui: &'a mut Ui,
    top: f32,
    y: f32,
    /// Nothing stands above that needs a line.
    first: bool,
}

impl<'a> Column<'a> {
    pub fn new(ui: &'a mut Ui) -> Self {
        let top = ui.max_rect().top();
        Self::at(ui, top)
    }

    /// A column that starts at `top`.
    pub fn at(ui: &'a mut Ui, top: f32) -> Self {
        Self {
            ui,
            top,
            y: top,
            first: true,
        }
    }

    /// Where the next block starts.
    pub fn end(&self) -> f32 {
        self.y
    }

    /// Tell the scroll area how much of it the column fills.
    pub fn finish(self) {
        self.ui
            .allocate_space(vec2(RIGHT - LEFT, self.y - self.top));
    }

    pub fn space(&mut self, height: f32) {
        self.y += height;
    }

    /// Room for a block of `height`. Returns its top.
    fn block(&mut self, height: f32) -> f32 {
        if !std::mem::take(&mut self.first) {
            line(self.ui, LEFT..=RIGHT, self.y, FAINT);
        }
        let top = self.y;
        self.y += height;
        top
    }

    /// The name of a group with a chevron that folds it. True when the group
    /// is open. `folded` holds the names of the folded ones.
    pub fn group(&mut self, folded: &mut Vec<&'static str>, name: &'static str) -> bool {
        let (ui, top) = (&*self.ui, self.y);
        if top > self.top {
            divider(ui, top, DIVIDER);
        }
        let baseline = top + HEAD / 2. + BASE;
        let open = !folded.contains(&name);
        let response = label_area(ui, name, LEFT, RIGHT, baseline);
        let sign = if response.hovered() {
            TEXT
        } else {
            NAME.linear_multiply(0.5)
        };
        let at = pos2(CHEVRON, baseline - BASE);
        chevron(ui, at, open, 0.667, Stroke::new(1.33_f32, sign));
        text(ui, LEFT, baseline, name, NAME);
        if response.clicked() {
            if open {
                folded.push(name);
            } else {
                folded.retain(|folded| *folded != name);
            }
            ui.ctx().request_repaint();
        }
        self.y += HEAD;
        // A line between the name of a group and its controls.
        if open {
            divider(ui, self.y, FAINT);
        }
        self.first = true;
        open
    }

    /// The name of a group that does not fold.
    pub fn title(&mut self, name: &str) {
        text(self.ui, LEFT, self.y + HEAD / 2. + BASE, name, NAME);
        self.y += HEAD;
        self.first = false;
    }

    /// What a folded group still says, next to its name.
    pub fn aside(&mut self, value: &str) {
        let baseline = self.y - HEAD / 2. + BASE;
        text_right(self.ui, RIGHT - 26., baseline, value, LABEL);
    }

    /// A row for a control. Returns the baseline of its text.
    pub fn row(&mut self) -> f32 {
        self.block(ROW) + ROW / 2. + BASE
    }

    /// A row with a name. Returns its baseline.
    pub fn named(&mut self, name: &str) -> f32 {
        let baseline = self.row();
        text(self.ui, LEFT, baseline, name, LABEL);
        baseline
    }

    /// A name and a value to read.
    pub fn value(&mut self, name: &str, value: &str) {
        let baseline = self.named(name);
        text_right(self.ui, RIGHT, baseline, value, TEXT);
    }

    /// The same in a lower row, for many of them.
    pub fn fact(&mut self, name: &str, value: &str) {
        let baseline = self.block(FACT) + FACT / 2. + BASE;
        text(self.ui, LEFT, baseline, name, LABEL);
        text_right(self.ui, RIGHT, baseline, value, TEXT);
    }

    /// A name with a list of options. Returns the one picked.
    pub fn choice(&mut self, name: &str, current: &str, options: &[&str]) -> Option<usize> {
        let baseline = self.named(name);
        menu(self.ui, name, baseline, current, options)
    }

    /// A name with a box. True on a click.
    pub fn checkbox(&mut self, name: &str, on: bool) -> bool {
        let baseline = self.row();
        checkbox(self.ui, baseline, name, on)
    }

    /// A name, its slider below and the value as `shown` next to it. Returns
    /// the value while it is moved.
    pub fn slider(
        &mut self,
        name: &str,
        value: f64,
        range: RangeInclusive<f64>,
        step: f64,
        enabled: bool,
        shown: &str,
    ) -> Option<f64> {
        let top = self.block(SLIDER);
        text(self.ui, LEFT, top + 27., name, LABEL);
        let middle = top + 48.;
        let moved = slider(self.ui, middle, value, range, step, enabled);
        text_right(self.ui, RIGHT, middle + BASE, shown, TEXT);
        moved
    }

    /// The places of `count` equal buttons, `columns` side by side, with
    /// `pad` above and below them.
    pub fn cells(&mut self, count: usize, columns: usize, pad: f32) -> Vec<Rect> {
        let rows = count.div_ceil(columns) as f32;
        let top = pad + self.block(rows * (BUTTON + GAP) - GAP + 2. * pad);
        let wide = (RIGHT - LEFT - GAP * (columns - 1) as f32) / columns as f32;
        let place = |i| {
            let x = LEFT + (wide + GAP) * (i % columns) as f32;
            let y = top + (BUTTON + GAP) * (i / columns) as f32;
            Rect::from_min_size(pos2(x, y), vec2(wide, BUTTON))
        };
        (0..count).map(place).collect()
    }

    /// One button as wide as the panel. True on a click.
    pub fn button(&mut self, name: &str, style: Style) -> bool {
        let place = self.cells(1, 1, GAP)[0];
        button(self.ui, place, name, style)
    }

    /// Text in as many lines as it needs.
    pub fn note(&mut self, note: &str) {
        self.y = wrapped(self.ui, LEFT, self.y + 14., note, LABEL) + 16.;
    }

    /// Tabs inside a group. Returns the one clicked.
    pub fn tabs(&mut self, names: &[&str], chosen: usize) -> Option<usize> {
        let baseline = self.y + HEAD / 2. + BASE;
        self.y += HEAD;
        let line = (self.y, FAINT);
        let clicked = tabs(self.ui, baseline, line, TabBar::Inline(24.), names, chosen);
        self.y += 1.;
        clicked
    }

    /// An entry of the log, in full when `open`. True on a click.
    pub fn entry(&mut self, id: usize, message: &Entry, open: bool) -> bool {
        if !std::mem::take(&mut self.first) {
            divider(self.ui, self.y, FAINT);
        }
        let (height, clicked) = entry(self.ui, id, self.y, message, open);
        self.y += height;
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;

    #[test]
    fn blocks_stand_one_under_another_and_a_folded_group_takes_no_room() {
        let mut ends = Vec::new();
        let mut folded = vec!["Second"];
        Canvas::new().draw([WIDTH as usize, 720], 1., |ui| {
            ends.clear();
            let mut column = Column::new(ui);
            for name in ["First", "Second"] {
                if column.group(&mut folded, name) {
                    column.value("Name", "Value");
                    let cells = column.cells(3, 2, GAP);
                    // The third button starts a row of its own.
                    assert_eq!(cells[0].top(), HEAD + ROW + GAP);
                    assert_eq!(cells[1].right(), RIGHT);
                    assert_eq!(cells[2].min, cells[0].left_bottom() + vec2(0., GAP));
                }
                ends.push(column.end());
            }
            column.finish();
        });
        let first = HEAD + ROW + 2. * BUTTON + 3. * GAP;
        assert_eq!(ends, [first, first + HEAD]);
    }
}
