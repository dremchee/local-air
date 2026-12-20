//! Names and values in two columns, divided by lines, like the About page.
//! A value may wrap: its row then grows, and the name stays centered on it.
use crate::{color, label::fit_font, label::fit_label, layout, text};
use egui::{pos2, vec2, Align2, FontId, Painter, Rect};

/// The stock About page follows AboutPage.qml: a 600 px wide list with
/// 200 px names, a 5 px gap and a 30 px inset before the values.
const NAME_X: f32 = 60.;
const NAME_WIDTH: f32 = 200.;
const VALUE_X: f32 = 295.;
const VALUE_WIDTH: f32 = 365.;
const DIVIDER_WIDTH: f32 = 600.;
/// A one-line value is about this tall. Taller values grow the row.
const LINE: f32 = 35.;

pub struct Table<'a> {
    pub rows: &'a [(&'a str, &'a str)],
}

impl Table<'_> {
    /// Paint the rows from `top` down and return where the last one ends.
    pub fn paint(&self, p: &Painter, mut top: f32) -> f32 {
        for (i, &(name, value)) in self.rows.iter().enumerate() {
            // A wrapped value shrinks to fit its first line.
            let font = match value.split_once('\n') {
                Some((first, _)) => fit_font(p, first, text::LABEL, VALUE_WIDTH),
                None => FontId::proportional(text::LABEL),
            };
            let galley = p.layout(value.to_owned(), font, color::TEXT, VALUE_WIDTH);
            let height = layout::ROW + (galley.size().y.ceil() - LINE).max(0.);
            let center = top + height / 2.;
            fit_label(
                p,
                NAME_X,
                center,
                Align2::LEFT_CENTER,
                name,
                color::variant::MUTED_TRANSLUCENT,
                NAME_WIDTH,
            );
            p.galley(
                pos2(VALUE_X, center - 1. - galley.size().y / 2.),
                galley,
                color::TEXT,
            );
            top += height;
            if i + 1 < self.rows.len() {
                p.rect_filled(
                    Rect::from_min_size(pos2(NAME_X, top - 2.), vec2(DIVIDER_WIDTH, 2.)),
                    1.,
                    color::DIVIDER,
                );
            }
        }
        top
    }
}
