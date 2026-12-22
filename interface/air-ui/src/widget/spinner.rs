use crate::icon::Icon;
use egui::{emath::Rot2, pos2, vec2, Mesh, Painter, Pos2, Rect};

/// A rotating progress icon. The caller turns the clock into `angle`.
#[derive(Clone, Copy, Debug)]
pub struct Spinner {
    pub icon: Icon,
    pub size: f32,
    pub angle: f32,
}

impl Spinner {
    pub fn paint(self, p: &Painter, center: Pos2) {
        let mut mesh = Mesh::with_texture(self.icon.texture);
        mesh.add_rect_with_uv(
            Rect::from_center_size(center, vec2(self.size, self.size)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            self.icon.tint,
        );
        mesh.rotate(Rot2::from_angle(self.angle), center);
        p.add(mesh);
    }

    /// The angle after `elapsed_ms` for one turn every `period_ms`.
    pub fn angle_at(elapsed_ms: u128, period_ms: u128) -> f32 {
        (elapsed_ms % period_ms) as f32 * std::f32::consts::TAU / period_ms as f32
    }
}
