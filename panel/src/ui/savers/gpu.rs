//! The digital face consists of independent hour, minute and date flaps.
//! Store their values, never copies of the displayed pixels. The two sides
//! use the same textures and font atlas as the stationary face.
use super::*;
use egui::{epaint::Vertex, Mesh, TextureId};
use std::cell::OnceCell;

#[derive(Default)]
pub(super) struct Clock {
    textures: [OnceCell<TextureHandle>; 11],
    turns: [Turn; 3],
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
    pub(in crate::ui) fn update_gpu_saver(&mut self) {
        let screen = &self.app.screen;
        if screen.clock_unavailable || !matches!(self.saver_motion.kind, Some(1 | 2)) {
            return;
        }
        let now = self.app.navigation.motion.now;
        let [hour, minute] = flip_values(self.saver_seconds(), screen.prefs.clock.h24);
        let date = self.display_time();
        let turns = &mut self.saver_motion.direct.turns;
        turns[0].update(now, hour);
        turns[1].update(now, minute);
        if let Some(date) = date {
            let key =
                u16::from(date.weekday().number_days_from_monday()) * 32 + u16::from(date.day());
            turns[2].update(now, key);
        }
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

    pub(in crate::ui) fn gpu_saver(&self, p: &Painter, kind: u8) {
        if !matches!(kind, 1 | 2) {
            self.image(p, "clock_dial", 0., 0.);
            self.saver(p, kind);
            return;
        }
        let face = self.flip_face();
        self.flip_background(p, &face);
        self.flip_sensors(p, &face);
        self.saver(p, kind);
        if self.app.screen.clock_unavailable {
            return;
        }
        let turns = &self.saver_motion.direct.turns;
        for (i, card) in [Card::HOUR, Card::MINUTE, Card::DATE]
            .into_iter()
            .enumerate()
        {
            let turn = &turns[i];
            if i < 2 {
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
            }
            let (Some(start), Some(old)) = (turn.start, turn.old) else {
                continue;
            };
            let phase = self
                .app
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
            self.flap_face(&stationary, old, i == 2);
            if phase != 0.5 {
                let front = phase < 0.5;
                let angle = phase.min(1. - phase) * std::f32::consts::PI;
                let leaf = Surface::new(p, card, front, angle);
                self.flap_face(&leaf, if front { old } else { turn.new }, i == 2);
            }
        }
    }

    fn flap_face(&self, surface: &Surface, value: u16, calendar: bool) {
        let x = surface.center.x;
        if calendar {
            surface.image(
                &self.icons["small_background_content"],
                Rect::from_min_size(pos2(549., 34.), vec2(137., 137.)),
            );
            surface.image(
                &self.icons["small_axis"],
                Rect::from_min_size(pos2(549., 93.), vec2(137., 19.)),
            );
            if surface.top {
                let day = self
                    .app
                    .screen
                    .prefs
                    .locale
                    .weekday(usize::from(value / 32));
                surface.label(
                    day.into(),
                    pos2(x, 68.),
                    FontId::proportional(air_ui::text::LABEL),
                );
            } else {
                surface.label(
                    (value % 32).to_string(),
                    pos2(x, 136.),
                    FontId::new(48., din()),
                );
            }
        } else {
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
}

fn digits(value: u16, x: f32) -> [(usize, f32, f32); 3] {
    [
        (usize::from(value / 10), x - 104., 265.),
        (usize::from(value % 10), x + 10., 265.),
        (10, x - 157., 339.),
    ]
}

const UV: Rect = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));

struct Surface {
    painter: Painter,
    center: Pos2,
    half: Rect,
    top: bool,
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
                clip.max.y -= 2.;
            } else {
                clip.min.y += 2.;
            }
        }
        Self {
            painter: p.with_clip_rect(clip),
            center,
            half,
            top,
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

    fn label(&self, text: String, center: Pos2, font: FontId) {
        let label = self.painter.layout_no_wrap(text, font, WHITE);
        let origin = Align2::CENTER_CENTER
            .anchor_size(center, label.size())
            .min
            .round();
        let [w, h] = self.painter.fonts(|f| f.font_image_size());
        let mut mesh = Mesh::with_texture(TextureId::default());
        for row in &label.rows {
            // Plain glyphs are four-vertex rectangles in atlas texels.
            for glyph in row.visuals.mesh.vertices.as_chunks::<4>().0 {
                let pos = |n: usize| origin + row.pos.to_vec2() + glyph[n].pos.to_vec2();
                let uv = |n: usize| pos2(glyph[n].uv.x / w as f32, glyph[n].uv.y / h as f32);
                self.quad(
                    &mut mesh,
                    Rect::from_min_max(pos(0), pos(3)),
                    Rect::from_min_max(uv(0), uv(3)),
                );
            }
        }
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
