use crate::{color, layout};
use egui::{pos2, vec2, Color32, Painter, Rect};

/// The shortest thumb, so that long lists such as cities stay legible.
const MIN_THUMB: f32 = 32.;
/// The opacity of the page indicator at full visibility, out of 255.
const PAGE_ALPHA: f32 = 90.;

/// A scroll position: how far the content moved and how far it can move.
#[derive(Clone, Copy, Debug)]
pub struct Scroll {
    pub offset: f32,
    pub limit: f32,
}

impl Scroll {
    /// Paint the thumb inside `track`. Content that does not scroll shows
    /// nothing.
    pub fn thumb(self, p: &Painter, track: Rect, color: Color32) {
        if self.limit <= 0. {
            return;
        }
        let h = track.height();
        let height = (h * h / (h + self.limit)).max(MIN_THUMB).min(h);
        let y = track.top() + (h - height) * (self.offset / self.limit).clamp(0., 1.);
        let rect = Rect::from_min_size(pos2(track.left(), y), vec2(track.width(), height));
        p.rect_filled(rect, track.width() / 2., color);
    }

    /// The persistent bar of a selection list within `bounds`.
    pub fn list_bar(self, p: &Painter, bounds: Rect) {
        let track = Rect::from_min_size(pos2(701., bounds.top()), vec2(5., bounds.height()));
        self.thumb(p, track, color::SCROLL_THUMB);
    }

    /// The page indicator at the right edge, from below the header to `end`.
    /// `opacity` lets it fade out after scrolling stops.
    pub fn page_bar(self, p: &Painter, end: f32, opacity: f32) {
        if opacity > 0. {
            let track = Rect::from_min_max(pos2(711., layout::HEADER), pos2(718., end));
            self.thumb(
                p,
                track,
                Color32::from_white_alpha((PAGE_ALPHA * opacity) as u8),
            );
        }
    }
}
