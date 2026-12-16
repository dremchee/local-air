//! Changes stay in the editor until the check mark is pressed. A change to
//! an enabled publisher also requires a separate confirmation of the endpoint.
use crate::settings;
use crate::{
    locale::Key,
    nav::{Navigation, Page},
    screen::Mode,
    system::Power,
    wifi::{Keyboard, KeyboardKey},
};
use egui::{pos2, vec2, Pos2, Rect};
use mqtt_profile::{Format, Profile};
use std::{net::Ipv4Addr, path::Path};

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

    pub(crate) fn broker_input(&mut self, view: View, start: Pos2, end: Pos2) -> bool {
        let hit = |x, y, w, h| {
            let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
            r.contains(start) && r.contains(end)
        };
        let row = |i| settings::hit(i, start, end);
        let back = hit(0., 0., 120., 120.);
        let retry_sync = self.broker_needs_sync();
        let e = &mut self.broker;
        let unavailable = e.load || e.commit || e.failed || self.mqtt_cli;
        if back && (view == View::Main || unavailable) {
            *e = Editor::default();
            self.page = Page::PrivateCloud;
            self.mqtt_refresh = true;
            return true;
        }
        if unavailable {
            return false;
        }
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
            View::Main if settings::switch_hit(0, start, end) => {
                e.draft.enabled = !e.draft.enabled;
                self.motion
                    .switched(settings::row(0).center().y, e.draft.enabled);
                View::Main
            }
            View::Main if row(1) => e.open(Field::Host),
            View::Main if row(2) => e.open(Field::Port),
            View::Main if row(3) => e.open(Field::Suffix),
            View::Main if row(4) => View::Auth,
            View::Main if row(5) => View::Format,
            View::Format if back => View::Main,
            View::Format if row(0) || (row(1) && !self.mqtt_legacy) => {
                e.draft.format = if row(0) {
                    Format::LocalAir
                } else {
                    Format::Qingping
                };
                View::Format
            }
            View::Format
                if e.draft.format == Format::LocalAir && settings::switch_hit(2, start, end) =>
            {
                e.draft.discovery = !e.draft.discovery;
                self.motion
                    .switched(settings::row(2).center().y, e.draft.discovery);
                View::Format
            }
            View::Auth if back => View::Main,
            View::Auth if row(0) => e.open(Field::Username),
            View::Auth if row(1) => e.open(Field::Password),
            View::Auth if row(2) => {
                e.clear_auth();
                View::Auth
            }
            View::Confirm if back || hit(60., 530., 270., 80.) => View::Main,
            View::Confirm if hit(390., 530., 270., 80.) => {
                e.commit = true;
                View::Confirm
            }
            View::Input(f) if back => {
                e.keyboard = Keyboard::default();
                f.parent()
            }
            View::Input(f) => {
                let k = &mut e.keyboard;
                let eye = Keyboard::eye_rect();
                if f == Field::Password && eye.contains(start) && eye.contains(end) {
                    k.reveal = !k.reveal;
                    return true;
                }
                let key = k.hit(start, end);
                match key {
                    Some(KeyboardKey::Submit) if e.submit(f) => f.parent(),
                    Some(KeyboardKey::Submit) | None => return false,
                    Some(key) => {
                        e.keyboard.press(key, f.limit());
                        if key == KeyboardKey::Language {
                            self.english_input = e.keyboard.language == crate::keyboard::Layout::En;
                        }
                        view
                    }
                }
            }
            _ => return false,
        };
        if next != view && matches!(next, View::Input(Field::Username | Field::Password)) {
            e.keyboard
                .configure(self.screen.prefs.locale, self.english_input);
        }
        self.page = Page::Broker(next);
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
        self.page = Page::Broker(View::Main);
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
mod tests {
    use super::*;
    use crate::{nav::MAX_SCROLL, touch::Pointer};
    use std::{
        fs,
        os::unix::fs::DirBuilderExt,
        sync::atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn private_cloud_and_web_are_separate_and_preserve_scroll() {
        let mut n = Navigation::co2();
        n.page = Page::Menu;
        n.scroll = MAX_SCROLL;
        tap(&mut n, 550., 650.);
        assert_eq!(n.page, Page::Web);
        assert!(!n.screen.prefs.web_enabled);
        tap(&mut n, 600., 160.);
        assert!(n.screen.prefs.web_enabled);
        tap(&mut n, 600., 160.);
        assert!(!n.screen.prefs.web_enabled);
        tap(&mut n, 60., 60.);
        assert_eq!((n.page, n.scroll), (Page::Menu, MAX_SCROLL));
        assert!(!n.broker.load);
        assert!(!n.mqtt_refresh);
        tap(&mut n, 150., 650.);
        assert_eq!(n.page, Page::PrivateCloud);
        assert!(n.mqtt_refresh);
        tap(&mut n, 250., 570.);
        assert_eq!(n.page, Page::MqttInfo);
        assert!(!n.broker.load);
        tap(&mut n, 60., 60.);
        assert_eq!(n.page, Page::PrivateCloud);
        tap(&mut n, 250., 470.);
        assert_eq!(n.page, Page::Broker(View::Main));
        assert!(n.broker.load);
        // Cancel before profile I/O, then close the parent.
        tap(&mut n, 60., 60.);
        assert_eq!(n.page, Page::PrivateCloud);
        assert!(!n.broker.load);
        tap(&mut n, 60., 60.);
        assert_eq!((n.page, n.scroll), (Page::Menu, MAX_SCROLL));
    }

    fn fixture(action: impl FnOnce(&mut Navigation, &Path)) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "air-mqtt-editor-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let mut nav = Navigation::co2();
        nav.screen.prefs.locale = crate::locale::Locale::En;
        nav.page = Page::Menu;
        nav.scroll = MAX_SCROLL;
        tap(&mut nav, 150., 650.);
        assert_eq!(nav.page, Page::PrivateCloud);
        tap(&mut nav, 270., 470.);
        assert_eq!(nav.page, Page::Broker(View::Main));
        assert!(nav.broker_io(&dir));
        action(&mut nav, &dir);
        fs::remove_dir_all(dir).unwrap();
    }
    fn tap(n: &mut Navigation, x: f32, y: f32) {
        n.input(Pointer::Down(pos2(x, y)));
        n.input(Pointer::Up(pos2(x, y)));
    }
    fn key(n: &mut Navigation, wanted: KeyboardKey) {
        let mut point = None;
        n.broker.keyboard.layout(|k, r| {
            if k == wanted {
                point = Some(r.center())
            }
        });
        let p = point.unwrap();
        tap(n, p.x, p.y);
    }
    fn enter(n: &mut Navigation, s: &str) {
        while !n.broker.keyboard.text().is_empty() {
            key(n, KeyboardKey::Delete);
        }
        for c in s.chars() {
            if n.broker.keyboard.number_pad.is_none()
                && n.broker.keyboard.symbols == c.is_ascii_alphanumeric()
            {
                key(n, KeyboardKey::Symbols);
            }
            key(n, KeyboardKey::Char(c));
        }
        key(n, KeyboardKey::Submit);
    }

