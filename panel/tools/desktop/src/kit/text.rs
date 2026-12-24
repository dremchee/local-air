//! Text at the baseline it is given, in points from the top left.
use super::theme::{BASE, FONT, FONT_BAR, RIGHT, TEXT};
use egui::{pos2, text::LayoutJob, Align2, Color32, FontId, Galley, Pos2, Rect, TextFormat, Ui};
use std::sync::Arc;

const LINE: f32 = 24.;

/// Lay out `text` in lines of `height`. More than `rows` of them end with "…".
pub(super) fn paragraph(
    ui: &Ui,
    text: &str,
    color: Color32,
    size: f32,
    height: f32,
    width: f32,
    rows: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    let mut format = TextFormat::simple(FontId::proportional(size), color);
    format.line_height = Some(height);
    job.append(text, 0., format);
    ui.painter().layout_job(job)
}

fn layout(ui: &Ui, text: &str, color: Color32, width: f32, size: f32) -> Arc<Galley> {
    paragraph(ui, text, color, size, LINE, width, usize::MAX)
}

fn paint(ui: &Ui, galley: Arc<Galley>, x: f32, baseline: f32, color: Color32) {
    let ascent = galley
        .rows
        .first()
        .and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
        .unwrap_or_default();
    ui.painter()
        .galley(pos2(x, baseline - ascent), galley, color);
}

/// The parts of a line. Roboto has no "₂", so a small lowered digit stands
/// for the one at the end of CO₂.
fn parts(ui: &Ui, text: &str, color: Color32) -> (Arc<Galley>, Option<Arc<Galley>>) {
    let line = |text, size| layout(ui, text, color, f32::INFINITY, size);
    match text.strip_suffix('₂') {
        Some(text) => (line(text, FONT), Some(line("2", 10.))),
        None => (line(text, FONT), None),
    }
}

/// Draw one line from `x`.
pub fn text(ui: &Ui, x: f32, baseline: f32, text: &str, color: Color32) {
    let (line, digit) = parts(ui, text, color);
    if let Some(digit) = digit {
        paint(ui, digit, x + line.size().x, baseline + 2.5, color);
    }
    paint(ui, line, x, baseline, color);
}

pub fn width(ui: &Ui, text: &str) -> f32 {
    let (line, digit) = parts(ui, text, TEXT);
    line.size().x + digit.map_or(0., |digit| digit.size().x)
}

/// Draw one line that ends at `right`.
pub fn text_right(ui: &Ui, right: f32, baseline: f32, value: &str, color: Color32) {
    text(ui, right - width(ui, value), baseline, value, color);
}

/// Draw text from `x` to the right edge and return the baseline of its last
/// line.
pub(super) fn wrapped(ui: &Ui, x: f32, baseline: f32, text: &str, color: Color32) -> f32 {
    let galley = layout(ui, text, color, RIGHT - x, FONT);
    let more = galley.rows.len().saturating_sub(1) as f32;
    paint(ui, galley, x, baseline, color);
    baseline + more * LINE
}

/// As much of the start of `text` as fits into `room`.
pub(super) fn elided(ui: &Ui, text: &str, color: Color32, room: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.into(), FontId::proportional(FONT), color);
    job.wrap.max_width = room;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    ui.painter().layout_job(job)
}

/// Draw as much of the start of `text` as fits into `room`. Returns its end.
pub fn text_fit(ui: &Ui, x: f32, baseline: f32, text: &str, color: Color32, room: f32) -> f32 {
    let line = elided(ui, text, color, room);
    let size = line.size();
    let top = baseline - BASE - size.y / 2.;
    ui.painter().galley(pos2(x, top), line, color);
    x + size.x
}

/// As much of the end of `text` as fits into `room`, for a path, whose end
/// tells more.
pub fn tail(ui: &Ui, text: &str, room: f32) -> String {
    let mut shown = text;
    while !shown.is_empty() && width(ui, shown) > room - 16. {
        let mut chars = shown.chars();
        chars.next();
        shown = chars.as_str();
    }
    match shown.len() < text.len() {
        true => format!("…{shown}"),
        false => text.into(),
    }
}

/// A line of the bars around the display. Returns its place.
pub fn caption(ui: &Ui, at: Pos2, align: Align2, text: &str, color: Color32) -> Rect {
    let font = FontId::proportional(FONT_BAR);
    ui.painter().text(at, align, text, font, color)
}
