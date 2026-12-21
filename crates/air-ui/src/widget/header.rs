use crate::{color, icon::Icon, label::fit_font, layout, text};
use egui::{pos2, Align2, Painter, Rect};

/// Where a page title starts and how wide it may grow.
const TITLE_X: f32 = 130.;
const TITLE_WIDTH: f32 = 560.;
/// The title size of the history, legend and comfort pages.
const LARGE: f32 = 31.;

/// The fixed header of a page: the back chevron and a one-line title that
/// shrinks to fit its width.
pub struct Header<'a> {
    pub title: &'a str,
    /// None while the page cannot be left, such as during a recovery.
    pub back: Option<Icon>,
    /// The room for the title, which a page narrows for its own controls.
    pub width: f32,
    /// The slightly larger title of the chart pages.
    pub large: bool,
}

impl<'a> Header<'a> {
    pub fn new(title: &'a str, back: Icon) -> Self {
        Self {
            title,
            back: Some(back),
            width: TITLE_WIDTH,
            large: false,
        }
    }

    pub fn width(self, width: f32) -> Self {
        Self { width, ..self }
    }

    pub fn large(self) -> Self {
        Self {
            large: true,
            ..self
        }
    }

    /// Paints the header and returns the title's rectangle, so a page can
    /// set a subscript after it.
    pub fn paint(&self, p: &Painter) -> Rect {
        if let Some(back) = &self.back {
            back.paint(p, pos2(layout::MARGIN, layout::MARGIN));
        }
        let (size, y) = if self.large {
            (LARGE, layout::HEADER / 2.)
        } else {
            // The 1 px lift matches the stock firmware's baseline.
            (text::LABEL, layout::HEADER / 2. - 1.)
        };
        p.text(
            pos2(TITLE_X, y),
            Align2::LEFT_CENTER,
            self.title,
            fit_font(p, self.title, size, self.width),
            color::TEXT,
        )
    }
}
