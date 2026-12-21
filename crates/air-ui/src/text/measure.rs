//! The height of wrapped text outside of painting. Taps need the same height
//! as the frame on the display, and the code that handles them has no fonts.
use super::Style;
use egui::{
    epaint::text::{Fonts, TextOptions},
    Align, Color32, Context, FontDefinitions,
};
use std::{fmt, sync::Arc};

type Height = dyn Fn(Style, &str, f32) -> f32 + Send + Sync;

/// Measures text with the fonts of the display. The program that owns the
/// fonts makes it and hands it to the application state.
#[derive(Clone)]
pub struct Measure(Arc<Height>);

impl Measure {
    /// Measure with the fonts of `ctx`, which were set from `definitions`.
    /// Before the first pass `ctx` has no fonts, so the text is measured with
    /// a copy that is dropped again.
    pub fn new(ctx: Context, definitions: FontDefinitions) -> Self {
        Self(Arc::new(move |style, text, width| {
            let color = Color32::WHITE;
            if ctx.cumulative_pass_nr() == 0 {
                let mut fonts = Fonts::new(TextOptions::default(), definitions.clone());
                let mut fonts = fonts.with_pixels_per_point(1.);
                let layout = &mut |job| fonts.layout_job(job);
                return style.paragraphs(text, width, color, Align::LEFT, layout).1;
            }
            ctx.fonts_mut(|fonts| {
                let layout = &mut |job| fonts.layout_job(job);
                style.paragraphs(text, width, color, Align::LEFT, layout).1
            })
        }))
    }

    /// The height of [`Style::layout`] for the same text and width.
    pub fn height(&self, style: Style, text: &str, width: f32) -> f32 {
        (self.0)(style, text, width)
    }
}

/// Without fonts: letters half as wide as high, for application state that
/// no display shows.
impl Default for Measure {
    fn default() -> Self {
        Self(Arc::new(|style, text, width| {
            let line = (width / (style.size / 2.)).max(1.) as usize;
            let lines = |s: &str| s.chars().count().div_ceil(line).max(1) as f32;
            let paragraphs = text.split("\n\n").filter(|s| !s.is_empty());
            paragraphs
                .map(|s| s.split('\n').map(lines).sum::<f32>() * style.leading)
                .reduce(|sum, height| sum + super::PARAGRAPH_GAP + height)
                .unwrap_or(0.)
        }))
    }
}

impl fmt::Debug for Measure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Measure")
    }
}
