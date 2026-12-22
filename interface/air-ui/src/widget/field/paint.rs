use super::{Field, TEXT};
use crate::{color, geometry::rect, text};
use egui::{pos2, vec2, Align2, FontId, Painter, Rect};

/// The width of a masked character.
const DOT: f32 = 22.;

impl Field {
    /// Paint the text in the middle of the field, or scrolled to the caret
    /// when it does not fit. The caret shows only without a selection.
    pub fn paint(&self, p: &Painter, masked: bool, placeholder: &str, caret: bool) {
        let shown = rect(TEXT);
        let field = p.with_clip_rect(shown);
        let middle = 166.;
        let layout =
            |s: String| field.layout_no_wrap(s, FontId::proportional(text::LABEL), color::TEXT);
        let mut stops = self.stops.borrow_mut();
        stops.clear();
        let mut width = 0.;
        // Only measure individual glyphs. Masked input never enters the font cache.
        for (i, c) in self.text().char_indices() {
            stops.push((i, width));
            width += if masked {
                DOT
            } else {
                layout(c.to_string()).size().x + 1.
            };
        }
        stops.push((self.text().len(), width));
        let place = |index: usize| {
            let stop = stops.iter().find(|stop| stop.0 == index);
            stop.map_or(width, |stop| stop.1)
        };
        let caret_x = place(self.caret);
        let selection = self.selection();
        let selected = (place(selection.start), place(selection.end));
        let left = if self.text().is_empty() {
            field.text(
                pos2(360., middle - 1.),
                Align2::CENTER_CENTER,
                placeholder,
                FontId::proportional(text::LABEL),
                color::MUTED,
            );
            (360. - layout(placeholder.into()).size().x / 2. - 6.).max(162.)
        } else if width <= 392. {
            self.offset.set(0.);
            360. - width / 2.
        } else {
            // Keep a character of context on both sides when editing a long value.
            let offset = self
                .offset
                .get()
                .clamp(caret_x - 360., caret_x - 32.)
                .clamp(0., width - 392.);
            self.offset.set(offset);
            164. - offset
        };
        if !selection.is_empty() {
            let min = pos2((left + selected.0).round() - 1., 147.);
            let max = pos2((left + selected.1).round(), 185.);
            field.rect_filled(Rect::from_min_max(min, max), 4., color::SELECTION);
        }
        for (_, x) in stops.iter_mut() {
            *x += left;
        }
        for (c, &(_, x)) in self.text().chars().zip(stops.iter()) {
            if !(110.0..560.).contains(&x) {
                continue;
            }
            if masked {
                field.circle_filled(pos2(x + 11., middle), 6., color::TEXT);
            } else {
                let g = layout(c.to_string());
                field.galley(pos2(x, middle - g.size().y / 2.), g, color::TEXT);
            }
        }
        if caret && selection.is_empty() {
            let at = pos2((left + caret_x).round() - 1., 147.);
            field.rect_filled(Rect::from_min_size(at, vec2(3., 38.)), 1., color::ACCENT);
        }
    }
}
