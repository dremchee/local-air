//! Changes stay in the editor until the check mark is pressed. A change to
//! an enabled publisher also requires a separate confirmation of the endpoint.
use crate::settings;
use crate::{
    locale::{Key, Locale},
    nav::{Navigation, Page},
    screen::Mode,
    system::Power,
    wifi::{Keyboard, KeyboardKey},
};
use air_ui::widget::{
    list::{Item, Line, List},
    Button,
};
use egui::{pos2, vec2, Pos2, Rect};
use mqtt_profile::{Format, Profile};
use std::{net::Ipv4Addr, path::Path};

/// What a tap on a line of the broker pages does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Enable,
    Open(Field),
    Page(View),
    Format(Format),
    Discovery,
    ClearAuth,
}

/// The lines of the main, format and sign-in pages, or `None` for others.
pub(crate) fn lines(view: View, config: &Profile, locale: Locale) -> Option<List<'static, Action>> {
    let text = |key| locale.text(key);
    let link = |name: Key, value: &str, action| {
        Item::new(
            Line::Link {
                name: text(name),
                value: value.into(),
            },
            action,
        )
    };
    let switch = |name, on, action| {
        Item::new(
            Line::Switch {
                name,
                on,
                available: true,
            },
            action,
        )
    };
    let items = match view {
        View::Main => {
            let auth = text(if !config.valid_auth() {
                Key::MqttInvalidAuth
            } else if config.username.is_empty() {
                Key::MqttAnonymous
            } else {
                Key::MqttEnabled
            });
            let format = match config.format {
                Format::LocalAir if config.discovery => format!("{} + HA", text(Key::MqttLocal)),
                Format::LocalAir => text(Key::MqttLocal).into(),
                Format::Qingping => "Qingping".into(),
            };
            vec![
                switch("MQTT", config.enabled, Action::Enable),
                link(
                    Key::MqttBroker,
                    &config.host.to_string(),
                    Action::Open(Field::Host),
                ),
                link(
                    Key::MqttPort,
                    &config.port.to_string(),
                    Action::Open(Field::Port),
                ),
                link(Key::MqttSuffix, &config.suffix, Action::Open(Field::Suffix)),
                link(Key::MqttAuth, auth, Action::Page(View::Auth)),
                link(Key::MqttFormat, &format, Action::Page(View::Format)),
            ]
        }
        View::Format => {
            let native = config.format == Format::LocalAir;
            let choice = |name: &str, chosen, format| {
                Item::new(
                    Line::Choice {
                        name: name.into(),
                        detail: "",
                        chosen,
                    },
                    Action::Format(format),
                )
            };
            let mut items = vec![
                choice(text(Key::MqttLocal), native, Format::LocalAir),
                choice("Qingping", !native, Format::Qingping),
            ];
            if native {
                items.push(switch(
                    "Home Assistant Discovery",
                    config.discovery,
                    Action::Discovery,
                ));
            }
            items
        }
        View::Auth => {
            let name = &config.username;
            let visible = if name.chars().count() > 16 {
                format!("{}…", name.chars().take(15).collect::<String>())
            } else {
                name.clone()
            };
            let password = if config.password.is_empty() {
                ""
            } else {
                "••••••••"
            };
            vec![
                link(Key::MqttUsername, &visible, Action::Open(Field::Username)),
                link(Key::Password, password, Action::Open(Field::Password)),
                Item::new(
                    Line::Button {
                        text: text(Key::MqttClearAuth),
                        kind: Button::Secondary,
                        enabled: true,
                    },
                    Action::ClearAuth,
                ),
            ]
        }
        _ => return None,
    };
    Some(List::new(settings::LIST_ROWS, items))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum View {
    Main,
    Format,
    Auth,
    Input(Field),
    Confirm,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Host,
    Port,
    Suffix,
    Username,
    Password,
}

impl Field {
    pub(crate) fn label(self) -> Key {
        match self {
            Self::Host => Key::MqttBroker,
            Self::Port => Key::MqttPort,
            Self::Suffix => Key::MqttSuffix,
            Self::Username => Key::MqttUsername,
            Self::Password => Key::Password,
        }
    }
    fn parent(self) -> View {
        match self {
            Self::Username | Self::Password => View::Auth,
            _ => View::Main,
        }
    }
    fn limit(self) -> usize {
        match self {
            Self::Host => 15,
            Self::Port => 5,
            Self::Suffix => 24,
            Self::Username => 64,
            Self::Password => 128,
        }
    }
    pub(crate) fn valid(self, s: &str) -> bool {
        match self {
            Self::Host => s
                .parse::<Ipv4Addr>()
                .is_ok_and(|ip| ip.is_private() || ip.is_loopback()),
            Self::Port => {
                !s.is_empty()
                    && s.bytes().all(|c| c.is_ascii_digit())
                    && s.parse::<u16>().is_ok_and(|port| port > 0)
            }
            Self::Suffix => Profile::valid_suffix(s),
            _ => s.len() <= self.limit(),
        }
    }
}

