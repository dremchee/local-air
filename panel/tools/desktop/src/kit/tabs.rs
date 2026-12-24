use super::{
    area,
    column::divider,
    text::{text, width},
    theme::{LABEL, LEFT, RIGHT, STRONG, TEXT},
};
use egui::{pos2, vec2, Color32, Rect, Ui};

/// How far the names of tabs stand from each other.
pub enum Gap {
    /// As far as the panel has room.
    Spread,
    Fixed(f32),
}

/// Names over a line of `color` at `bottom`, which is white under the
/// `chosen` one. Returns the one clicked.
pub fn tabs(
    ui: &Ui,
    baseline: f32,
    (bottom, color): (f32, Color32),
    gap: Gap,
    names: &[&str],
    chosen: usize,
) -> Option<usize> {
    divider(ui, bottom, color);
    let widths: Vec<_> = names.iter().map(|name| width(ui, name)).collect();
    let gap = match gap {
        Gap::Spread => (RIGHT - LEFT - widths.iter().sum::<f32>()) / (names.len() - 1) as f32,
        Gap::Fixed(gap) => gap,
    };
    let mut clicked = None;
    let mut x = LEFT;
    for (i, (name, width)) in names.iter().zip(widths).enumerate() {
        if i == chosen {
            let line = Rect::from_min_size(pos2(x, bottom - 1.5), vec2(width, 2.));
            ui.painter().rect_filled(line, 0., STRONG);
        }
        let response = area(ui, name, x, x + width, baseline);
        let color = match i == chosen {
            _ if response.hovered() => TEXT,
            true => STRONG,
            false => LABEL,
        };
        text(ui, x, baseline, name, color);
        if response.clicked() {
            clicked = Some(i);
            ui.ctx().request_repaint();
        }
        x += width + gap;
    }
    clicked
}
