use super::*;
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::PathBuf,
};

fn fixture(name: &str, run: impl FnOnce(&Station, &Path)) {
    let dir = PathBuf::from(format!("/tmp/air-reset-{}-{name}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let lock = dir.join("wifi.lock");
    fs::write(&lock, []).unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
    let uid = fs::metadata(&dir).unwrap().uid();
    run(&Station::detect(&dir, uid).unwrap(), &dir);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reset_forgets_every_profile_and_disconnects_loaded_networks() {
    fixture("reset-all", |s, dir| {
        let mut defaults = Preferences::default();
        defaults.setup_pending = true;
        let path = dir.join("wpa_supplicant.conf");
        let selected = dir.join("wifi.conf");
        let original = "country=US\nnetwork={\nssid=\"first\"\nkey_mgmt=NONE\n}\nnetwork = {\nssid=\"hidden\"\nkey_mgmt=WPA-EAP\ndisabled=1\n}\n";
        fs::write(&path, original).unwrap();
        fs::write(&selected, "ssid=first\nother=keep\n").unwrap();
        let held = File::open(dir.join("wifi.lock")).unwrap();
        held.try_lock().unwrap();
        let error = reset_session(s, &path, dir, &defaults, || Ok(())).unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(held);
        assert!(reset_session(s, &path, dir, &defaults, || Err("write failed".into())).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert_eq!(
            fs::read_to_string(&selected).unwrap(),
            "ssid=first\nother=keep\n"
        );
        assert!(!dir.join("wifi.pending").exists());
        reset_session(s, &path, dir, &defaults, || defaults.save(dir)).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "country=US\n");
        assert_eq!(fs::read_to_string(&selected).unwrap(), "other=keep\n");
        assert!(s.needs_resume());
    });
}

#[test]
fn reset_refuses_unrecoverable_files_before_touching_the_selected_network() {
    fixture("invalid-reset", |s, dir| {
        let defaults = Preferences::default();
        let path = dir.join("wpa_supplicant.conf");
        let selected = dir.join("wifi.conf");
        fs::write(&selected, "ssid=first\n").unwrap();
        let original = fs::metadata(&selected).unwrap().ino();
        for malformed in [
            "network={\nssid=\"first\"\n".to_owned(),
            "network={\nnetwork={\n}\npsk=\"leftover\"\n}\n".to_owned(),
            "#".repeat(32_769),
        ] {
            fs::write(&path, &malformed).unwrap();
            assert!(reset_session(s, &path, dir, &defaults, || panic!("unexpected save")).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), malformed);
            assert_eq!(fs::metadata(&selected).unwrap().ino(), original);
            assert!(!dir.join("wifi.pending").exists());
        }
    });
}

#[test]
fn panel_restart_finishes_reset_before_radio_cleanup() {
    fixture("warm-reset", |s, dir| {
        let path = dir.join("wpa_supplicant.conf");
        fs::write(&path, "country=US\nnetwork={\nssid=\"saved\"\n}\n").unwrap();
        let mut defaults = Preferences::default();
        defaults.setup_pending = true;
        defaults.co2_calibration_run = 27;
        let interrupted = std::panic::catch_unwind(|| {
            let _ = reset_session(s, &path, dir, &defaults, || panic!("panel stopped"));
        });
        assert!(interrupted.is_err());
        assert!(reset::pending(dir).unwrap());
        assert_eq!(fs::read(dir.join("wifi.pending")).unwrap(), b"reset");
        fs::write(dir.join("wifi.pending"), "forget 1").unwrap();
        assert!(recover_session(s, dir, &path).is_err());
        assert!(reset::pending(dir).unwrap());
        fs::write(dir.join("wifi.pending"), "reset").unwrap();
        recover_session(s, dir, &path).unwrap();
        assert!(!reset::pending(dir).unwrap());
        assert_eq!(Preferences::load_station(dir, "").unwrap(), defaults);
        assert_eq!(fs::read(&path).unwrap(), b"country=US\n");
        assert!(s.needs_resume());
    });
}

#[test]
fn reset_requires_compatible_supervisor_and_confirmed_installation() {
    fixture("reset-support", |_, dir| {
        let version = Some(device_paths::RESET_MARKER.as_ref());
        for other in [None, Some(".reset-v0".as_ref())] {
            assert_eq!(
                check_reset_support(other, dir).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        }
        for name in ["install", "trial"] {
            fs::write(dir.join(name), []).unwrap();
            assert_eq!(
                check_reset_support(version, dir).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            fs::remove_file(dir.join(name)).unwrap();
        }
        check_reset_support(version, dir).unwrap();
    });
}
