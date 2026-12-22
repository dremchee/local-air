//! The on-screen keyboard: its layouts, shift, symbols and accents, and the
//! text field that its keys edit.
use super::*;
use air_ui::widget::field::{self, Field, Limit};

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
    pub(crate) field: Field,
    grabbed: Option<Grabbed>,
    // None selects the text keyboard. The number pad has an optional dot for IPv4.
    pub(crate) number_pad: Option<bool>,
    pub(crate) language: Layout,
    pub(super) primary: Layout,
    pub(crate) accents: bool,
    pub(crate) upper: bool,
    pub(crate) symbols: bool,
    pub(crate) reveal: bool,
}

/// The button that shows and hides a password.
const EYE: Area = Area::new(578., 133., 73., 73.);

/// What the finger went down on, other than a key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grabbed {
    Field,
    Eye,
}

impl Keyboard {
    pub(crate) fn text(&self) -> &str {
        self.field.text()
    }

    pub(crate) fn take(&mut self) -> String {
        self.field.take()
    }

    pub(crate) fn touching(&self) -> bool {
        self.grabbed.is_some()
    }

    /// Whether a finger went down on the field, or on the eye of a secret one.
    pub(crate) fn grab(&mut self, at: Point, secret: bool) -> bool {
        self.cancel();
        if at.inside(field::AREA) {
            self.field.press(at);
            self.grabbed = Some(Grabbed::Field);
        } else if secret && at.inside(EYE) {
            self.grabbed = Some(Grabbed::Eye);
        }
        self.touching()
    }

    /// Whether the selection changed, or `None` for a finger elsewhere.
    pub(crate) fn drag(&mut self, to: Point) -> Option<bool> {
        let grabbed = self.grabbed?;
        Some(grabbed == Grabbed::Field && self.field.drag(to))
    }

    /// Whether the finger that left was on the field or its eye.
    pub(crate) fn release(&mut self, at: Point, now: Duration, secret: bool) -> bool {
        match self.grabbed.take() {
            Some(Grabbed::Field) => {
                self.field.release(at, now, secret && !self.reveal);
            }
            Some(Grabbed::Eye) => self.reveal ^= at.inside(EYE),
            None => return false,
        }
        true
    }

    /// Forget the finger on the glass.
    pub(crate) fn cancel(&mut self) {
        self.pressed = None;
        self.grabbed = None;
        self.field.cancel();
    }

    pub(crate) fn preset(&mut self, text: &str, limit: impl Into<Limit>) {
        let limit = limit.into();
        self.field = Field::default();
        self.reveal = false;
        let mut text = text.chars().filter(|c| !c.is_control());
        while text.next().is_some_and(|c| self.field.insert(c, limit)) {}
    }

    pub(crate) fn configure(&mut self, locale: Locale, english: bool) {
        self.primary = Layout::for_locale(locale);
        self.language = if english { Layout::En } else { self.primary };
        self.accents = false;
        self.symbols = false;
        self.upper = false;
    }

    pub(crate) fn valid(&self, secret: bool) -> bool {
        if secret {
            crate::wifi_driver::valid_password(self.field.bytes())
        } else {
            crate::wifi_driver::valid_ssid(self.text())
        }
    }

    pub(crate) fn press(&mut self, key: KeyboardKey, limit: impl Into<Limit>) {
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
            KeyboardKey::Delete => self.field.delete(),
            KeyboardKey::Space => self.press(KeyboardKey::Char(' '), limit),
            KeyboardKey::Char(c) => self.upper &= !self.field.insert(c, limit),
            KeyboardKey::Submit => (),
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
