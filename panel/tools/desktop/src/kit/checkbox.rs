use super::{
    area, icon,
    text::text,
    theme::{BACKGROUND, BASE, KNOB, LABEL, LEFT, RIGHT, TEXT},
};
use egui::{pos2, vec2, Align2, CornerRadius, Stroke, StrokeKind, Ui};

/// A name with a box at the right edge. True on a click.
pub fn checkbox(ui: &Ui, baseline: f32, name: &str, on: bool) -> bool {
    text(ui, LEFT, baseline, name, LABEL);
    let response = area(ui, name, LEFT, RIGHT, baseline);
    let middle = pos2(RIGHT - 7.67, baseline - BASE);
    let square = Align2::CENTER_CENTER.anchor_size(middle, vec2(15.33, 15.33));
    let corners = CornerRadius::same(3);
    if on {
        ui.painter().rect_filled(square, corners, KNOB);
        icon::tick(ui, middle, BACKGROUND);
    } else {
        let color = if response.hovered() { TEXT } else { LABEL };
        let stroke = Stroke::new(1_f32, color);
        ui.painter()
            .rect_stroke(square, corners, stroke, StrokeKind::Inside);
    }
    response.clicked()
}
