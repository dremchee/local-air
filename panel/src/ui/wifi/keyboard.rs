//! On-screen keyboard state: layouts, shift, symbols, accents and the secret text buffer.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyboardKey {
    Char(char),
    Shift,
    Symbols,
    Language,
    Accent,
    Space,
    Delete,
    Submit,
}

#[derive(Default)]
pub(crate) struct Keyboard {
    pub(crate) pressed: Option<KeyboardKey>,
    pub(super) text: Vec<u8>,
    // None selects the text keyboard. The number pad has an optional dot for IPv4.
    pub(crate) number_pad: Option<bool>,
    pub(crate) language: Layout,
    pub(super) primary: Layout,
    pub(crate) accents: bool,
    pub(crate) upper: bool,
    pub(crate) symbols: bool,
    pub(crate) reveal: bool,
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        self.text.fill(0);
    }
}

impl Keyboard {
    pub(crate) fn text(&self) -> &str {
        std::str::from_utf8(&self.text).unwrap_or_default()
    }

    pub(crate) fn take(&mut self) -> String {
        String::from_utf8(std::mem::take(&mut self.text)).unwrap_or_default()
    }

    pub(crate) fn preset(&mut self, text: &str, limit: usize) {
        self.text.fill(0);
        self.text.clear();
        self.reveal = false;
        for c in text.chars().filter(|c| !c.is_control()) {
            if self.text.len() + c.len_utf8() > limit {
                break;
            }
            self.press(KeyboardKey::Char(c), limit);
        }
    }

    pub(crate) fn configure(&mut self, locale: Locale, english: bool) {
        self.primary = Layout::for_locale(locale);
        self.language = if english { Layout::En } else { self.primary };
        self.accents = false;
        self.symbols = false;
        self.upper = false;
    }

    pub(crate) fn eye_rect() -> Rect {
        Rect::from_min_size(pos2(578., 133.), vec2(73., 73.))
    }

    pub(crate) fn valid(&self, secret: bool) -> bool {
        let n = self.text.len();
        if secret {
            (8..=63).contains(&n) || (n == 64 && self.text.iter().all(u8::is_ascii_hexdigit))
        } else {
            (1..=32).contains(&n)
        }
    }

    pub(crate) fn press(&mut self, key: KeyboardKey, limit: usize) {
        match key {
            KeyboardKey::Shift => self.upper = !self.upper,
            KeyboardKey::Symbols => {
                self.accents = false;
                self.symbols = !self.symbols;
            }
            KeyboardKey::Language => {
                if self.primary != Layout::En {
                    self.language = if self.language == Layout::En {
                        self.primary
                    } else {
                        Layout::En
                    };
                    self.upper = false;
                    self.symbols = false;
                    self.accents = false;
                }
            }
            KeyboardKey::Accent => {
                self.symbols = false;
                self.accents = !self.accents && self.language.has_accents();
            }
            KeyboardKey::Delete => {
                if let Some((i, _)) = self.text().char_indices().next_back() {
                    self.text[i..].fill(0);
                    self.text.truncate(i);
                }
            }
            KeyboardKey::Space => self.press(KeyboardKey::Char(' '), limit),
            KeyboardKey::Char(c) if !c.is_control() && self.text.len() + c.len_utf8() <= limit => {
                if self.text.is_empty() {
                    self.text.reserve_exact(limit)
                }
                self.text
                    .extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
            _ => {}
        }
    }

    pub(crate) fn hit(&self, start: Pos2, end: Pos2) -> Option<KeyboardKey> {
        let mut key = None;
        self.layout(|button, r| {
            if r.contains(start) && r.contains(end) {
                key = Some(button);
            }
        });
        key
    }

    // A small excursion into a gap can return to the same key. Once a
    // gesture becomes a drag, pass None until the next contact.
    pub(crate) fn preview(&mut self, contact: Option<(Pos2, Pos2)>) -> bool {
        let next = contact.and_then(|(start, end)| self.hit(start, end));
        std::mem::replace(&mut self.pressed, next) != next
    }

    /// The same key rectangles drive hit testing, pressed previews and painting.
    pub(crate) fn layout(&self, mut visit: impl FnMut(KeyboardKey, Rect)) {
        let mut add = |key, x, y, w| visit(key, Rect::from_min_size(pos2(x, y), vec2(w, 80.)));
        if let Some(dot) = self.number_pad {
            for i in 0..9 {
                let x = 30. + (i % 3) as f32 * 223.;
                let y = 274. + (i / 3) as f32 * 88.;
                add(KeyboardKey::Char(char::from(b'1' + i)), x, y, 214.);
            }
            if dot {
                add(KeyboardKey::Char('.'), 30., 538., 214.);
            }
            add(
                KeyboardKey::Char('0'),
                if dot { 253. } else { 30. },
                538.,
                if dot { 214. } else { 437. },
            );
            add(KeyboardKey::Delete, 476., 538., 214.);
            add(KeyboardKey::Submit, 30., 626., 660.);
            return;
        }
        crate::keyboard::keys(
            self.language,
            self.upper,
            self.symbols,
            self.accents,
            self.primary != Layout::En,
            visit,
        );
    }
}
