//! Match the displayed place names, never the zone IDs. Some zone IDs
//! name a different city in the same time zone (e.g. Beijing → Shanghai).
use super::*;
use crate::{
    keyboard::Layout,
    wifi::{Keyboard, KeyboardKey},
};

#[derive(Default)]
pub(crate) struct Search {
    pub keyboard: Keyboard,
    pub empty: bool,
    pub online: Option<online::Lookup>,
}

// Fold the diacritics in the catalogue so English input can find Bogotá.
// Ignore separators to match both «Нью-Йорк» and «нью йорк».
pub(super) fn folded(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ё' => 'е',
            other => other,
        })
        .collect()
}

impl Search {
    pub fn valid(&self) -> bool {
        self.keyboard.text().chars().any(char::is_alphanumeric)
    }

    pub fn new(locale: Locale, english: bool) -> Self {
        let mut search = Self::default();
        search.keyboard.configure(locale, english);
        search
    }

    pub fn input(&mut self, key: KeyboardKey, english: &mut bool) {
        self.keyboard.press(key, 64);
        if key == KeyboardKey::Language {
            *english = self.keyboard.language == Layout::En;
        }
        if matches!(
            key,
            KeyboardKey::Char(_) | KeyboardKey::Delete | KeyboardKey::Space
        ) {
            self.empty = false;
        }
    }

    pub fn matches(&mut self, locale: Locale, order: &mut Vec<usize>) -> bool {
        let query = folded(self.keyboard.text());
        if query.is_empty() {
            return false;
        }
        order.clear();
        // Keep English as a fallback for every locale, including the two
        // Chinese interfaces, where the on-screen keyboard is Latin.
        order.extend(catalogue().filter(|&i| {
            let key = ZONES[i].1;
            folded(locale.text(key)).contains(&query)
                || (locale != Locale::En && folded(Locale::En.text(key)).contains(&query))
        }));
        self.empty = order.is_empty();
        !self.empty
    }
}

#[cfg(test)]
mod tests;