#[derive(Default)]
pub struct Editor {
    pub(crate) draft: Profile,
    original: Profile,
    pub(crate) keyboard: Keyboard,
    pub(crate) message: Option<Key>,
    pub(crate) load: bool,
    pub(crate) failed: bool,
    commit: bool,
}

impl Editor {
    fn open(&mut self, field: Field) -> View {
        self.keyboard = Keyboard::default();
        let k = &mut self.keyboard;
        let p = &self.draft;
        k.number_pad = match field {
            Field::Host => Some(true),
            Field::Port => Some(false),
            _ => None,
        };
        let n = field.limit();
        match field {
            Field::Host => k.preset(&p.host.to_string(), n),
            Field::Port => k.preset(&p.port.to_string(), n),
            Field::Suffix => k.preset(&p.suffix, n),
            Field::Username => k.preset(&p.username, n),
            // Always start empty, even when replacing a saved password.
            Field::Password => (),
        }
        View::Input(field)
    }
    fn clear_auth(&mut self) {
        self.draft.username = String::new();
        self.draft.password = String::new();
    }
    fn submit(&mut self, f: Field) -> bool {
        if !f.valid(self.keyboard.text()) {
            return false;
        }
        let s = self.keyboard.take();
        match f {
            Field::Host => {
                let host = s.parse::<Ipv4Addr>().unwrap();
                if self.draft.host != host {
                    self.clear_auth();
                    self.draft.host = host;
                }
            }
            Field::Port => {
                let port = s.parse::<u16>().unwrap();
                if self.draft.port != port {
                    self.clear_auth();
                    self.draft.port = port;
                }
            }
            Field::Suffix => self.draft.suffix = s,
            Field::Username => {
                if self.draft.username != s {
                    self.draft.password = String::new();
                }
                self.draft.username = s;
            }
            Field::Password => self.draft.password = s,
        }
        self.keyboard = Keyboard::default();
        true
    }
    pub(crate) fn changed(&self) -> bool {
        self.draft != self.original
    }
}

impl Navigation {
    pub(crate) fn open_mqtt_settings(&mut self) {
        self.broker = Editor {
            load: true,
            ..Default::default()
        };
        self.mqtt_refresh = true;
    }

    pub(crate) fn broker_needs_sync(&self) -> bool {
        !self.broker.changed() && self.mqtt_unsynced_revision == Some(self.broker.original.revision)
    }

    fn broker_unavailable(&self) -> bool {
        self.broker.load || self.broker.commit || self.broker.failed || self.mqtt_cli
    }

    pub(crate) fn broker_back(&mut self, view: View) {
        if view == View::Main || self.broker_unavailable() {
            self.broker = Editor::default();
            self.step_back(Page::PrivateCloud);
            self.mqtt_refresh = true;
            return;
        }
        self.broker.message = None;
        let parent = if let View::Input(field) = view {
            self.broker.keyboard = Keyboard::default();
            field.parent()
        } else {
            View::Main
        };
        self.step_back(Page::Broker(parent));
    }