    #[test]
    fn localized_credentials_roundtrip_and_restricted_fields_keep_their_keyboards() {
        fixture(|n, d| {
            n.screen.prefs.locale = crate::locale::Locale::Ru;
            for y in [260., 360., 460.] {
                tap(n, 200., y);
                n.broker
                    .keyboard
                    .layout(|k, _| assert!(k != KeyboardKey::Language));
                tap(n, 60., 60.);
            }
            tap(n, 200., 560.);
            tap(n, 200., 160.);
            for _ in 0..17 {
                key(n, KeyboardKey::Char('я'));
            }
            key(n, KeyboardKey::Language);
            key(n, KeyboardKey::Char('a'));
            key(n, KeyboardKey::Submit);
            tap(n, 200., 260.);
            assert_eq!(n.broker.keyboard.language, crate::keyboard::Layout::En);
            key(n, KeyboardKey::Char('x'));
            key(n, KeyboardKey::Language);
            key(n, KeyboardKey::Char('ё'));
            key(n, KeyboardKey::Submit);
            tap(n, 60., 60.);
            tap(n, 660., 60.);
            assert!(n.broker_io(d));
            let saved = Profile::load(d).unwrap();
            assert!(!saved.enabled);
            assert_eq!(saved.username, "я".repeat(17) + "a");
            assert!(saved.password == "xё");
        });
    }

    fn toggle_discovery(n: &mut Navigation) {
        tap(n, 600., 660.);
        assert_eq!(n.page, Page::Broker(View::Format));
        tap(n, 600., 360.);
        tap(n, 60., 60.);
    }

