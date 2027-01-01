//! The text field with the focus. A page shows at most one, so the page alone
//! decides it. Touches on the field and on the keys take the same path on
//! every page; a page itself only handles the submit key.
use super::{nav::Page, App};
use crate::{
    keyboard::Layout,
    location, mqtt_settings,
    touch::Pointer,
    wifi::{self, Keyboard, KeyboardKey},
};
use air_ui::geometry::Point;
use std::time::Duration;

#[derive(Clone, Copy)]
enum Owner {
    Wifi,
    City,
    Broker,
    Addon,
}

#[derive(Clone, Copy)]
pub(crate) struct Focus {
    owner: Owner,
    /// Hidden until the eye is tapped.
    pub secret: bool,
    limit: usize,
}

impl App {
    pub(crate) fn focus(&self) -> Option<Focus> {
        let (owner, secret, limit) = match self.navigation.page {
            Page::Wifi(wifi::View::Name) => (Owner::Wifi, false, 32),
            Page::Wifi(wifi::View::Password) => (Owner::Wifi, true, 64),
            Page::Location(location::View::Search) => (Owner::City, false, 64),
            Page::Broker(mqtt_settings::View::Input(field)) => {
                let secret = field == mqtt_settings::Field::Password;
                (Owner::Broker, secret, field.limit())
            }
            Page::AddonInput(_) | Page::AddonHomeInput => {
                let secret = matches!(
                    self.addons.open().field,
                    Some((.., air_addon::wire::Keys::Secret))
                );
                (Owner::Addon, secret, super::addon::MAX_TYPED)
            }
            _ => return None,
        };
        Some(Focus {
            owner,
            secret,
            limit,
        })
    }

    /// The text of the field and the keyboard under it.
    pub(crate) fn focused(&self, focus: Focus) -> &Keyboard {
        match focus.owner {
            Owner::Wifi => &self.connectivity.wifi.keyboard,
            Owner::City => &self.editors.location.search.keyboard,
            Owner::Broker => &self.connectivity.mqtt.broker.keyboard,
            Owner::Addon => &self.addons.open().keyboard,
        }
    }

    fn focused_mut(&mut self, focus: Focus) -> &mut Keyboard {
        match focus.owner {
            Owner::Wifi => &mut self.connectivity.wifi.keyboard,
            Owner::City => &mut self.editors.location.search.keyboard,
            Owner::Broker => &mut self.connectivity.mqtt.broker.keyboard,
            Owner::Addon => &mut self.addons.open_mut().keyboard,
        }
    }

    /// A touch that starts on the field or its eye stays with it until the
    /// finger leaves. `None` passes the event on to the page.
    pub(super) fn field_input(&mut self, event: Pointer, now: Duration) -> Option<bool> {
        let focus = self.focus()?;
        let keyboard = self.focused_mut(focus);
        match event {
            Pointer::Cancel => {
                keyboard.cancel();
                keyboard.reveal = false;
                None
            }
            Pointer::Down(at) => keyboard.grab(at, focus.secret).then_some(true),
            Pointer::Move(at) => keyboard.drag(at),
            Pointer::Up(at) => keyboard.release(at, now, focus.secret).then_some(true),
        }
    }

    /// A tap on the keyboard edits the field and lights the key. Returns the
    /// key; the page acts on `Submit`.
    pub(crate) fn type_key(&mut self, start: Point, end: Point) -> Option<KeyboardKey> {
        let focus = self.focus()?;
        let keyboard = self.focused_mut(focus);
        let key = keyboard.hit(start, end)?;
        if key != KeyboardKey::Submit {
            keyboard.press(key, focus.limit);
            let english = keyboard.language == Layout::En;
            if key == KeyboardKey::Language {
                self.editors.english_input = english;
            }
            self.navigation.motion.key_tapped(end);
        }
        Some(key)
    }
}

#[cfg(test)]
mod tests;
