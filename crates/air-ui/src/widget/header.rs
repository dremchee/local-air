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

/// The header of a setup guide: a large title and a dot for each step with
/// the current one lit. After the first step the page draws a back chevron
/// at the left, and the title starts after it.
pub struct StepHeader<'a> {
    pub title: &'a str,
    /// The current step, from 1.
    pub step: usize,
    pub steps: usize,
}

impl StepHeader<'_> {
    const SIZE: f32 = 40.;
    /// Where the title starts after the back chevron.
    const AFTER_BACK: f32 = 120.;
    /// The first dot and the distance between dots.
    const DOTS: f32 = 612.;
    const PITCH: f32 = 32.;

    pub fn paint(&self, p: &Painter) {
        let x = if self.step == 1 {
            layout::MARGIN
        } else {
            Self::AFTER_BACK
        };
        let y = layout::HEADER / 2.;
        p.text(
            pos2(x, y),
            Align2::LEFT_CENTER,
            self.title,
            fit_font(p, self.title, Self::SIZE, Self::DOTS - 27. - x),
            color::TEXT,
        );
        for i in 1..=self.steps {
            let lit = self.step == i;
            p.circle_filled(
                pos2(Self::DOTS + (i - 1) as f32 * Self::PITCH, y),
                7.,
                if lit {
                    color::TEXT
                } else {
                    color::STEP_INACTIVE
                },
            );
        }
    }
}
