//! The small drawings, each around its middle.
use super::theme::{DIVIDER, ERROR_TEXT, INFO_BRIGHT, SUCCESS, WARNING};
use crate::notice::Kind;
use egui::{vec2, Color32, Pos2, Rect, Shape, Stroke, Ui, Vec2};

fn polyline(ui: &Ui, center: Pos2, points: &[Vec2], stroke: Stroke) {
    let points = points.iter().map(|p| center + *p).collect();
    ui.painter().line(points, stroke);
}

pub fn chevron(ui: &Ui, center: Pos2, down: bool, size: f32, stroke: Stroke) {
    let points = if down {
        [vec2(-6., -3.), vec2(0., 3.), vec2(6., -3.)]
    } else {
        [vec2(-3., -6.), vec2(3., 0.), vec2(-3., 6.)]
    };
    polyline(ui, center, &points.map(|p| p * size), stroke);
}

/// The chevron of a list that opens.
pub fn opens(ui: &Ui, center: Pos2, color: Color32) {
    chevron(ui, center, true, 0.625, Stroke::new(1.19_f32, color));
}

pub fn tick(ui: &Ui, center: Pos2, color: Color32) {
    let points = [vec2(4.3, -3.), vec2(-1.6, 3.), vec2(-4.3, 0.3)];
    polyline(ui, center, &points, Stroke::new(1.5_f32, color));
}

pub fn cross(ui: &Ui, center: Pos2, color: Color32) {
    for x in [-4., 4.] {
        let ends = [center + vec2(x, -4.), center + vec2(-x, 4.)];
        ui.painter().line_segment(ends, Stroke::new(1.5_f32, color));
    }
}

pub fn folder(ui: &Ui, center: Pos2, color: Color32) {
    let outline = [
        vec2(-8., -5.),
        vec2(-6.5, -6.5),
        vec2(-2.5, -6.5),
        vec2(-0.5, -4.5),
        vec2(6.5, -4.5),
        vec2(8., -3.),
        vec2(8., 5.),
        vec2(6.5, 6.5),
        vec2(-6.5, 6.5),
        vec2(-8., 5.),
    ];
    let outline = outline.map(|p| center + p).to_vec();
    let stroke = Stroke::new(1.4_f32, color);
    ui.painter().add(Shape::closed_line(outline, stroke));
}

/// The dot before a message of the status bar.
pub fn dot(ui: &Ui, center: Pos2, color: Color32) {
    ui.painter().circle_filled(center, 3.5, color);
}

/// The sign of a notice.
pub fn mark(ui: &Ui, center: Pos2, kind: Kind) {
    let color = match kind {
        Kind::Success => SUCCESS,
        Kind::Info => INFO_BRIGHT,
        Kind::Warning => WARNING,
        Kind::Error => ERROR_TEXT,
    };
    let p = ui.painter();
    let stroke = Stroke::new(1.5_f32, color);
    p.circle_stroke(center, 8., stroke);
    let line = |points: &[Vec2]| polyline(ui, center, points, stroke);
    match kind {
        Kind::Success => line(&[vec2(-3.5, 0.3), vec2(-1., 2.8), vec2(3.5, -2.5)]),
        Kind::Error => {
            line(&[vec2(-2.8, -2.8), vec2(2.8, 2.8)]);
            line(&[vec2(2.8, -2.8), vec2(-2.8, 2.8)]);
        }
        Kind::Warning => {
            line(&[vec2(0., -4.), vec2(0., 0.8)]);
            p.circle_filled(center + vec2(0., 3.6), 1., color);
        }
        Kind::Info => {
            line(&[vec2(0., -0.8), vec2(0., 4.)]);
            p.circle_filled(center + vec2(0., -3.6), 1., color);
        }
    }
}

/// The line between two parts of an open list, across `gap`.
pub fn rule(ui: &Ui, gap: Rect) {
    let line = Stroke::new(1_f32, DIVIDER);
    ui.painter().hline(gap.x_range(), gap.center().y, line);
}