    #[test]
    fn qingping_requires_confirmation_and_preserves_local_air_preferences() {
        fixture(|n, d| {
            toggle_discovery(n);
            tap(n, 600., 160.);
            tap(n, 300., 660.);
            tap(n, 300., 260.);
            assert_eq!(n.broker.draft.format, Format::Qingping);
            tap(n, 600., 360.);
            assert!(n.broker.draft.discovery);
            tap(n, 60., 60.);
            tap(n, 660., 60.);
            assert_eq!(n.page, Page::Broker(View::Confirm));
            assert!(!d.join("mqtt.json").exists());
            tap(n, 555., 570.);
            assert!(n.broker_io(d));
            let saved = Profile::load(d).unwrap();
            assert_eq!(saved.format, Format::Qingping);
            assert!(saved.enabled && saved.discovery);
            tap(n, 300., 660.);
            tap(n, 300., 160.);
            assert_eq!(n.broker.draft.format, Format::LocalAir);
            assert!(n.broker.draft.discovery);
        });
    }

    #[test]
    fn mqtt_switches_animate_only_on_control_taps() {
        use std::time::Duration;
        fixture(|n, _| {
            tap(n, 150., 160.);
            assert!(!n.broker.draft.enabled);
            tap(n, 200., 310.);
            assert_eq!(n.page, Page::Broker(View::Main));
            for (i, y) in [160., 360.].into_iter().enumerate() {
                if i == 1 {
                    tap(n, 300., 660.);
                }
                let t = Duration::from_secs(i as u64 + 1);
                let p = pos2(605., y);
                n.input_at(Pointer::Down(p), t);
                assert!(n.input_at(Pointer::Up(p), t));
                assert_eq!(n.motion.switch(y, true), 0.);
                n.motion.now = t + Duration::from_millis(100);
                assert!((n.motion.switch(y, true) - 0.5).abs() < 0.01);
                n.motion.now = t + Duration::from_millis(200);
                assert_eq!(n.motion.switch(y, true), 1.);
            }
        });
    }

    #[test]
    fn touch_route_confirms_saves_reopens_and_stops_publishing() {
        fixture(|n, d| {
            let prefs = n.screen.prefs;
            tap(n, 200., 260.);
            enter(n, "192.168.10.5");
            tap(n, 200., 360.);
            enter(n, "1884");
            tap(n, 200., 460.);
            enter(n, "air_1");
            tap(n, 200., 560.);
            tap(n, 200., 160.);
            enter(n, "room");
            tap(n, 200., 260.);
            enter(n, "only_a_test");
            tap(n, 60., 60.);
            toggle_discovery(n);
            tap(n, 600., 160.);
            tap(n, 660., 60.);
            assert_eq!(n.page, Page::Broker(View::Confirm));
            assert!(!n.broker_io(d));
            tap(n, 120., 570.);
            assert!(!d.join("mqtt.json").exists());
            tap(n, 660., 60.);
            tap(n, 555., 570.);
            assert!(n.broker_io(d));
            let saved = Profile::load(d).unwrap();
            assert!(saved.enabled && saved.discovery);
            assert_eq!(saved.host.to_string(), "192.168.10.5");
            assert_eq!(saved.port, 1884);
            assert_eq!(saved.suffix, "air_1");
            assert!(saved.username == "room" && saved.password == "only_a_test");
            assert_eq!(saved.revision, 1);
            tap(n, 52., 65.);
            assert_eq!(n.page, Page::PrivateCloud);
            assert!(n.broker.draft.password.is_empty());
            tap(n, 500., 470.);
            assert!(n.broker_io(d));
            assert!(n.broker.draft == saved);
            tap(n, 600., 160.);
            tap(n, 660., 60.);
            assert!(n.broker_io(d));
            assert!(!Profile::load(d).unwrap().enabled);
            assert_eq!(n.screen.prefs, prefs);
        });
    }

