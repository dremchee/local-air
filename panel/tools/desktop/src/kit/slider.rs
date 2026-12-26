use super::{
    place,
    theme::{DIM, FAINT, KNOB, LEFT, RAIL, STRONG},
};
use egui::{pos2, vec2, Id, PointerButton, Rect, Sense, Ui};
use std::ops::RangeInclusive;

/// The length of the rail and the radius of the knob.
const LENGTH: f32 = 222.;
const RADIUS: f32 = 6.;

/// A rail with a round knob, `y` at its middle. Returns the value under the
/// pointer while it is held, rounded to `step`.
pub fn slider(
    ui: &Ui,
    y: f32,
    value: f64,
    range: RangeInclusive<f64>,
    step: f64,
    enabled: bool,
) -> Option<f64> {
    let rail = Rect::from_min_size(pos2(LEFT, y - 1.), vec2(LENGTH, 2.));
    ui.painter()
        .rect_filled(rail, 0., if enabled { DIM } else { FAINT });
    if !enabled {
        return None;
    }
    let (low, high) = (*range.start(), *range.end());
    let (start, length) = (LEFT + RADIUS, LENGTH - 2. * RADIUS);
    let touch = rail.expand2(vec2(RADIUS, 12.));
    let id = Id::new(("slider", place(ui, LEFT, y)));
    let response = ui
        .interact(touch, id, Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut shown = value;
    let mut moved = None;
    if response.is_pointer_button_down_on() || response.dragged_by(PointerButton::Primary) {
        if let Some(at) = response.interact_pointer_pos() {
            let part = f64::from(((at.x - start) / length).clamp(0., 1.));
            shown = ((low + part * (high - low)) / step).round() * step;
            moved = (shown != value).then_some(shown);
        }
    }
    let part = ((shown - low) / (high - low)).clamp(0., 1.) as f32;
    let knob = pos2(start + part * length, y);
    ui.painter()
        .rect_filled(Rect::from_min_max(rail.min, pos2(knob.x, y + 1.)), 0., RAIL);
    let lit = response.hovered() || response.dragged();
    let color = if lit { STRONG } else { KNOB };
    ui.painter().circle_filled(knob, RADIUS, color);
    moved
}
