//! Settings rows. Each one takes the row rectangle from the settings list.
use super::Switch;
use crate::{color, icon::Icon, label::fit_label, layout, text};
use egui::{pos2, Align2, FontId, Painter, Rect};

/// The widest a detail on the right may grow before it shrinks.
const PLAIN_DETAIL: f32 = 300.;
const OPTION_DETAIL: f32 = 340.;

/// A name on the left and a switch on the right, without a background.
pub struct SwitchRow<'a> {
    pub name: &'a str,
    pub switch: Switch,
    /// A row that cannot be changed now is drawn faded.
    pub available: bool,
}

impl SwitchRow<'_> {
    pub fn paint(&self, p: &Painter, row: Rect) {
        let y = row.center().y;
        let x = Switch::left_in(row);
        let left = row.left() + layout::INSET;
        fit_label(
            p,
            left,
            y,
            Align2::LEFT_CENTER,
            self.name,
            color::TEXT,
            x - left - layout::GAP,
        );
        let mut layer = p.clone();
        if !self.available {
            layer.multiply_opacity(0.35);
        }
        self.switch.paint(&layer, x, y);
    }
}

/// A name on the left and a muted value on the right, without a background.
pub struct PlainRow<'a> {
    pub name: &'a str,
    pub detail: &'a str,
}

impl PlainRow<'_> {
    pub fn paint(&self, p: &Painter, row: Rect) {
        let y = row.center().y;
        let width = detail_width(p, self.detail, PLAIN_DETAIL);
        fit_label(
            p,
            row.left() + layout::INSET,
            y,
            Align2::LEFT_CENTER,
            self.name,
            color::TEXT,
            row.width() - 2. * layout::INSET - width - layout::GAP,
        );
        fit_label(
            p,
            row.right() - layout::INSET,
            y,
            Align2::RIGHT_CENTER,
            self.detail,
            color::MUTED,
            PLAIN_DETAIL,
        );
    }
}

/// What an option row shows at its right edge.
#[derive(Clone, Copy, Debug)]
pub enum Trailing {
    None,
    /// The selected choice in a list.
    Check(Icon),
    /// A row that opens another page.
    Enter(Icon),
}

/// A choice or a link on a raised tile: a name, an optional muted value and
/// a mark at the end.
pub struct OptionRow<'a> {
    pub name: &'a str,
    pub detail: &'a str,
    pub trailing: Trailing,
}

impl OptionRow<'_> {
    pub fn paint(&self, p: &Painter, row: Rect) {
        p.rect_filled(row, layout::RADIUS, color::SURFACE);
        let detail_width = if self.detail.is_empty() {
            0.
        } else {
            detail_width(p, self.detail, OPTION_DETAIL)
        };
        let y = row.center().y;
        let left = row.left() + layout::INSET;
        // Leave room for the mark: 75 px from the right edge to the text.
        let right = row.right() - 75.;
        fit_label(
            p,
            left,
            y,
            Align2::LEFT_CENTER,
            self.name,
            color::TEXT,
            right - left - layout::GAP - detail_width,
        );
        if !self.detail.is_empty() {
            fit_label(
                p,
                right,
                y,
                Align2::RIGHT_CENTER,
                self.detail,
                color::MUTED,
                OPTION_DETAIL,
            );
        }
        match self.trailing {
            Trailing::None => {}
            Trailing::Check(icon) => icon.paint(p, pos2(row.right() - 62., row.top() + 29.)),
            Trailing::Enter(icon) => icon.paint(p, pos2(row.right() - 45., row.top() + 27.)),
        }
    }
}

fn detail_width(p: &Painter, detail: &str, limit: f32) -> f32 {
    p.layout_no_wrap(
        detail.to_owned(),
        FontId::proportional(text::LABEL),
        color::MUTED,
    )
    .size()
    .x
    .min(limit)
}

/// A name and its value on a raised tile, with nothing to open, such as the
/// address of a Wi-Fi network. A dimmed row is an option the device cannot
/// use: its name is muted too.
pub struct InfoRow<'a> {
    pub name: &'a str,
    pub value: &'a str,
    pub dimmed: bool,
}

/// The widest value of an info row.
const INFO_VALUE: f32 = 360.;

impl InfoRow<'_> {
    pub fn paint(&self, p: &Painter, row: Rect) {
        p.rect_filled(row, layout::RADIUS, color::SURFACE);
        // Lay the name out before the value: glyphs enter the font atlas in
        // the order the stock pages drew them, so the pixels stay the same.
        detail_width(p, self.name, f32::INFINITY);
        let value_width = detail_width(p, self.value, INFO_VALUE);
        let y = row.center().y;
        let name = if self.dimmed {
            color::MUTED
        } else {
            color::TEXT
        };
        fit_label(
            p,
            row.left() + layout::INSET,
            y,
            Align2::LEFT_CENTER,
            self.name,
            name,
            row.width() - 3. * layout::INSET - value_width,
        );
        fit_label(
            p,
            row.right() - layout::INSET,
            y,
            Align2::RIGHT_CENTER,
            self.value,
            color::MUTED,
            INFO_VALUE,
        );
    }
}

/// One choice in a long list, such as a time zone, with a value on the
/// right. The chosen row is filled with the accent color instead of marked.
pub struct PickRow<'a> {
    pub name: &'a str,
    pub detail: &'a str,
    pub picked: bool,
}

impl PickRow<'_> {
    pub fn paint(&self, p: &Painter, row: Rect) {
        let (fill, ink) = if self.picked {
            (color::ACCENT, color::ON_ACCENT)
        } else {
            (color::SURFACE, color::TEXT)
        };
        p.rect_filled(row, layout::RADIUS, fill);
        let detail_width = p
            .layout_no_wrap(
                self.detail.to_owned(),
                FontId::proportional(text::LABEL),
                ink,
            )
            .size()
            .x;
        let y = row.center().y;
        fit_label(
            p,
            row.left() + layout::INSET,
            y,
            Align2::LEFT_CENTER,
            self.name,
            ink,
            row.width() - 3. * layout::INSET - detail_width,
        );
        // The value keeps its size.
        fit_label(
            p,
            row.right() - layout::INSET,
            y,
            Align2::RIGHT_CENTER,
            self.detail,
            ink,
            f32::INFINITY,
        );
    }
}
