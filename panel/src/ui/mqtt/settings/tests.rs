use super::*;
use crate::input::geometry::point;
use crate::{nav::MAX_SCROLL, touch::Pointer};
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
};

#[test]
fn private_cloud_and_web_are_separate_and_preserve_scroll() {
    let mut n = App::co2();
    n.navigation.page = Page::Menu;
    n.navigation.scroll = MAX_SCROLL;
    tap(&mut n, 150., 400.);
    assert_eq!(n.navigation.page, Page::Web);
    assert!(!n.screen.prefs.web_enabled);
    tap(&mut n, 600., 160.);
    assert!(n.screen.prefs.web_enabled);
    tap(&mut n, 600., 160.);
    assert!(!n.screen.prefs.web_enabled);
    tap(&mut n, 60., 60.);
    assert_eq!(
        (n.navigation.page, n.navigation.scroll),
        (Page::Menu, MAX_SCROLL)
    );
    assert!(!n.connectivity.mqtt.broker.load);
    assert!(!n.connectivity.mqtt.refresh);
    tap(&mut n, 550., 400.);
    assert_eq!(n.navigation.page, Page::PrivateCloud);
    assert!(n.connectivity.mqtt.refresh);
    tap(&mut n, 250., 570.);
    assert_eq!(n.navigation.page, Page::MqttInfo);
    assert!(!n.connectivity.mqtt.broker.load);
    tap(&mut n, 60., 60.);
    assert_eq!(n.navigation.page, Page::PrivateCloud);
    tap(&mut n, 250., 470.);
    assert_eq!(n.navigation.page, Page::Broker(View::Main));
    assert!(n.connectivity.mqtt.broker.load);
    // Cancel before profile I/O, then close the parent.
    tap(&mut n, 60., 60.);
    assert_eq!(n.navigation.page, Page::PrivateCloud);
    assert!(!n.connectivity.mqtt.broker.load);
    tap(&mut n, 60., 60.);
    assert_eq!(
        (n.navigation.page, n.navigation.scroll),
        (Page::Menu, MAX_SCROLL)
    );
}

fn fixture(action: impl FnOnce(&mut App, &Path)) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "air-mqtt-editor-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let mut nav = App::co2();
    nav.screen.prefs.locale = crate::locale::Locale::En;
    nav.navigation.page = Page::Menu;
    nav.navigation.scroll = MAX_SCROLL;
    tap(&mut nav, 550., 400.);
    assert_eq!(nav.navigation.page, Page::PrivateCloud);
    tap(&mut nav, 270., 470.);
    assert_eq!(nav.navigation.page, Page::Broker(View::Main));
    assert!(nav.broker_io(&dir));
    action(&mut nav, &dir);
    fs::remove_dir_all(dir).unwrap();
}
fn tap(n: &mut App, x: f32, y: f32) {
    n.input(Pointer::Down(point(x, y)));
    n.input(Pointer::Up(point(x, y)));
}
fn key(n: &mut App, wanted: KeyboardKey) {
    let mut point = None;
    n.connectivity.mqtt.broker.keyboard.layout(|k, r| {
        if k == wanted {
            point = Some(r.center())
        }
    });
    let p = point.unwrap();
    tap(n, p.x, p.y);
}
fn enter(n: &mut App, s: &str) {
    while !n.connectivity.mqtt.broker.keyboard.text().is_empty() {
        key(n, KeyboardKey::Delete);
    }
    for c in s.chars() {
        if n.connectivity.mqtt.broker.keyboard.number_pad.is_none()
            && n.connectivity.mqtt.broker.keyboard.symbols == c.is_ascii_alphanumeric()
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
            n.connectivity
                .mqtt
                .broker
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
        assert_eq!(
            n.connectivity.mqtt.broker.keyboard.language,
            crate::keyboard::Layout::En
        );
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

fn toggle_discovery(n: &mut App) {
    tap(n, 600., 660.);
    assert_eq!(n.navigation.page, Page::Broker(View::Format));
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
        assert_eq!(n.connectivity.mqtt.broker.draft.format, Format::Qingping);
        tap(n, 600., 360.);
        assert!(n.connectivity.mqtt.broker.draft.discovery);
        tap(n, 60., 60.);
        tap(n, 660., 60.);
        assert_eq!(n.navigation.page, Page::Broker(View::Confirm));
        assert!(!d.join("mqtt.json").exists());
        tap(n, 555., 660.);
        assert!(n.broker_io(d));
        let saved = Profile::load(d).unwrap();
        assert_eq!(saved.format, Format::Qingping);
        assert!(saved.enabled && saved.discovery);
        tap(n, 300., 660.);
        tap(n, 300., 160.);
        assert_eq!(n.connectivity.mqtt.broker.draft.format, Format::LocalAir);
        assert!(n.connectivity.mqtt.broker.draft.discovery);
    });
}