    #[test]
    fn retry_after_rename_flushes_only_the_directory_even_after_reopening() {
        fixture(|n, d| {
            tap(n, 600., 160.);
            tap(n, 660., 60.);
            tap(n, 555., 570.);
            assert!(n.broker_io_with(d, |profile, dir, old| {
                profile.save_if_unchanged(dir, old)?.directory_sync?;
                Ok(mqtt_profile::Committed {
                    directory_sync: Err(std::io::ErrorKind::StorageFull.into()),
                })
            }));
            assert!(n.broker_needs_sync());
            assert!(n.broker.message.is_none());
            assert_eq!(n.mqtt_pending_revision, Some(1));
            assert_eq!(n.mqtt, crate::mqtt_panel::Status::Unknown);
            let (published, file) = Profile::load_watched(d).unwrap();
            assert!(published.enabled);
            assert_eq!(published.revision, 1);
            tap(n, 60., 60.);
            tap(n, 300., 470.);
            assert!(n.broker_io(d));
            assert!(n.broker_needs_sync());
            // Editing an enabled broker still requires endpoint confirmation.
            toggle_discovery(n);
            tap(n, 660., 60.);
            assert_eq!(n.page, Page::Broker(View::Confirm));
            tap(n, 120., 570.);
            toggle_discovery(n);
            assert!(n.broker_needs_sync());
            tap(n, 660., 60.);
            assert_eq!(n.page, Page::Broker(View::Main));
            assert!(n.broker_io_with(d, |_, _, _| panic!("retry must not replace mqtt.json")));
            assert!(!n.broker_needs_sync());
            assert_eq!(n.broker.message, Some(Key::SettingsSaved));
            assert!(file.unwrap().current());
            assert!(Profile::load(d).unwrap() == published);
            assert_eq!(n.mqtt_pending_revision, Some(1));
        });
    }

    #[test]
    fn failed_write_keeps_publisher_and_disable_can_retry_past_orphan() {
        fixture(|n, d| {
            tap(n, 600., 160.);
            tap(n, 660., 60.);
            tap(n, 555., 570.);
            assert!(n.broker_io(d));
            let (published, file) = Profile::load_watched(d).unwrap();
            let file = file.unwrap();
            let orphan = d.join(format!(".mqtt-{}.tmp", std::process::id()));
            fs::write(&orphan, b"interrupted").unwrap();
            tap(n, 600., 160.);
            tap(n, 660., 60.);
            assert!(n.broker_io_with(d, |_, _, _| Err(std::io::ErrorKind::StorageFull.into())));
            assert_eq!(n.broker.message, Some(Key::MqttApplyError));
            assert!(file.current() && published.enabled && n.broker.changed());
            assert!(!n.broker_needs_sync());
            tap(n, 660., 60.);
            assert!(n.broker_io(d));
            assert!(!file.current());
            assert_eq!(n.mqtt_pending_revision, Some(2));
            assert!(!Profile::load(d).unwrap().enabled);
            assert_eq!(fs::read(orphan).unwrap(), b"interrupted");
        });
    }

    #[test]
    fn mqtt_saved_profile_hides_old_connection_until_health_applies_it() {
        use crate::mqtt_panel::Status;
        use serde_json::json;

        fixture(|n, d| {
            let connected = |revision, token| {
                json!({"simulated": false, "mqtt_source": "profile",
                    "mqtt_revision": revision, "mqtt_profile_error": false,
                    "mqtt": {"id": "local_air_room", "port": 1883,
                        "connected": true, "ha_discovery": false, "report_token": token}})
            };
            let old = connected(0, 10);
            n.page = Page::PrivateCloud;
            n.update_mqtt(&old);
            assert_eq!(n.mqtt.label(), Key::MqttConnected);
            assert_eq!(n.mqtt_report.label(), Some(Key::MqttReport));

            n.page = Page::Broker(View::Main);
            n.broker.draft.enabled = true;
            n.broker.commit = true;
            assert!(n.broker_io(d));
            assert_eq!(n.mqtt.label(), Key::MqttUnknown);
            assert!(n.mqtt_report.label().is_none());

            tap(n, 60., 60.);
            n.mqtt_refresh = false;
            n.update_mqtt(&old);
            tap(n, 215., 660.);
            assert_eq!(n.mqtt, Status::Unknown);
            assert!(n.mqtt_report.label().is_none());
            assert!(!n.mqtt_report.busy());

            assert!(n.mqtt_applying());
            let mut rejected = connected(1, 11);
            rejected["mqtt_profile_error"] = json!(true);
            n.update_mqtt(&rejected);
            assert!(!n.mqtt_applying() && n.mqtt == Status::ProfileError);
            assert!(n.mqtt_report.label().is_none());
            n.update_mqtt(&json!(null));
            assert!(!n.mqtt_applying());
            assert!(n.mqtt_report.label().is_none());
            n.update_mqtt(&old);
            assert!(n.mqtt_applying());
            assert!(n.mqtt_report.label().is_none());

            let mut applied = connected(1, 11);
            applied["mqtt"]["connected"] = json!(false);
            n.update_mqtt(&applied);
            assert_eq!(n.mqtt.label(), Key::MqttDisconnected);
            assert!(n.mqtt_report.label().is_none());
            n.update_mqtt(&connected(1, 11));
            assert_eq!(n.mqtt.label(), Key::MqttConnected);
            assert_eq!(n.mqtt_report.label(), Some(Key::MqttReport));

            tap(n, 270., 470.);
            assert!(n.broker_io(d));
            n.broker.draft.enabled = false;
            n.broker.commit = true;
            assert!(n.broker_io(d));
            tap(n, 60., 60.);
            n.update_mqtt(&connected(1, 11));
            tap(n, 215., 660.);
            assert_eq!(n.mqtt, Status::Unknown);
            assert!(n.mqtt_report.label().is_none());
            assert!(!n.mqtt_report.busy());

            let mut disabled = connected(2, 12);
            disabled["mqtt"] = json!(null);
            n.update_mqtt(&disabled);
            assert_eq!(n.mqtt, Status::Disabled);
            assert!(n.mqtt_report.label().is_none());

            n.update_mqtt(&connected(3, 13));
            assert_eq!(n.mqtt.label(), Key::MqttConnected);
            assert_eq!(n.mqtt_report.label(), Some(Key::MqttReport));
        });
    }

