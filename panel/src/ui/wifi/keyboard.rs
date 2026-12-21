//! On-screen keyboard state: layouts, shift, symbols, accents and the secret text buffer.
use super::*;
use crate::input::geometry::Area;
use std::cell::{Cell, RefCell};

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
    text: Vec<u8>,
    // UTF-8 byte boundary. Keep geometry, never a second copy of the input.
    pub(super) cursor: usize,
    pub(super) stops: RefCell<Vec<(usize, f32)>>,
    pub(super) offset: Cell<f32>,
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
        self.reset_cursor();
        String::from_utf8(std::mem::take(&mut self.text)).unwrap_or_default()
    }

    fn reset_cursor(&mut self) {
        self.cursor = 0;
        self.stops.get_mut().clear();
        self.offset.set(0.);
    }

    pub(crate) fn place_cursor(&mut self, start: Point, end: Point) -> bool {
        let field = Rect::from_min_max(pos2(150., 125.), pos2(570., 210.));
        if !start.inside(field) || !end.inside(field) {
            return false;
        }
        if let Some(&(index, _)) = self
            .stops
            .get_mut()
            .iter()
            .min_by(|a, b| (a.1 - end.x).abs().total_cmp(&(b.1 - end.x).abs()))
        {
            self.cursor = index;
        }
        true
    }

    pub(crate) fn preset(&mut self, text: &str, limit: usize) {
        self.text.fill(0);
        self.text.clear();
        self.reset_cursor();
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
                if let Some((i, _)) = self.text()[..self.cursor].char_indices().next_back() {
                    let len = self.text.len() - (self.cursor - i);
                    self.text.copy_within(self.cursor.., i);
                    self.text[len..].fill(0);
                    self.text.truncate(len);
                    self.cursor = i;
                    self.stops.get_mut().clear();
                }
            }
            KeyboardKey::Space => self.press(KeyboardKey::Char(' '), limit),
            KeyboardKey::Char(c) if !c.is_control() && self.text.len() + c.len_utf8() <= limit => {
                if self.text.is_empty() {
                    self.text.reserve_exact(limit)
                }
                let len = self.text.len();
                let next = self.cursor + c.len_utf8();
                self.text.resize(len + c.len_utf8(), 0);
                self.text.copy_within(self.cursor..len, next);
                c.encode_utf8(&mut self.text[self.cursor..next]);
                self.cursor = next;
                self.stops.get_mut().clear();
                self.upper = false;
            }
            _ => {}
        }
    }

    pub(crate) fn hit(&self, start: Point, end: Point) -> Option<KeyboardKey> {
        let mut key = None;
        self.layout(|button, r| {
            if start.inside(r) && end.inside(r) {
                key = Some(button);
            }
        });
        key
    }

    // A small excursion into a gap can return to the same key. Once a
    // gesture becomes a drag, pass None until the next contact.
    pub(crate) fn preview(&mut self, contact: Option<(Point, Point)>) -> bool {
        let next = contact.and_then(|(start, end)| self.hit(start, end));
        std::mem::replace(&mut self.pressed, next) != next
    }

    /// The same key rectangles drive hit testing, pressed previews and painting.
    pub(crate) fn layout(&self, mut visit: impl FnMut(KeyboardKey, Area)) {
        let mut add = |key, x, y, w| visit(key, Area::new(x, y, w, 80.));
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
