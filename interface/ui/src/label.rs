//! One-line text that shrinks to fit its width.
use crate::text;
use egui::{pos2, Align2, Color32, FontId, Painter};

/// The font `size` scaled down so that `text` fits `max_width`. Text that
/// already fits keeps its size.
pub fn fit_font(p: &Painter, text: &str, size: f32, max_width: f32) -> FontId {
    let width = p
        .layout_no_wrap(text.to_owned(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x;
    FontId::proportional(if width > max_width {
        (size * max_width / width).floor()
    } else {
        size
    })
}

/// A label at `text::LABEL` size, anchored at `x`, `y` by `align` and shrunk
/// to `width`. The 1 px lift matches the stock firmware's baseline.
pub fn fit_label(
    p: &Painter,
    x: f32,
    y: f32,
    align: Align2,
    label: &str,
    color: Color32,
    width: f32,
) {
    p.text(
        pos2(x, y - 1.),
        align,
        label,
        fit_font(p, label, text::LABEL, width),
        color,
    );
}