    #[test]
    fn language_switch_then_sleep_and_cancel_keeps_stored_profile() {
        use crate::{keyboard::Layout, locale::Locale, screen::Mode};
        use std::time::Duration;
        fixture(|n, d| {
            n.screen.prefs.locale = Locale::Ru;
            let stored = Profile {
                username: "lab".into(),
                password: "only_a_test".into(),
                ..Default::default()
            };
            stored.save(d).unwrap();
            tap(n, 60., 60.);
            tap(n, 550., 470.);
            assert!(n.broker_io(d));
            tap(n, 200., 560.);
            tap(n, 200., 160.);
            assert_eq!(n.broker.keyboard.text(), "lab");
            key(n, KeyboardKey::Language);
            key(n, KeyboardKey::Char('x'));
            assert_eq!(n.broker.keyboard.text(), "labx");

            n.power_key(true, Duration::from_secs(1));
            n.power_key(false, Duration::from_millis(1100));
            assert_eq!(n.screen.mode, Mode::Off);
            tap(n, 60., 60.);
            assert_eq!(n.screen.mode, Mode::Active);
            assert_eq!(n.page, Page::Broker(View::Input(Field::Username)));
            tap(n, 60., 60.);
            assert_eq!(n.page, Page::Broker(View::Auth));
            tap(n, 200., 160.);
            assert_eq!(n.broker.keyboard.language, Layout::En);
            assert_eq!(n.broker.keyboard.text(), "lab");
            assert_eq!(n.screen.prefs.locale, Locale::Ru);
            assert!(!n.broker_io(d));
            assert!(Profile::load(d).unwrap() == stored);
        });
    }

    #[test]
    fn changing_broker_drops_credentials_and_back_discards_draft() {
        fixture(|n, d| {
            let stored = Profile {
                username: "lab".into(),
                password: "only_a_test".into(),
                ..Default::default()
            };
            stored.save(d).unwrap();
            tap(n, 60., 60.);
            tap(n, 550., 470.);
            n.broker_io(d);
            tap(n, 300., 260.);
            enter(n, "8.8.8.8");
            assert_eq!(n.page, Page::Broker(View::Input(Field::Host)));
            enter(n, "10.0.0.8");
            assert!(n.broker.draft.password.is_empty() && n.broker.draft.username.is_empty());
            tap(n, 60., 60.);
            assert!(!n.broker_io(d));
            assert!(Profile::load(d).unwrap() == stored);
        });
    }

    #[test]
    fn no_partial_auth_stale_write_or_implicit_publish() {
        fixture(|n, d| {
            tap(n, 300., 560.);
            tap(n, 300., 160.);
            enter(n, "someone");
            tap(n, 60., 60.);
            tap(n, 660., 60.);
            assert_eq!(n.broker.message, Some(Key::MqttInvalidAuth));
            assert!(!n.broker_io(d));
            tap(n, 300., 560.);
            tap(n, 300., 360.);
            tap(n, 60., 60.);
            toggle_discovery(n);
            tap(n, 660., 60.);
            let other = Profile {
                revision: 3,
                ..Default::default()
            };
            other.save(d).unwrap();
            assert!(n.broker_io(d));
            assert_eq!(n.broker.message, Some(Key::MqttApplyError));
            assert!(Profile::load(d).unwrap() == other);
            assert!(!Field::Suffix.valid("sim_lab"));
            assert!(!Field::Port.valid("65536"));
            assert!(!Field::Port.valid("0"));
        });
    }
}
