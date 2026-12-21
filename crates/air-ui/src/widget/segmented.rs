use crate::{
    color,
    geometry::{Area, Point},
    label::fit_font,
    layout, text,
    widget::chart::Pixel,
};
use egui::{pos2, vec2, Align2, FontId, Painter, Pos2, Rect};

/// The gap between the tile and the selection that slides inside it.
const PAD: f32 = 6.;

/// Two mutually exclusive choices on one tile, such as a day or a month of
/// history. The selection slides between them: `progress` runs from 0 on
/// the left choice to 1 on the right one.
pub struct Segmented<'a> {
    pub bounds: Rect,
    pub labels: [&'a str; 2],
}

impl Segmented<'_> {
    fn track(&self) -> Rect {
        self.bounds.shrink(PAD)
    }

    fn half(&self) -> f32 {
        self.track().width() * 0.5
    }

    /// The selection at `progress`, on whole pixels.
    pub fn selection(&self, progress: f32) -> Rect {
        let track = self.track();
        Rect::from_min_size(
            pos2(track.left() + (self.half() * progress).round(), track.top()),
            vec2(self.half(), track.height()),
        )
    }

    /// The choice a touch from `start` to `end` picks: true for the right
    /// one. Both ends must be on the tile and on the same half.
    pub fn pick(bounds: Area, start: impl Into<Point>, end: impl Into<Point>) -> Option<bool> {
        let (start, end) = (start.into(), end.into());
        let right = |p: Point| p.x >= bounds.center().x;
        (bounds.contains(start) && bounds.contains(end) && right(start) == right(end))
            .then(|| right(end))
    }

    fn font(&self, p: &Painter) -> FontId {
        let width = self.half() - 32.;
        let size = self.labels.iter().fold(text::LABEL, |size, label| {
            size.min(fit_font(p, label, text::LABEL, width).size)
        });
        FontId::proportional(size)
    }

    fn center(&self, i: usize) -> Pos2 {
        let track = self.track();
        pos2(
            track.left() + (i as f32 + 0.5) * self.half(),
            track.center().y - 1.,
        )
    }

    /// Paints the tile with the selection at `progress`. Each label is
    /// muted outside the selection and dark inside it, even mid-way.
    pub fn paint(&self, p: &Painter, progress: f32) {
        let track = self.track();
        let selected = self.selection(progress);
        p.rect_filled(self.bounds, layout::RADIUS, color::SURFACE);
        p.rect_filled(selected, layout::RADIUS - PAD, color::ACCENT);
        let font = self.font(p);
        for (i, label) in self.labels.into_iter().enumerate() {
            let center = self.center(i);
            let mut off = track;
            if i == 0 {
                off.max.x = selected.left();
            } else {
                off.min.x = selected.right();
            }
            p.with_clip_rect(off).text(
                center,
                Align2::CENTER_CENTER,
                label,
                font.clone(),
                color::variant::MUTED_SEGMENT,
            );
            p.with_clip_rect(selected).text(
                center,
                Align2::CENTER_CENTER,
                label,
                font.clone(),
                color::ON_ACCENT,
            );
        }
    }

    /// One of the two looks a moving selection is composed from: the bare
    /// tile with muted labels, or the selection over the whole track.
    pub fn paint_look(&self, p: &Painter, on: bool) {
        p.rect_filled(self.bounds, layout::RADIUS, color::SURFACE);
        if on {
            p.rect_filled(self.track(), layout::RADIUS - PAD, color::ACCENT);
        }
        let font = self.font(p);
        for (i, label) in self.labels.into_iter().enumerate() {
            p.text(
                self.center(i),
                Align2::CENTER_CENTER,
                label,
                font.clone(),
                if on {
                    color::ON_ACCENT
                } else {
                    color::variant::MUTED_SEGMENT
                },
            );
        }
    }

    /// Composes the selection at `progress` from the two looks. `area`,
    /// `off` and `on` are the rows of the tile, `SIDE` pixels wide, starting
    /// at the tile's top. Rounded ends narrow the selection near its top and
    /// bottom, and its edges are antialiased by the covered share of a pixel.
    pub fn compose<const SIDE: usize>(
        &self,
        area: &mut [Pixel],
        off: &[Pixel],
        on: &[Pixel],
        progress: f32,
    ) {
        area.copy_from_slice(off);
        let top = self.bounds.top() as usize;
        let track = self.track();
        let width = self.half();
        let left = track.left() + (width * progress).round();
        let radius = layout::RADIUS - PAD;
        for y in track.top() as usize..track.bottom() as usize {
            let cy = y as f32 + 0.5;
            let d = (track.top() + radius - cy).max(cy - (track.bottom() - radius));
            let inset = if d > 0. {
                radius - (radius * radius - d * d).max(0.).sqrt()
            } else {
                0.
            };
            let (a, b) = (left + inset, left + width - inset);
            let row = (y - top) * SIDE;
            let (dst, off, on) = (
                &mut area[row..row + SIDE],
                &off[row..row + SIDE],
                &on[row..row + SIDE],
            );
            let (inner_a, inner_b) = (a.ceil() as usize, b.floor() as usize);
            if inner_a < inner_b {
                dst[inner_a..inner_b].copy_from_slice(&on[inner_a..inner_b]);
            }
            for x in a.floor() as usize..(b.ceil() as usize).min(SIDE) {
                if (inner_a..inner_b).contains(&x) {
                    continue;
                }
                let cover = ((x as f32 + 1.).min(b) - (x as f32).max(a)).clamp(0., 1.);
                for k in 0..4 {
                    let mix = f32::from(off[x][k]) * (1. - cover) + f32::from(on[x][k]) * cover;
                    dst[x][k] = mix.round() as u8;
                }
            }
        }
    }
}
