use crate::{color, icon::Icon, label::fit_label, layout};
use egui::{pos2, Align2, Painter};

/// Where a page title starts and how wide it may grow.
const TITLE_X: f32 = 130.;
const TITLE_WIDTH: f32 = 560.;

/// The fixed header of a page: the back chevron and a one-line title.
pub struct Header<'a> {
    pub title: &'a str,
    pub back: Icon,
}

impl Header<'_> {
    pub fn paint(&self, p: &Painter) {
        self.back.paint(p, pos2(layout::MARGIN, layout::MARGIN));
        fit_label(
            p,
            TITLE_X,
            layout::HEADER / 2.,
            Align2::LEFT_CENTER,
            self.title,
            color::TEXT,
            TITLE_WIDTH,
        );
    }
}