    pub(crate) fn broker_input(&mut self, view: View, start: Pos2, end: Pos2) -> bool {
        let hit = |x, y, w, h| {
            let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
            r.contains(start) && r.contains(end)
        };
        let locale = self.screen.prefs.locale;
        if self.broker_unavailable() {
            return false;
        }
        let retry_sync = self.broker_needs_sync();
        let e = &mut self.broker;
        e.message = None;
        let next = match view {
            View::Main if hit(600., 0., 120., 120.) => {
                let p = &e.draft;
                if retry_sync {
                    e.commit = true;
                    View::Main
                } else if !p.valid_auth() {
                    e.message = Some(Key::MqttInvalidAuth);
                    View::Main
                } else if !p.valid()
                    || (p.enabled && p.host.is_loopback() && matches!(p.port, 8787 | 18787))
                {
                    e.message = Some(Key::MqttInvalid);
                    View::Main
                } else if !e.changed() {
                    return false;
                } else if p.enabled {
                    View::Confirm
                } else {
                    e.commit = true;
                    View::Main
                }
            }
            View::Main | View::Format | View::Auth => {
                let Some(action) =
                    lines(view, &e.draft, locale).and_then(|l| l.tap(start, end).copied())
                else {
                    return false;
                };
                match action {
                    Action::Enable => {
                        e.draft.enabled = !e.draft.enabled;
                        self.motion
                            .switched(settings::row(0).center().y, e.draft.enabled);
                        view
                    }
                    Action::Open(field) => e.open(field),
                    Action::Page(page) => page,
                    Action::Format(format) => {
                        e.draft.format = format;
                        view
                    }
                    Action::Discovery => {
                        e.draft.discovery = !e.draft.discovery;
                        self.motion
                            .switched(settings::row(2).center().y, e.draft.discovery);
                        view
                    }
                    Action::ClearAuth => {
                        e.clear_auth();
                        view
                    }
                }
            }
            View::Confirm => match settings::dialog_choice(start, end) {
                Some(false) => View::Main,
                Some(true) => {
                    e.commit = true;
                    View::Confirm
                }
                None => return false,
            },
            View::Input(f) => {
                let k = &mut e.keyboard;
                let eye = Keyboard::eye_rect();
                if f == Field::Password && eye.contains(start) && eye.contains(end) {
                    k.reveal = !k.reveal;
                    return true;
                }
                if k.place_cursor(start, end) {
                    return true;
                }
                let key = k.hit(start, end);
                match key {
                    Some(KeyboardKey::Submit) if e.submit(f) => f.parent(),
                    Some(KeyboardKey::Submit) | None => return false,
                    Some(key) => {
                        self.motion.key_tapped(end);
                        e.keyboard.press(key, f.limit());
                        if key == KeyboardKey::Language {
                            self.english_input = e.keyboard.language == crate::keyboard::Layout::En;
                        }
                        view
                    }
                }
            }
        };
        if next != view && matches!(next, View::Input(Field::Username | Field::Password)) {
            e.keyboard
                .configure(self.screen.prefs.locale, self.english_input);
        }
        if next != view && matches!(view, View::Confirm | View::Input(_)) {
            self.step_back(Page::Broker(next));
        } else {
            self.page = Page::Broker(next);
        }
        true
    }

    /// Supply the private profile on entry. Offline previews inject defaults
    /// here and never read the device file or request a write.
    pub fn load_broker_profile(&mut self, profile: Profile) {
        self.broker = Editor {
            original: profile.clone(),
            draft: profile,
            ..Default::default()
        };
    }

    // Only the supervised display invokes this function with the device path.
    pub fn broker_io(&mut self, dir: &Path) -> bool {
        self.broker_io_with(dir, Profile::save_if_unchanged)
    }

    fn broker_io_with(
        &mut self,
        dir: &Path,
        save: impl FnOnce(&Profile, &Path, &Profile) -> std::io::Result<mqtt_profile::Committed>,
    ) -> bool {
        let retry_sync = self.broker_needs_sync();
        let touching = self.touching();
        let e = &mut self.broker;
        if !matches!(self.page, Page::Broker(_)) {
            return false;
        }
        if self.screen.mode != Mode::Active || self.power != Power::Closed {
            e.keyboard.reveal = false;
            e.commit = false;
            return false;
        }
        if std::mem::take(&mut e.load) {
            match Profile::load(dir) {
                Ok(p) => self.load_broker_profile(p),
                Err(_) => e.failed = true,
            }
            return true;
        }
        if !std::mem::take(&mut e.commit) {
            return false;
        }
        self.reply_page(Page::Broker(View::Main), true);
        let e = &mut self.broker;
        if touching
            || self.mqtt_cli
            || e.failed
            || !Profile::load(dir).is_ok_and(|current| current == e.original)
        {
            e.message = Some(Key::MqttApplyError);
            return true;
        }
        if retry_sync {
            // The monitor already sees this revision. A second rename would
            // disconnect the publisher and invalidate an active report token.
            if e.original.confirm_saved(dir).is_ok() {
                self.mqtt_unsynced_revision = None;
                e.message = Some(Key::SettingsSaved);
            }
            return true;
        }
        let mut profile = e.draft.clone();
        profile.revision = profile.revision.saturating_add(1);
        if let Ok(committed) = save(&profile, dir, &e.original) {
            self.mqtt_unsynced_revision = committed
                .directory_sync
                .is_err()
                .then_some(profile.revision);
            self.mqtt_pending_revision = Some(profile.revision);
            self.mqtt = crate::mqtt_panel::Status::Unknown;
            self.mqtt_report = Default::default();
            e.original = profile.clone();
            e.draft = profile;
            e.message = self
                .mqtt_unsynced_revision
                .is_none()
                .then_some(Key::SettingsSaved);
            self.mqtt_refresh = true;
        } else {
            e.message = Some(Key::MqttApplyError);
        }
        true
    }
}

#[cfg(test)]
mod tests;
