//! The digital face consists of independent hour and minute flaps.
//! Store their values, never copies of the displayed pixels. The two sides
//! use the same textures and font atlas as the stationary face.
use super::*;
use egui::{epaint::Vertex, Mesh};
use std::cell::OnceCell;

#[derive(Default)]
pub(super) struct Clock {
    textures: [OnceCell<TextureHandle>; 11],
    turns: [Turn; 2],
}

#[derive(Default)]
struct Turn {
    old: Option<u16>,
    new: u16,
    start: Option<Duration>,
}

impl Turn {
    fn update(&mut self, now: Duration, value: u16) {
        self.new = value;
        if self.old.is_none()
            || self.old == Some(value)
            || now.saturating_sub(*self.start.get_or_insert(now)) >= flip::PAGE_LIFETIME
        {
            self.old = Some(value);
            self.start = None;
        }
    }
}

impl Clock {
    pub(super) fn moving(&self) -> bool {
        self.turns.iter().any(|t| t.start.is_some())
    }

    pub(super) fn reset(&mut self) {
        self.turns = Default::default();
    }
}

impl Egui {
    pub(in crate::ui) fn update_gpu_saver(&mut self, app: &App) {
        let screen = &app.screen;
        if screen.clock_unavailable || !matches!(self.saver_motion.kind, Some(1 | 2)) {
            return;
        }
        let now = app.navigation.motion.now;
        let [hour, minute] = flip_values(self.saver_seconds(app), screen.prefs.clock.h24);
        let turns = &mut self.saver_motion.direct.turns;
        turns[0].update(now, hour);
        turns[1].update(now, minute);
    }

    fn clock_texture(&self, index: usize) -> &TextureHandle {
        self.saver_motion.direct.textures[index].get_or_init(|| {
            let image = self.digits.get(index).unwrap_or(&self.axis);
            let size = [image.w, image.data.len() / (4 * image.w)];
            let rgba = egui::ColorImage::from_rgba_unmultiplied(size, &image.data);
            self.ctx
                .load_texture("clock digit or axis", rgba, egui::TextureOptions::LINEAR)
        })
    }

    pub(in crate::ui) fn gpu_saver(&self, app: &App, p: &Painter, kind: u8) {
        if !matches!(kind, 1 | 2) {
            self.image(p, "clock_dial", 0., 0.);
            self.saver(app, p, kind);
            return;
        }
        let face = self.flip_face(app);
        self.flip_background(p, &face);
        self.flip_sensors(p, &face);
        self.saver(app, p, kind);
        if app.screen.clock_unavailable {
            return;
        }
        let turns = &self.saver_motion.direct.turns;
        for (i, card) in [Card::HOUR, Card::MINUTE].into_iter().enumerate() {
            let turn = &turns[i];

            let x = (card.x + card.width / 2) as f32;
            for (id, left, top) in digits(turn.new, x) {
                let tex = self.clock_texture(id);
                p.image(
                    tex.id(),
                    Rect::from_min_size(pos2(left, top), tex.size_vec2()),
                    UV,
                    WHITE,
                );
            }
            let (Some(start), Some(old)) = (turn.start, turn.old) else {
                continue;
            };
            let phase = app
                .navigation
                .motion
                .now
                .saturating_sub(start)
                .as_secs_f32()
                / flip::TURN_SECONDS;
            if phase >= 1. {
                continue;
            }
            // Before the hinge crosses 90°, the previous top folds down.
            // After that point, show the reverse face carrying the new bottom.
            let stationary = Surface::new(p, card, false, 0.);
            self.flap_face(&stationary, old);
            if phase != 0.5 {
                let front = phase < 0.5;
                let angle = phase.min(1. - phase) * std::f32::consts::PI;
                let leaf = Surface::new(p, card, front, angle);
                self.flap_face(&leaf, if front { old } else { turn.new });
            }
        }
    }

    fn flap_face(&self, surface: &Surface, value: u16) {
        let x = surface.center.x;
        surface.image(
            &self.icons["background_content"],
            Rect::from_center_size(surface.center, vec2(312., 302.)),
        );
        for (id, left, top) in digits(value, x) {
            let tex = self.clock_texture(id);
            surface.image(tex, Rect::from_min_size(pos2(left, top), tex.size_vec2()));
        }
    }
}

fn digits(value: u16, x: f32) -> [(usize, f32, f32); 3] {
    super::flip_glyphs(value, x as usize).map(|(id, l, t)| (id, l as f32, t as f32))
}

const UV: Rect = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));

struct Surface {
    painter: Painter,
    center: Pos2,
    half: Rect,
    depth: f32,
    cos: f32,
}

impl Surface {
    fn new(p: &Painter, card: Card, top: bool, angle: f32) -> Self {
        let center = pos2((card.x + card.width / 2) as f32, card.hinge as f32);
        let y = if top {
            card.hinge - card.half
        } else {
            card.hinge
        };
        let half = Rect::from_min_size(
            pos2(card.x as f32, y as f32),
            vec2(card.width as f32, card.half as f32),
        );
        let (sin, cos) = angle.sin_cos();
        let mut clip = half;
        if angle > 0. {
            if top {
                clip.max.y -= flip::SEAM_HALF as f32;
            } else {
                clip.min.y += flip::SEAM_HALF as f32;
            }
        }
        Self {
            painter: p.with_clip_rect(clip),
            center,
            half,
            depth: sin / flip::FOCAL_LENGTH,
            cos,
        }
    }

    fn project(&self, pos: Pos2) -> Pos2 {
        let mut offset = pos - self.center;
        let scale = 1. / (1. - offset.y.abs() * self.depth);
        offset.y *= self.cos;
        self.center + offset * scale
    }

    fn image(&self, tex: &TextureHandle, rect: Rect) {
        let mut mesh = Mesh::with_texture(tex.id());
        self.quad(&mut mesh, rect, UV);
        if !mesh.is_empty() {
            self.painter.add(mesh);
        }
    }

    fn quad(&self, mesh: &mut Mesh, src: Rect, uv: Rect) {
        let visible = src.intersect(self.half);
        if !visible.is_positive() {
            return;
        }
        // Subdivide along the depth axis to keep affine UV interpolation
        // close to the pinhole projection even on a tall moving leaf.
        let rows = if self.depth == 0. {
            1
        } else {
            (visible.height() / 4.).ceil() as u32
        };
        for i in 0..=rows {
            let y = visible.top() + visible.height() * i as f32 / rows as f32;
            for x in [visible.left(), visible.right()] {
                let point = pos2(x, y);
                let uv = uv.lerp_inside((point - src.min) / src.size());
                mesh.vertices.push(Vertex {
                    pos: self.project(point),
                    uv,
                    color: WHITE,
                });
            }
            if i > 0 {
                let n = mesh.vertices.len() as u32;
                mesh.add_triangle(n - 4, n - 3, n - 2);
                mesh.add_triangle(n - 2, n - 3, n - 1);
            }
        }
    }
}

#[cfg(test)]
mod tests;
