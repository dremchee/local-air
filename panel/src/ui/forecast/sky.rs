use super::data::Sky;
use egui::{vec2, Color32, Painter, Pos2, Rect, Stroke, Vec2};

const GOLD: Color32 = Color32::from_rgb(255, 207, 87);
const ICE: Color32 = Color32::from_rgb(225, 241, 252);
const CLOUD: Color32 = Color32::from_rgb(193, 223, 247);
const BLUE: Color32 = Color32::from_rgb(103, 199, 255);

pub(super) fn draw(p: &Painter, center: Pos2, size: f32, sky: Sky) {
    let point = |x, y| center + vec2(x, y) * size;
    match sky {
        Sky::Unknown => (),
        Sky::Sun => sun(p, center, size),
        Sky::Moon => moon(p, center, size),
        Sky::Cloud => cloud(p, center, size),
        Sky::PartlyCloudy | Sky::PartlyCloudyNight => {
            if sky == Sky::PartlyCloudyNight {
                draw(p, point(-0.18, -0.16), 0.75 * size, Sky::Moon);
            } else {
                sun(p, point(-0.18, -0.16), 0.62 * size);
            }
            cloud(p, point(0.10, 0.11), 0.76 * size);
        }
        Sky::Rain => {
            cloud(p, point(0., -0.10), 0.90 * size);
            for x in [-0.20, 0., 0.20] {
                rounded_line(
                    p,
                    point(x + 0.028, 0.20),
                    point(x - 0.028, 0.34),
                    size * 0.055,
                    BLUE,
                );
            }
        }
        Sky::Snow => {
            cloud(p, point(0., -0.10), 0.90 * size);
            for x in [-0.22, 0., 0.22] {
                let flake = point(x, if x == 0. { 0.33 } else { 0.25 });
                for axis in [Vec2::Y, vec2(0.866, 0.5), vec2(0.866, -0.5)] {
                    let arm = axis * (0.066 * size);
                    rounded_line(p, flake - arm, flake + arm, 0.028 * size, BLUE);
                }
            }
        }
    }
}

fn moon(p: &Painter, center: Pos2, size: f32) {
    // Leave the cutout transparent on the flip card and on both clock faces.
    let mut mesh = egui::Mesh::default();
    for i in 0..=32 {
        let (width, height) = (std::f32::consts::PI * i as f32 / 32.).sin_cos();
        let y = -0.33 * height;
        for x in [-0.33 * width, -0.07 * width * width] {
            let point = center + vec2(0.8 * x + 0.6 * y, 0.8 * y - 0.6 * x) * size;
            mesh.colored_vertex(point, ICE);
        }
        if i > 0 {
            let j = 2 * i;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    p.add(mesh);
}

fn sun(p: &Painter, center: Pos2, size: f32) {
    p.circle_filled(center, 0.226 * size, GOLD);
    for ray in 0..8 {
        let angle = ray as f32 * std::f32::consts::FRAC_PI_4;
        let direction = vec2(angle.cos(), angle.sin());
        rounded_line(
            p,
            center + direction * (0.31 * size),
            center + direction * (0.41 * size),
            0.061 * size,
            GOLD,
        );
    }
}

fn cloud(p: &Painter, center: Pos2, size: f32) {
    let point = |x, y| center + vec2(x, y) * size;
    p.rect_filled(
        Rect::from_min_max(point(-0.41, -0.067), point(0.41, 0.23)),
        0.148 * size,
        CLOUD,
    );
    p.circle_filled(point(0.22, -0.008), 0.19 * size, CLOUD);
    p.circle_filled(point(-0.08, -0.028), 0.26 * size, CLOUD);
}

fn rounded_line(p: &Painter, start: Pos2, end: Pos2, width: f32, color: Color32) {
    p.line_segment([start, end], Stroke::new(width, color));
    for point in [start, end] {
        p.circle_filled(point, width * 0.5, color);
    }
}
