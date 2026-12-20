//! An image the panel loaded, passed to components by value.
use egui::{pos2, Color32, Painter, Pos2, Rect, TextureId, Vec2};

#[derive(Clone, Copy, Debug)]
pub struct Icon {
    pub texture: TextureId,
    pub size: Vec2,
    pub tint: Color32,
}

impl Icon {
    /// Paint the icon with its top left corner at `at`.
    pub fn paint(self, p: &Painter, at: Pos2) {
        p.image(
            self.texture,
            Rect::from_min_size(at, self.size),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            self.tint,
        );
    }
}
