use crate::{color, geometry::Area, layout};
use egui::{pos2, Align2, FontId, Painter};

const CENTER_X: f32 = 665.;
const RADIUS: f32 = 20.;
const RING: f32 = 3.;

/// The round "i" button at the right of a page header that opens an
/// explanation of the page, as on the history and air quality forecast.
pub struct InfoButton;

impl InfoButton {
    pub fn paint(p: &Painter) {
        let center = pos2(CENTER_X, layout::HEADER / 2.);
        p.circle_filled(center, RADIUS, color::TEXT);
        p.circle_filled(center, RADIUS - RING, color::BACKGROUND);
        p.text(
            center,
            Align2::CENTER_CENTER,
            "i",
            FontId::proportional(28.),
            color::TEXT,
        );
    }

    /// The corner of the header that answers a tap.
    pub fn touch() -> Area {
        Area::new(600., 0., 120., layout::HEADER)
    }
}
