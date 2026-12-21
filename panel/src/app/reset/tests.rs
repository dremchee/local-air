use super::*;
use std::os::unix::fs::symlink;

pub(super) mod power;

fn fixture(name: &str, run: impl FnOnce(&Path)) {
    let dir = std::env::temp_dir().join(format!("air-reset-{}-{name}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    run(&dir);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reset_removes_the_manual_display_shift_without_moving_source_utc() {
    fixture("utc", |dir| {
        let mut nav = App::co2();
        let raw = 1_780_000_000;
        nav.screen.prefs.clock.automatic = false;
        nav.screen.prefs.correction = 86_400;
        nav.sync_display_time(Some(raw));
        assert_eq!(nav.screen.unix, raw + 86_400);
        nav.reset_settings(dir, |n| n.screen.prefs.save(dir))
            .unwrap();
        assert_eq!(nav.screen.source_utc(), Some(raw));
        assert_eq!(nav.screen.unix, raw);
    });
}

#[test]
fn error_after_display_rename_restores_the_original_snapshot_or_absence() {
    fixture("late-error", |dir| {
        let display = dir.join("display.json");
        let mqtt = dir.join("mqtt.json");
        fs::write(&mqtt, b"saved").unwrap();
        let mut nav = App::co2();
        nav.screen.prefs.web_enabled = true;
        let old = nav.screen.prefs;
        for existing in [false, true] {
            if existing {
                old.save(dir).unwrap();
            }
            let prior = fs::read(&display).ok();
            let result = nav.reset_settings(dir, |n| {
                n.screen.prefs.save(dir)?;
                assert_ne!(fs::read(&display).ok(), prior);
                Err("directory sync failed".into())
            });
            assert!(result.is_err());
            assert_eq!(nav.screen.prefs, old);
            assert_eq!(fs::read(&display).ok(), prior);
            assert_eq!(fs::read(&mqtt).unwrap(), b"saved");
        }
    });
}

#[test]
fn invalid_targets_leave_earlier_settings_and_linked_history_untouched() {
    fixture("links", |dir| {
        let history = dir.join("history.sqlite3");
        let mqtt = dir.join("mqtt.json");
        fs::write(&history, b"history").unwrap();
        fs::write(&mqtt, b"saved").unwrap();
        let original = fs::metadata(&mqtt).unwrap().ino();
        for name in ["display.json", "weather.json", "ota"] {
            let path = dir.join(name);
            symlink(&history, &path).unwrap();
            let mut nav = App::co2();
            assert!(nav
                .reset_settings(dir, |_| panic!("unexpected save"))
                .is_err());
            assert_eq!(fs::metadata(&mqtt).unwrap().ino(), original);
            assert_eq!(fs::read(&history).unwrap(), b"history");
            assert!(path.is_symlink());
            fs::remove_file(path).unwrap();
        }
    });
}

#[test]
fn damaged_or_untrusted_intent_never_authorizes_file_changes() {
    use std::os::unix::fs::PermissionsExt;
    fixture("invalid-marker", |dir| {
        let marker = dir.join(device_paths::RESET_MARKER);
        let mqtt = dir.join("mqtt.json");
        fs::write(&mqtt, "original").unwrap();
        journal::publish(dir, &Preferences::default()).unwrap();
        let valid = fs::read(&marker).unwrap();
        let refused = || {
            assert!(recover(dir, None).is_err());
            assert!(execute(dir, None, &Preferences::default(), || panic!("save")).is_err());
            assert_eq!(fs::read(&mqtt).unwrap(), b"original");
            assert!(!dir.join("display.json").exists());
            assert!(pending(dir).unwrap());
        };
        let mut corrupt = valid.clone();
        corrupt[12] ^= 1;
        for data in [
            vec![],
            valid[..63].to_vec(),
            corrupt,
            vec![0; 65],
            vec![0; 65_537],
        ] {
            fs::write(&marker, data).unwrap();
            refused();
        }
        fs::write(&marker, &valid).unwrap();
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o644)).unwrap();
        refused();
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
        let other = dir.join("other");
        fs::hard_link(&marker, &other).unwrap();
        refused();
        fs::remove_file(&marker).unwrap();
        symlink(&other, &marker).unwrap();
        refused();
        assert_eq!(fs::read(other).unwrap(), valid);
    });
}

#[test]
fn failed_rollback_blocks_writes_until_recovery_can_finish() {
    fixture("retry", |dir| {
        let mqtt = dir.join("mqtt.json");
        fs::write(&mqtt, "original").unwrap();
        let mut nav = App::co2();
        nav.screen.prefs.web_enabled = true;
        nav.screen.prefs.tvoc_reset_run = 42;
        assert!(nav
            .reset_settings(dir, |_| {
                fs::create_dir(&mqtt)?;
                Err("save rejected".into())
            })
            .is_err());
        assert!(nav.maintenance.reset_recovery_required);
        assert!(!nav.screen.prefs.web_enabled);
        assert!(recover(dir, None).is_err());
        assert!(pending(dir).unwrap());
        fs::remove_dir(&mqtt).unwrap();
        assert!(recover(dir, None).unwrap());
        assert_eq!(
            Preferences::load_station(dir, "").unwrap().tvoc_reset_run,
            42
        );
        fs::write(&mqtt, "new").unwrap();
        assert!(!recover(dir, None).unwrap());
        assert_eq!(fs::read(mqtt).unwrap(), b"new");
    });
}

#[test]
fn an_unfinished_restore_blocks_a_reset_before_any_change() {
    fixture("restore", |dir| {
        fs::write(dir.join("mqtt.json"), b"profile").unwrap();
        let marker = dir.join(device_paths::RESTORE_MARKER);
        fs::write(&marker, b"{}").unwrap();
        let run = |saved: &mut bool| {
            execute(dir, None, &Preferences::default(), || {
                *saved = true;
                Ok(())
            })
        };
        let mut saved = false;
        let error = run(&mut saved).unwrap_err();
        assert!(busy(error.as_ref()) && !requires_restart(dir, error.as_ref()));
        assert!(!saved && !pending(dir).unwrap());
        assert_eq!(fs::read(dir.join("mqtt.json")).unwrap(), b"profile");
        fs::remove_file(marker).unwrap();
        run(&mut saved).unwrap();
        assert!(saved && !dir.join("mqtt.json").exists());
    });
}
