use crate::{color, text};
use egui::{pos2, vec2, Align, Align2, FontId, Painter, Rect, Shape, Stroke};

const GAP: f32 = 6.;
const HEIGHT: f32 = 10.;
/// The band labels share one size between these, on up to three lines.
const LABEL: f32 = 24.;
const LABEL_MIN: f32 = 18.;
const LABEL_HEIGHT: f32 = 66.;
const LIMIT: f32 = 26.;
const MARKER: f32 = 8.;

/// One band of a scale: its color, its name and the value where it ends,
/// already formatted. The last band has no end.
pub struct Band<'a> {
    pub color: egui::Color32,
    pub name: &'a str,
    pub limit: Option<String>,
}

/// Air quality bands side by side as thin rounded segments, with names
/// above them, the limits at their joints and a marker at a value.
pub struct Scale<'a> {
    pub left: f32,
    pub right: f32,
    /// The top of the segments.
    pub y: f32,
    pub bands: &'a [Band<'a>],
    /// Where the value sits, as a fraction of the whole scale.
    pub marker: Option<f32>,
}

impl Scale<'_> {
    pub fn paint(&self, p: &Painter) {
        let n = self.bands.len() as f32;
        let width = (self.right - self.left - GAP * (n - 1.)) / n;
        let wrap = width + GAP - 4.;
        let fit = |b: &Band| text::fitting(p, b.name, LABEL, wrap, LABEL_HEIGHT);
        // One size for the row; a long word may still shrink its own label.
        let row = self
            .bands
            .iter()
            .map(fit)
            .fold(LABEL, f32::min)
            .max(LABEL_MIN);
        for (i, band) in self.bands.iter().enumerate() {
            let x = self.left + i as f32 * (width + GAP);
            p.rect_filled(
                Rect::from_min_size(pos2(x, self.y), vec2(width, HEIGHT)),
                HEIGHT / 2.,
                band.color,
            );
            let font = FontId::proportional(row.min(fit(band)));
            let g = text::aligned(p, band.name, font, color::TEXT, wrap, Align::Center);
            debug_assert!(g.size().y <= LABEL_HEIGHT, "{} does not fit", band.name);
            let center = x + width * 0.5;
            p.galley(
                pos2(center - g.rect.center().x, self.y - 58. - g.rect.center().y),
                g,
                color::TEXT,
            );
            if let Some(limit) = &band.limit {
                p.text(
                    pos2(x + width + GAP * 0.5, self.y + 36.),
                    Align2::CENTER_CENTER,
                    limit,
                    FontId::proportional(LIMIT),
                    color::TEXT,
                );
            }
        }
        if let Some(fraction) = self.marker {
            // Each limit is inclusive. At the joint, keep the pointer on
            // the preceding segment instead of jumping across the gap.
            let i = ((fraction * n).ceil() as usize)
                .saturating_sub(1)
                .min(self.bands.len() - 1);
            let x = self.left + i as f32 * (width + GAP) + (fraction * n - i as f32) * width;
            // Whole pixels keep a sub-unit correction from moving the marker.
            let x = x.clamp(self.left + MARKER, self.right - MARKER).round();
            p.add(Shape::convex_polygon(
                vec![
                    pos2(x - MARKER, self.y - 20.),
                    pos2(x + MARKER, self.y - 20.),
                    pos2(x, self.y - 7.),
                ],
                color::TEXT,
                Stroke::NONE,
            ));
        }
    }
}
