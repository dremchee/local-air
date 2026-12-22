//! Text styles of the LCD by role, in pixels, and paragraph layout.
use egui::{text::LayoutJob, Align, Color32, FontId, Galley, Painter, Pos2};
use std::sync::Arc;

/// A font size and the distance between baselines of wrapped lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub size: f32,
    pub leading: f32,
}

/// Paragraphs of descriptions and help.
pub const BODY: Style = Style {
    size: 28.,
    leading: 40.,
};
/// Supporting notes under the body text.
pub const NOTE: Style = Style {
    size: 24.,
    leading: 34.,
};
/// One-line titles, settings rows, menu tiles and buttons. Text that does
/// not fit shrinks from this size.
pub const LABEL: f32 = 30.;
/// The gap a blank line puts between paragraphs.
pub const PARAGRAPH_GAP: f32 = 20.;

/// The DIN typeface of readings, the clock and screensavers. The panel
/// registers it under this name.
pub fn digits() -> egui::FontFamily {
    egui::FontFamily::Name("din".into())
}

/// Wrapped paragraphs laid out for one width. A blank line separates
/// paragraphs with [`PARAGRAPH_GAP`]; a single newline is a hard break.
pub struct Block {
    paragraphs: Vec<Arc<Galley>>,
    /// From the top of the first line to the bottom of the last one.
    pub height: f32,
    color: Color32,
}

impl Style {
    pub fn layout(self, p: &Painter, text: &str, width: f32, color: Color32) -> Block {
        self.wrap(p, text, width, color, Align::LEFT)
    }

    pub fn centered(self, p: &Painter, text: &str, width: f32, color: Color32) -> Block {
        self.wrap(p, text, width, color, Align::Center)
    }

    fn wrap(self, p: &Painter, text: &str, width: f32, color: Color32, align: Align) -> Block {
        let (paragraphs, height) =
            self.paragraphs(text, width, color, align, &mut |job| p.layout_job(job));
        Block {
            paragraphs,
            height,
            color,
        }
    }

    /// The paragraphs of a block and its height. Painting and [`Measure`]
    /// both come here, so they agree on the height.
    fn paragraphs(
        self,
        text: &str,
        width: f32,
        color: Color32,
        align: Align,
        layout: &mut dyn FnMut(LayoutJob) -> Arc<Galley>,
    ) -> (Vec<Arc<Galley>>, f32) {
        let font = FontId::proportional(self.size);
        let mut height = 0.;
        let mut paragraphs = Vec::new();
        for paragraph in text.split("\n\n").filter(|s| !s.is_empty()) {
            let mut job = LayoutJob::simple(paragraph.into(), font.clone(), color, width);
            job.halign = align;
            job.sections[0].format.line_height = Some(self.leading);
            let galley = layout(job);
            if !paragraphs.is_empty() {
                height += PARAGRAPH_GAP;
            }
            height += galley.size().y.ceil();
            paragraphs.push(galley);
        }
        (paragraphs, height)
    }
}

impl Block {
    /// Paint the block from `at` and return its bottom, before any gap to
    /// the next element. Centered blocks take `at.x` as their middle.
    pub fn paint(self, p: &Painter, mut at: Pos2) -> f32 {
        let bottom = at.y + self.height;
        for g in self.paragraphs {
            let step = g.size().y.ceil() + PARAGRAPH_GAP;
            p.galley(at, g, self.color);
            at.y += step;
        }
        bottom
    }
}

mod measure;
pub use measure::Measure;

/// The baseline of the first line, from the top of the galley.
pub fn baseline(g: &Galley) -> f32 {
    g.rows
        .first()
        .and_then(|r| r.glyphs.first().map(|glyph| r.pos.y + glyph.pos.y))
        .unwrap_or(g.size().y)
}

/// Wrapped text in one block with the given horizontal alignment.
pub fn aligned(
    p: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    align: Align,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.into(), font, color, width);
    job.halign = align;
    p.layout_job(job)
}

/// The largest font, up to `size`, at which the text wraps into `height`
/// within `width` without breaking a word. Chinese text may break between
/// any glyphs.
pub fn fitting(p: &Painter, text: &str, size: f32, width: f32, height: f32) -> f32 {
    let mut size = if text.chars().any(|c| c >= '\u{2e80}') {
        size
    } else {
        text.split_whitespace().fold(size, |size, word| {
            crate::label::fit_font(p, word, size, width).size
        })
    };
    while size > 12.
        && aligned(
            p,
            text,
            FontId::proportional(size),
            Color32::WHITE,
            width,
            Align::LEFT,
        )
        .size()
        .y > height
    {
        size -= 1.;
    }
    size
}
