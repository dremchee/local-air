//! Shared paragraph metrics for the 720 px display. A blank line separates
//! paragraphs. A single newline remains a hard break within a paragraph.
use air_ui::text;
use egui::{text::LayoutJob, Align, Color32, FontId, Galley, Painter, Pos2};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(super) struct Style {
    size: f32,
    leading: f32,
}

pub(super) const BODY: Style = Style::from(text::BODY);
pub(super) const NOTE: Style = Style::from(text::NOTE);
pub(super) const GAP: f32 = text::PARAGRAPH_GAP;

pub(super) struct Block {
    paragraphs: Vec<Arc<Galley>>,
    pub(super) height: f32,
    color: Color32,
}

impl Style {
    const fn from(token: text::Style) -> Self {
        Self {
            size: token.size,
            leading: token.leading,
        }
    }

    pub(super) fn layout(self, p: &Painter, text: &str, width: f32, color: Color32) -> Block {
        self.wrap(p, text, width, color, Align::LEFT)
    }

    pub(super) fn centered(self, p: &Painter, text: &str, width: f32, color: Color32) -> Block {
        self.wrap(p, text, width, color, Align::Center)
    }

    fn wrap(self, p: &Painter, text: &str, width: f32, color: Color32, align: Align) -> Block {
        let font = FontId::proportional(self.size);
        let mut height = 0.;
        let mut paragraphs = Vec::new();
        for paragraph in text.split("\n\n").filter(|s| !s.is_empty()) {
            let mut job = LayoutJob::simple(paragraph.into(), font.clone(), color, width);
            job.halign = align;
            job.sections[0].format.line_height = Some(self.leading);
            let galley = p.layout_job(job);
            if !paragraphs.is_empty() {
                height += GAP;
            }
            height += galley.size().y.ceil();
            paragraphs.push(galley);
        }
        Block {
            paragraphs,
            height,
            color,
        }
    }
}

impl Block {
    /// Returns the bottom of the block, before any gap to the next element.
    pub(super) fn paint(self, p: &Painter, mut at: Pos2) -> f32 {
        let bottom = at.y + self.height;
        for g in self.paragraphs {
            let step = g.size().y.ceil() + GAP;
            p.galley(at, g, self.color);
            at.y += step;
        }
        bottom
    }
}

pub(super) fn baseline(g: &Galley) -> f32 {
    g.rows
        .first()
        .and_then(|r| r.glyphs.first().map(|glyph| r.pos.y + glyph.pos.y))
        .unwrap_or(g.size().y)
}
