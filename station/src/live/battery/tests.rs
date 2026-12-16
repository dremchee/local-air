use super::*;
use std::os::unix::fs::symlink;

fn fixture(name: &str, check: impl FnOnce(&Path)) {
    let root = std::env::temp_dir().join(format!("air-battery-{}-{name}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let bat = root.join("class/power_supply/battery");
    fs::create_dir_all(&bat).unwrap();
    fs::create_dir(root.join("power")).unwrap();
    fs::write(root.join("power/autosleep"), "off\n").unwrap();
    for (key, value) in [
        ("status", "Charging"),
        ("health", "Good"),
        ("present", "1"),
        ("capacity", "95"),
    ] {
        fs::write(bat.join(key), format!("{value}\n")).unwrap();
    }
    check(&root);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn preflight_checks_battery_and_fails_closed_on_missing_state() {
    fixture("status", |root| {
        let display = root.join("display.json");
        let bat = root.join("class/power_supply/battery");
        preflight(root, &display).unwrap();
        for (key, bad) in [
            ("capacity", "30"),
            ("capacity", "0"),
            ("capacity", "101"),
            ("capacity", "-1"),
            ("capacity", "abc"),
            ("health", "Overheat"),
            ("status", "Unknown"),
            ("status", "Not charging"),
            ("status", "Discharging"),
            ("present", "0"),
        ] {
            let p = bat.join(key);
            let old = fs::read(&p).unwrap();
            fs::write(&p, bad).unwrap();
            assert!(preflight(root, &display).is_err(), "{key}={bad}");
            fs::write(p, old).unwrap();
        }
        fs::write(bat.join("status"), "Full").unwrap();
        fs::write(bat.join("capacity"), "31").unwrap();
        preflight(root, &display).unwrap();
        fs::write(bat.join("status"), "Discharging").unwrap();
        assert!(!sample(root).unwrap().external);
        fs::write(bat.join("capacity"), "30").unwrap();
        assert!(sample(root).is_err());
        fs::write(bat.join("capacity"), "70").unwrap();
        fs::write(root.join("power/autosleep"), "mem").unwrap();
        assert!(sample(root).is_err());
        fs::write(root.join("power/autosleep"), "off").unwrap();
        fs::remove_file(bat.join("health")).unwrap();
        assert!(sample(root).is_err());
    });
}

#[test]
fn display_profile_rejects_enabled_corrupt_or_redirected_preferences() {
    fixture("profile", |root| {
        let path = root.join("display.json");
        preflight(root, &path).unwrap();
        for good in [
            r#"{"version":1}"#,
            r#"{"version":1,"pm25_enabled":false,"percent":true}"#,
        ] {
            fs::write(&path, good).unwrap();
            preflight(root, &path).unwrap();
        }
        for bad in [
            "",
            "[1,false]",
            "{",
            "{}",
            r#"{"version":2}"#,
            r#"{"version":1,"pm25_enabled":true}"#,
            r#"{"version":1,"pm25_enabled":null}"#,
            r#"{"version":1,"pm25_enabled":"false"}"#,
            r#"{"version":1,"pm25_enabled":false,"pm25_enabled":true}"#,
        ] {
            fs::write(&path, bad).unwrap();
            assert!(preflight(root, &path).is_err(), "{bad}");
        }
        fs::remove_file(&path).unwrap();
        let target = root.join("target");
        symlink(&target, &path).unwrap();
        assert!(preflight(root, &path).is_err());
        fs::write(target, r#"{"version":1}"#).unwrap();
        assert!(preflight(root, &path).is_err());
    });
}

#[test]
fn dev_only_exact_ticket_and_no_pm_lease() {
    fixture("guard", |root| {
        let ticket = root.join("battery.ready");
        fs::write(root.join("armed"), "").unwrap();
        assert!(guard(root, true, false).is_err());
        for bad in ["", "600", "0600", "601\n"] {
            fs::write(&ticket, bad).unwrap();
            assert!(guard(root, true, false).is_err());
        }
        fs::write(&ticket, "600\n").unwrap();
        guard(root, true, false).unwrap();
        assert!(guard(root, false, false).is_err());
        assert!(guard(root, true, true).is_err());
        for marker in ["pm25.ready", "pm25.dirty", "pm25.failed"] {
            fs::write(root.join(marker), "").unwrap();
            assert!(guard(root, true, false).is_err());
            fs::remove_file(root.join(marker)).unwrap();
        }
        fs::remove_file(root.join("armed")).unwrap();
        assert!(guard(root, true, false).is_err());
    });
}

const WALL: Sample = Sample {
    external: true,
    capacity: 95,
};
const BATTERY: Sample = Sample {
    external: false,
    capacity: 93,
};
const VALID: crate::history::archive::Values = [Some(600.), Some(21.), Some(30.), None];

#[test]
fn one_interval_from_first_discharge_not_from_worker_start() {
    let mut t = Trial::default();
    let sec = Duration::from_secs;
    assert!(!t.advance(sec(1200), WALL).unwrap());
    assert_eq!(t.deadline(), None);
    assert!(!t.advance(sec(1500), BATTERY).unwrap());
    assert!(t.cycle(VALID, [0; 3]).unwrap());
    assert_eq!(t.deadline(), Some(sec(2100)));
    assert!(!t.advance(sec(1559), BATTERY).unwrap());
    assert!(!t.cycle(VALID, [0; 3]).unwrap());
    assert!(!t.advance(sec(1560), BATTERY).unwrap());
    assert!(t.cycle(VALID, [0; 3]).unwrap());
    assert!(!t.advance(sec(2099), BATTERY).unwrap());
    assert!(t.advance(sec(2100), BATTERY).unwrap());
    assert_eq!(t.valid, [3, 3, 3, 0]);
}

#[test]
fn reconnection_checkpoints_then_reverts_to_external_only() {
    let mut t = Trial::default();
    let sec = Duration::from_secs;
    t.advance(sec(0), BATTERY).unwrap();
    t.cycle(VALID, [0; 3]).unwrap();
    assert!(!t.advance(sec(22), WALL).unwrap());
    assert!(t.cycle(VALID, [0; 3]).unwrap());
    assert_eq!(t.deadline(), None);
    assert!(!t.advance(sec(2500), WALL).unwrap());
    assert!(!t.cycle(VALID, [0; 3]).unwrap());
    assert_eq!(t.cycles, 1);
    assert!(t.advance(sec(2501), BATTERY).is_err());
}

#[test]
fn aborts_on_failed_sensor_or_invalid_timer() {
    let mut t = Trial::default();
    t.advance(Duration::from_secs(3), BATTERY).unwrap();
    assert!(t.advance(Duration::from_secs(2), BATTERY).is_err());
    for failures in [[6, 0, 0], [0, 6, 0], [0, 0, 6]] {
        assert!(t.cycle([None; 4], failures).is_err());
    }
}
