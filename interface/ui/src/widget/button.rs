use crate::{color, label::fit_label, layout};
use egui::{Align2, Painter, Rect};

/// A text action. Its touch area is the rectangle it is painted in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Destructive,
}

impl Button {
    pub fn paint(self, p: &Painter, rect: Rect, text: &str, enabled: bool) {
        let fill = match (self, enabled) {
            (Self::Primary, true) => color::ACCENT,
            (Self::Destructive, true) => color::DANGER,
            _ => color::SURFACE,
        };
        p.rect_filled(rect, layout::RADIUS, fill);
        let inset = (rect.width() * 0.06).min(layout::INSET);
        fit_label(
            p,
            rect.center().x,
            rect.center().y,
            Align2::CENTER_CENTER,
            text,
            match (self, enabled) {
                (_, false) => color::MUTED,
                (Self::Primary, true) => color::ON_ACCENT,
                (Self::Destructive, true) => color::ON_DANGER,
                _ => color::TEXT,
            },
            rect.width() - inset * 2.,
        );
    }
}
