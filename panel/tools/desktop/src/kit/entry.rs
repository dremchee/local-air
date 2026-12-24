use super::{
    text::paragraph,
    theme::{FONT_LOG, LABEL, LEFT, NAME, RIGHT, TEXT},
};
use crate::log::Entry;
use egui::{pos2, vec2, Id, Rect, Sense, Ui};

/// Where the module and the message start, after the time.
const FROM: f32 = LEFT + 56.;
/// Above the text and below it.
const PAD: f32 = 10.;

/// An entry of the log at `top`: the time and the module, and below them as
/// much of the message as fits, or all of it when `open`. Returns the height
/// and whether it was clicked.
pub fn entry(ui: &Ui, id: usize, top: f32, entry: &Entry, open: bool) -> (f32, bool) {
    let line = |text, rows| paragraph(ui, text, LABEL, FONT_LOG, 16., RIGHT - FROM, rows);
    let module = line(&entry.area, 1);
    let message = line(&entry.message, if open { usize::MAX } else { 1 });
    let first = top + PAD;
    let second = first + module.size().y + 2.;
    let height = second - top + message.size().y + PAD;
    let area = Rect::from_min_size(pos2(LEFT, top), vec2(RIGHT - LEFT, height));
    let response = ui.interact(area, Id::new(("log", id)), Sense::click());
    let paint = |x, y, galley, color| {
        ui.painter()
            .galley_with_override_text_color(pos2(x, y), galley, color);
    };
    let quiet = if response.hovered() { TEXT } else { LABEL };
    paint(LEFT, first, line(&entry.time, 1), LABEL);
    paint(FROM, first, module, NAME);
    paint(FROM, second, message, quiet);
    (height, response.clicked())
}