#[test]
fn mqtt_switches_animate_only_on_control_taps() {
    use std::time::Duration;
    fixture(|n, _| {
        tap(n, 150., 160.);
        assert!(!n.connectivity.mqtt.broker.draft.enabled);
        tap(n, 200., 310.);
        assert_eq!(n.navigation.page, Page::Broker(View::Main));
        for (i, y) in [160., 360.].into_iter().enumerate() {
            if i == 1 {
                tap(n, 300., 660.);
            }
            let t = Duration::from_secs(i as u64 + 1);
            let p = pos2(605., y);
            n.input_at(Pointer::Down(p.into()), t);
            assert!(n.input_at(Pointer::Up(p.into()), t));
            assert_eq!(n.navigation.motion.switch(y, true), 0.);
            n.navigation.motion.now = t + Duration::from_millis(100);
            assert!((n.navigation.motion.switch(y, true) - 0.5).abs() < 0.01);
            n.navigation.motion.now = t + Duration::from_millis(200);
            assert_eq!(n.navigation.motion.switch(y, true), 1.);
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
        assert_eq!(n.navigation.page, Page::Broker(View::Confirm));
        assert!(!n.broker_io(d));
        tap(n, 120., 660.);
        assert!(!d.join("mqtt.json").exists());
        tap(n, 660., 60.);
        tap(n, 555., 660.);
        assert!(n.broker_io(d));
        let saved = Profile::load(d).unwrap();
        assert!(saved.enabled && saved.discovery);
        assert_eq!(saved.host.to_string(), "192.168.10.5");
        assert_eq!(saved.port, 1884);
        assert_eq!(saved.suffix, "air_1");
        assert!(saved.username == "room" && saved.password == "only_a_test");
        assert_eq!(saved.revision, 1);
        tap(n, 52., 65.);
        assert_eq!(n.navigation.page, Page::PrivateCloud);
        assert!(n.connectivity.mqtt.broker.draft.password.is_empty());
        tap(n, 500., 470.);
        assert!(n.broker_io(d));
        assert!(n.connectivity.mqtt.broker.draft == saved);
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
        tap(n, 555., 660.);
        assert!(n.broker_io_with(d, |profile, dir, old| {
            profile.save_if_unchanged(dir, old)?.directory_sync?;
            Ok(mqtt_profile::Committed {
                directory_sync: Err(std::io::ErrorKind::StorageFull.into()),
            })
        }));
        assert!(n.broker_needs_sync());
        assert!(n.connectivity.mqtt.broker.message.is_none());
        assert_eq!(n.connectivity.mqtt.pending_revision, Some(1));
        assert_eq!(
            n.connectivity.mqtt.status,
            crate::mqtt_panel::Status::Unknown
        );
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
        assert_eq!(n.navigation.page, Page::Broker(View::Confirm));
        tap(n, 120., 660.);
        toggle_discovery(n);
        assert!(n.broker_needs_sync());
        tap(n, 660., 60.);
        assert_eq!(n.navigation.page, Page::Broker(View::Main));
        assert!(n.broker_io_with(d, |_, _, _| panic!("retry must not replace mqtt.json")));
        assert!(!n.broker_needs_sync());
        assert_eq!(n.connectivity.mqtt.broker.message, Some(Key::SettingsSaved));
        assert!(file.unwrap().current());
        assert!(Profile::load(d).unwrap() == published);
        assert_eq!(n.connectivity.mqtt.pending_revision, Some(1));
    });
}

#[test]
fn failed_write_keeps_publisher_and_disable_can_retry_past_orphan() {
    fixture(|n, d| {
        tap(n, 600., 160.);
        tap(n, 660., 60.);
        tap(n, 555., 660.);
        assert!(n.broker_io(d));
        let (published, file) = Profile::load_watched(d).unwrap();
        let file = file.unwrap();
        let orphan = d.join(format!(".mqtt-{}.tmp", std::process::id()));
        fs::write(&orphan, b"interrupted").unwrap();
        tap(n, 600., 160.);
        tap(n, 660., 60.);
        assert!(n.broker_io_with(d, |_, _, _| Err(std::io::ErrorKind::StorageFull.into())));
        assert_eq!(
            n.connectivity.mqtt.broker.message,
            Some(Key::MqttApplyError)
        );
        assert!(file.current() && published.enabled && n.connectivity.mqtt.broker.changed());
        assert!(!n.broker_needs_sync());
        tap(n, 660., 60.);
        assert!(n.broker_io(d));
        assert!(!file.current());
        assert_eq!(n.connectivity.mqtt.pending_revision, Some(2));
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
        n.navigation.page = Page::PrivateCloud;
        n.update_mqtt(&old);
        assert_eq!(n.connectivity.mqtt.status.label(), Key::MqttConnected);
        assert_eq!(n.connectivity.mqtt.report.label(), Some(Key::MqttReport));

        n.navigation.page = Page::Broker(View::Main);
        n.connectivity.mqtt.broker.draft.enabled = true;
        n.connectivity.mqtt.broker.commit = true;
        assert!(n.broker_io(d));
        assert_eq!(n.connectivity.mqtt.status.label(), Key::MqttUnknown);
        assert!(n.connectivity.mqtt.report.label().is_none());

        tap(n, 60., 60.);
        n.connectivity.mqtt.refresh = false;
        n.update_mqtt(&old);
        tap(n, 215., 660.);
        assert_eq!(n.connectivity.mqtt.status, Status::Unknown);
        assert!(n.connectivity.mqtt.report.label().is_none());
        assert!(!n.connectivity.mqtt.report.busy());

        assert!(n.connectivity.mqtt.applying());
        let mut rejected = connected(1, 11);
        rejected["mqtt_profile_error"] = json!(true);
        n.update_mqtt(&rejected);
        assert!(
            !n.connectivity.mqtt.applying() && n.connectivity.mqtt.status == Status::ProfileError
        );
        assert!(n.connectivity.mqtt.report.label().is_none());
        n.update_mqtt(&json!(null));
        assert!(!n.connectivity.mqtt.applying());
        assert!(n.connectivity.mqtt.report.label().is_none());
        n.update_mqtt(&old);
        assert!(n.connectivity.mqtt.applying());
        assert!(n.connectivity.mqtt.report.label().is_none());

        let mut applied = connected(1, 11);
        applied["mqtt"]["connected"] = json!(false);
        n.update_mqtt(&applied);
        assert_eq!(n.connectivity.mqtt.status.label(), Key::MqttDisconnected);
        assert!(n.connectivity.mqtt.report.label().is_none());
        n.update_mqtt(&connected(1, 11));
        assert_eq!(n.connectivity.mqtt.status.label(), Key::MqttConnected);
        assert_eq!(n.connectivity.mqtt.report.label(), Some(Key::MqttReport));

        tap(n, 270., 470.);
        assert!(n.broker_io(d));
        n.connectivity.mqtt.broker.draft.enabled = false;
        n.connectivity.mqtt.broker.commit = true;
        assert!(n.broker_io(d));
        tap(n, 60., 60.);
        n.update_mqtt(&connected(1, 11));
        tap(n, 215., 660.);
        assert_eq!(n.connectivity.mqtt.status, Status::Unknown);
        assert!(n.connectivity.mqtt.report.label().is_none());
        assert!(!n.connectivity.mqtt.report.busy());

        let mut disabled = connected(2, 12);
        disabled["mqtt"] = json!(null);
        n.update_mqtt(&disabled);
        assert_eq!(n.connectivity.mqtt.status, Status::Disabled);
        assert!(n.connectivity.mqtt.report.label().is_none());

        n.update_mqtt(&connected(3, 13));
        assert_eq!(n.connectivity.mqtt.status.label(), Key::MqttConnected);
        assert_eq!(n.connectivity.mqtt.report.label(), Some(Key::MqttReport));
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
        assert_eq!(n.connectivity.mqtt.broker.keyboard.text(), "lab");
        key(n, KeyboardKey::Language);
        key(n, KeyboardKey::Char('x'));
        assert_eq!(n.connectivity.mqtt.broker.keyboard.text(), "labx");

        n.power_key(true, Duration::from_secs(1));
        n.power_key(false, Duration::from_millis(1100));
        assert_eq!(n.screen.mode, Mode::Off);
        tap(n, 60., 60.);
        assert_eq!(n.screen.mode, Mode::Active);
        assert_eq!(
            n.navigation.page,
            Page::Broker(View::Input(Field::Username))
        );
        tap(n, 60., 60.);
        assert_eq!(n.navigation.page, Page::Broker(View::Auth));
        tap(n, 200., 160.);
        assert_eq!(n.connectivity.mqtt.broker.keyboard.language, Layout::En);
        assert_eq!(n.connectivity.mqtt.broker.keyboard.text(), "lab");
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
        assert_eq!(n.navigation.page, Page::Broker(View::Input(Field::Host)));
        enter(n, "10.0.0.8");
        assert!(
            n.connectivity.mqtt.broker.draft.password.is_empty()
                && n.connectivity.mqtt.broker.draft.username.is_empty()
        );
        tap(n, 60., 60.);
        assert!(!n.broker_io(d));
        assert!(Profile::load(d).unwrap() == stored);
    });
}

#[test]
fn local_http_ports_are_allowed_only_while_mqtt_is_disabled() {
    fixture(|n, d| {
        n.connectivity.mqtt.broker.draft.port = 18787;
        tap(n, 660., 60.);
        assert!(n.broker_io(d));
        let saved = Profile::load(d).unwrap();
        assert!(!saved.enabled && saved.port == 18787 && saved.revision == 1);

        tap(n, 600., 160.);
        tap(n, 660., 60.);
        assert_eq!(n.connectivity.mqtt.broker.message, Some(Key::MqttInvalid));
        assert_eq!(n.navigation.page, Page::Broker(View::Main));
        assert!(!n.broker_io(d));
        assert!(Profile::load(d).unwrap() == saved);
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
        assert_eq!(
            n.connectivity.mqtt.broker.message,
            Some(Key::MqttInvalidAuth)
        );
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
        assert_eq!(
            n.connectivity.mqtt.broker.message,
            Some(Key::MqttApplyError)
        );
        assert!(Profile::load(d).unwrap() == other);
        assert!(!Field::Suffix.valid("sim_lab"));
        assert!(!Field::Port.valid("65536"));
        assert!(!Field::Port.valid("0"));
    });
}
