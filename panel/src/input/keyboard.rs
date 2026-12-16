use crate::locale::Locale;
use egui::{pos2, vec2, Rect};

use crate::wifi::KeyboardKey;

#[derive(Clone, Copy, Eq, PartialEq, Debug, Default)]
pub enum Layout {
    #[default]
    En,
    Ru,
    De,
    Fr,
    Es,
    It,
    Pt,
}

impl Layout {
    pub const ALL: [Self; 7] = [
        Self::En,
        Self::Ru,
        Self::De,
        Self::Fr,
        Self::Es,
        Self::It,
        Self::Pt,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::Ru => "RU",
            Self::De => "DE",
            Self::Fr => "FR",
            Self::Es => "ES",
            Self::It => "IT",
            Self::Pt => "PT",
        }
    }

    pub fn has_accents(self) -> bool {
        self.accent_rows().is_some()
    }

    fn letter_rows(self) -> [&'static str; 3] {
        match self {
            Self::Ru => ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"],
            Self::De => ["qwertzuiop", "asdfghjkl", "yxcvbnm"],
            Self::Fr => ["azertyuiop", "qsdfghjklm", "wxcvbn"],
            Self::En | Self::Es | Self::It | Self::Pt => ["qwertyuiop", "asdfghjkl", "zxcvbnm"],
        }
    }

    fn accent_rows(self) -> Option<[&'static str; 3]> {
        // Keep punctuation between Shift and Delete accessible on the accent page.
        let (first, second) = match self {
            Self::En | Self::Ru => return None,
            Self::De => ("äöüß", "()+/:;"),
            Self::Fr => ("àâæçéèêë", "îïôœùûüÿ"),
            Self::Es => ("áéíóúüñ¡¿", "()+/:;"),
            Self::It => ("àèéìí", "îòóùú"),
            Self::Pt => ("áàâãçéêí", "óôõúü"),
        };
        Some([first, second, "@_-.?!,"])
    }
    pub fn for_locale(locale: Locale) -> Self {
        match locale {
            Locale::Ru => Layout::Ru,
            Locale::En | Locale::ZhHans | Locale::ZhHant => Layout::En,
            Locale::Fr => Layout::Fr,
            Locale::De => Layout::De,
            Locale::Es => Layout::Es,
            Locale::Pt => Layout::Pt,
            Locale::It => Layout::It,
        }
    }
}

const SCREEN: f32 = 720.;
const MARGIN: f32 = 14.;
const GAP: f32 = 8.;
const KEY_WIDTH: f32 = 62.;
const KEY_HEIGHT: f32 = 80.;
const FIRST_ROW: f32 = 274.;
const CONTROL_WIDTH: f32 = 97.;
const SUBMIT_WIDTH: f32 = 134.;

fn upper_char(c: char) -> char {
    match c {
        // The panel font lacks capital sharp S. Never turn ß into a single S.
        'ß' => 'ß',
        _ => c.to_uppercase().next().unwrap_or(c),
    }
}

/// Visits the text keyboard rectangles shared by painting and hit testing.
pub(crate) fn keys(
    layout: Layout,
    upper: bool,
    symbols: bool,
    accents: bool,
    multilingual: bool,
    mut visit: impl FnMut(KeyboardKey, Rect),
) {
    let mut add = |key, x, y, width| {
        visit(
            key,
            Rect::from_min_size(pos2(x, y), vec2(width, KEY_HEIGHT)),
        );
    };

    let right = SCREEN - MARGIN;
    let rows = if symbols {
        ["~@#$%^&_", "`|\\/*+-=", "()[]{}<>'", "\":;?!,."]
    } else {
        let [first, second, third] = layout
            .accent_rows()
            .filter(|_| accents)
            .unwrap_or_else(|| layout.letter_rows());
        let digits = if layout == Layout::Ru {
            "ё1234567890"
        } else {
            "1234567890"
        };
        [digits, first, second, third]
    };

    let span = right - MARGIN + GAP;
    for (row_index, row) in rows.into_iter().enumerate() {
        let y = FIRST_ROW + row_index as f32 * (KEY_HEIGHT + GAP);
        let count = row.chars().count() as f32;
        let last = row_index == 3;
        let shift = last && !symbols;
        // Reserve room for both controls on dense layouts. Keep the letters
        // centered and give any spare pixels to the controls, including hit areas.
        let reserve = if shift {
            2. * (70. + GAP)
        } else if last {
            CONTROL_WIDTH + GAP
        } else {
            0.
        };
        let available = span - reserve;
        let stretch = symbols || (accents && !last);
        let step = if stretch {
            available / count
        } else {
            (KEY_WIDTH + GAP).min((available / count).floor())
        };
        let mut x = if stretch {
            MARGIN
        } else {
            MARGIN + ((span - count * step) / 2.).floor()
        };
        if shift {
            add(KeyboardKey::Shift, MARGIN, y, x - MARGIN - GAP);
        }
        let start = x;
        for (i, c) in row.chars().enumerate() {
            let next = (start + (i + 1) as f32 * step).round();
            let c = if upper { upper_char(c) } else { c };
            add(KeyboardKey::Char(c), x, y, next - x - GAP);
            x = next;
        }
        if last {
            add(KeyboardKey::Delete, x, y, right - x);
        }
    }

    let y = FIRST_ROW + 4. * (KEY_HEIGHT + GAP);
    let submit = right - SUBMIT_WIDTH;
    let mut left = MARGIN + CONTROL_WIDTH + GAP;
    let mut end = submit - GAP;
    add(KeyboardKey::Symbols, MARGIN, y, CONTROL_WIDTH);
    if multilingual {
        add(KeyboardKey::Language, left, y, CONTROL_WIDTH);
        left += CONTROL_WIDTH + GAP;
    }
    if layout.has_accents() {
        end -= CONTROL_WIDTH + GAP;
        add(KeyboardKey::Accent, end + GAP, y, CONTROL_WIDTH);
    }
    add(KeyboardKey::Space, left, y, end - left);
    add(KeyboardKey::Submit, submit, y, SUBMIT_WIDTH);
}

#[cfg(test)]
mod tests;
