//! Paints the drawing of an add-on program, scaled to the space it got.
use crate::Host;
use air_package::canvas::{Canvas, Color, Command, Pen, Style, TextAlign};
use egui::{
    epaint::{PathShape, RectShape},
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind,
};

/// An area of a painted drawing that takes a tap.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub id: String,
    /// On the display.
    pub rect: Rect,
    /// The top left corner of the drawing on the display and its scale.
    origin: Pos2,
    scale: f32,
}

/// The target of a tap that began at `start` and ended at `end`, with the
/// end in the pixels of its canvas. The target painted last wins, and both
/// ends must have the same one.
pub fn hit(regions: &[Region], start: Pos2, end: Pos2) -> Option<(&str, [f32; 2])> {
    let at = |point| regions.iter().rev().find(|r| r.rect.contains(point));
    let target = at(end)?;
    if at(start)?.id != target.id {
        return None;
    }
    let point = (end - target.origin) / target.scale;
    Some((&target.id, [point.x, point.y]))
}

fn color([r, g, b, a]: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Paint `canvas` as large as fits `area`, in its middle.
pub(crate) fn paint(
    p: &Painter,
    canvas: &Canvas,
    area: Rect,
    russian: bool,
    host: &dyn Host,
) -> Vec<Region> {
    let size = vec2(canvas.width, canvas.height);
    let scale = (area.width() / size.x).min(area.height() / size.y);
    if !(scale > 0. && scale.is_finite()) {
        return Vec::new();
    }
    let place = Rect::from_center_size(area.center(), size * scale);
    let origin = place.min;
    let p = p.with_clip_rect(place.intersect(p.clip_rect()));
    let at = |[x, y]: [f32; 2]| origin + vec2(x, y) * scale;
    let stroke = |pen: Pen| Stroke::new(pen.width * scale, color(pen.color));
    let look = |style: &Style| {
        (
            style.fill.map_or(Color32::TRANSPARENT, color),
            style.pen.map_or(Stroke::NONE, stroke),
        )
    };
    for command in &canvas.commands {
        match command {
            Command::Clear(fill) => {
                p.rect_filled(place, 0., color(*fill));
            }
            Command::Line { from, to, pen } => {
                p.line_segment([at(*from), at(*to)], stroke(*pen));
            }
            Command::Arc {
                center,
                radius,
                start,
                sweep,
                pen,
            } => {
                let sweep = sweep.clamp(-360., 360.);
                // A step of three degrees is under a pixel off the largest arc.
                let steps = (sweep.abs() / 3.).ceil() as usize;
                let center = at(*center);
                let points = (0..=steps)
                    .map(|i| {
                        let angle = start + sweep * i as f32 / steps.max(1) as f32;
                        let (sin, cos) = angle.to_radians().sin_cos();
                        center + vec2(cos, sin) * *radius * scale
                    })
                    .collect();
                if steps > 0 {
                    p.add(PathShape::line(points, stroke(*pen)));
                }
            }
            Command::Rect {
                at: from,
                size,
                radius,
                style,
            } => {
                let rect = Rect::from_min_size(at(*from), vec2(size[0], size[1]) * scale);
                let corner = CornerRadius::same((radius * scale).round().min(255.) as u8);
                let (fill, stroke) = look(style);
                p.add(RectShape::new(
                    rect,
                    corner,
                    fill,
                    stroke,
                    StrokeKind::Middle,
                ));
            }
            Command::Circle {
                center,
                radius,
                style,
            } => {
                let (fill, stroke) = look(style);
                p.circle(at(*center), radius * scale, fill, stroke);
            }
            Command::Text {
                at: from,
                text,
                size,
                align,
                color: ink,
            } => {
                let align = match align {
                    TextAlign::Left => Align2::LEFT_CENTER,
                    TextAlign::Center => Align2::CENTER_CENTER,
                    TextAlign::Right => Align2::RIGHT_CENTER,
                };
                let font = FontId::proportional(size * scale);
                p.text(at(*from), align, text.get(russian), font, color(*ink));
            }
            Command::Icon {
                file,
                at: from,
                size,
            } => {
                if let Some(texture) = host.icon(file, *size as u32) {
                    p.add(Shape::image(
                        texture,
                        Rect::from_min_size(at(*from), vec2(*size, *size) * scale),
                        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                        Color32::WHITE,
                    ));
                }
            }
        }
    }
    canvas
        .hits
        .iter()
        .map(|hit| {
            let size = vec2(hit.size[0], hit.size[1]) * scale;
            Region {
                id: hit.id.clone(),
                rect: Rect::from_min_size(at(hit.at), size).intersect(p.clip_rect()),
                origin,
                scale,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(id: &str, left: f32) -> Region {
        Region {
            id: id.into(),
            rect: Rect::from_min_size(pos2(left, 100.), vec2(100., 100.)),
            origin: pos2(50., 100.),
            scale: 0.5,
        }
    }

    #[test]
    fn a_tap_needs_one_target_at_both_ends_and_the_last_one_wins() {
        let regions = [region("below", 100.), region("above", 150.)];
        let tap = |from, to| hit(&regions, pos2(from, 150.), pos2(to, 150.));
        assert_eq!(tap(110., 120.), Some(("below", [140., 100.])));
        assert_eq!(tap(160., 170.), Some(("above", [240., 100.])));
        assert_eq!(tap(110., 170.), None);
        assert_eq!(tap(20., 30.), None);
    }
}
