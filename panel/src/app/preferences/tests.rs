use super::*;

#[test]
fn station_rejects_non_private_profile_even_with_valid_json() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("station-private-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("display.json");
    Preferences::default().save(&dir).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let result = Preferences::load_station(&dir, "");
    fs::remove_dir_all(&dir).unwrap();
    assert!(result.is_err());
}

#[test]
fn cold_start_keeps_display_and_archive_offsets_together_without_overwriting_bad_data() {
    use air_offsets::CO2;
    use std::os::unix::fs::symlink;
    let dir = std::env::temp_dir().join(format!("station-start-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("display.json");
    let ini = "[sensors]\nvalue_offset_7=37";
    let start = || Preferences::station_start(&dir, ini);
    let (first, writable) = start();
    assert!(first.setup_pending && writable);
    assert_eq!(first.offsets.0[CO2].milli, 37_000);

    let mut saved = Preferences::default();
    saved.offsets.0[CO2].milli = 100_000;
    saved.save(&dir).unwrap();
    assert_eq!(start(), (saved, true));
    let full = serde_json::to_value(saved).unwrap();
    let check = |data: &[u8], milli| {
        fs::write(&file, data).unwrap();
        let (prefs, writable) = start();
        assert!(!writable && !prefs.setup_pending);
        assert_eq!(prefs.offsets.0[CO2].milli, milli);
        assert_eq!(prefs.offsets, profile::offsets(Some(data)));
        assert_eq!(fs::read(&file).unwrap(), data);
    };
    for key in [
        "version",
        "automatic",
        "manual",
        "saver",
        "saver_min",
        "adapter_min",
        "battery_min",
        "night",
        "from",
        "to",
    ] {
        let mut damaged = full.clone();
        damaged.as_object_mut().unwrap().remove(key);
        check(damaged.to_string().as_bytes(), 0);
    }
    for (key, bad) in [
        ("manual", 19),
        ("saver", 3),
        ("saver_min", 8),
        ("adapter_min", 0),
        ("battery_min", 1),
        ("from", 1440),
        ("to", 1441),
    ] {
        let mut damaged = full.clone();
        damaged[key] = bad.into();
        check(damaged.to_string().as_bytes(), 0);
    }
    check(b"{", 0);
    let mut unknown = full;
    unknown["locale"] = "future".into();
    check(unknown.to_string().as_bytes(), 100_000);

    saved.save(&dir).unwrap();
    let alias = dir.join("alias");
    fs::hard_link(&file, &alias).unwrap();
    let inaccessible = || {
        let (prefs, writable) = start();
        assert!(!writable && !prefs.setup_pending);
        assert_eq!(prefs.offsets, Default::default());
    };
    inaccessible();
    fs::remove_file(&file).unwrap();
    symlink(&alias, &file).unwrap();
    inaccessible();
    fs::remove_file(&alias).unwrap();
    inaccessible();
    fs::remove_file(&file).unwrap();
    assert!(std::process::Command::new("mkfifo")
        .args(["-m", "600"])
        .arg(&file)
        .status()
        .unwrap()
        .success());
    inaccessible();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tvoc_percentage_survives_reload_and_a_v1_reader_sees_a_neutral_offset() {
    let mut prefs = Preferences::default();
    prefs.offsets.0[1] = air_offsets::Adjustment {
        milli: -12_500,
        percent: true,
    };
    prefs.offsets.0[2].milli = 20_000;
    let mut json = serde_json::to_value(prefs).unwrap();
    let old: [air_offsets::Adjustment; 5] =
        serde_json::from_value(json["offsets"].clone()).unwrap();
    assert_eq!(old[1], air_offsets::Adjustment::default());
    assert_eq!(old[2], prefs.offsets.0[2]);
    let current: Preferences = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(current, prefs);
    json["offsets"][1]["milli"] = serde_json::json!(500);
    assert!(serde_json::from_value::<Preferences>(json).is_err());
}

#[test]
fn own_file_round_trip_and_invalid_data() {
    let root = std::env::temp_dir().join(format!("air-display-profile-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let vendor="auto_brightness=false\nbrightness_value=341\nnight_start_minutes=1300\nscreen_saver_interval=1\nscreen_off_charging_interval=7\n";
    let mut p = Preferences::load(&root, vendor).unwrap();
    assert!(!p.automatic);
    assert_eq!(
        (p.manual, p.from, p.saver_min, p.adapter_min),
        (341, 1300, 1, NEVER)
    );
    p.save(&root).unwrap();
    p.manual = 801;
    p.to = 150;
    for locale in crate::locale::Locale::ALL {
        p.locale = locale;
        p.save(&root).unwrap();
        assert_eq!(Preferences::load(&root, "").unwrap(), p);
    }
    p.manual = 0;
    assert!(p.save(&root).is_err());
    assert_eq!(Preferences::load(&root, "").unwrap().manual, 801);
    fs::write(root.join("display.json"), "{").unwrap();
    assert!(Preferences::load(&root, "").is_err());
    fs::remove_file(root.join("display.json")).unwrap();
    fs::remove_dir(root).unwrap();
}
#[test]
fn location_uses_an_optional_stable_key_in_the_private_profile() {
    use crate::location::Selection;
    let root = std::env::temp_dir().join(format!("air-display-location-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let vendor = "[datetime]
timezone_auto=Asia/Tokyo
[location]
city=Europe/Paris
";
    let mut prefs = Preferences::load(&root, vendor).unwrap();
    let clock = prefs.clock;
    assert_eq!(prefs.location.key(), None);
    prefs.location = Selection::from_key("Pacific/Majuro");
    prefs.save(&root).unwrap();
    let path = root.join("display.json");
    let mut data: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(data["location"], "Pacific/Majuro");
    assert_eq!(Preferences::load(&root, vendor).unwrap(), prefs);

    prefs.location = Selection::default();
    for location in [
        Some(serde_json::Value::Null),
        Some("Future/Unknown".into()),
        None,
    ] {
        let fields = data.as_object_mut().unwrap();
        if let Some(value) = location {
            fields.insert("location".into(), value);
        } else {
            fields.remove("location");
        }
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(Preferences::load(&root, vendor).unwrap(), prefs);
    }
    prefs.save(&root).unwrap();
    let restored = Preferences::load(&root, vendor).unwrap();
    assert_eq!(restored.location.key(), None);
    assert_eq!(restored.clock, clock);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn sensor_requests_keep_their_numbers_through_a_save_and_a_reset() {
    let mut p = Preferences::default();
    for enabled in [false, true, true, false, true] {
        p.pm25.set_enabled(enabled);
    }
    p.request_co2_calibration();
    p.withdraw_co2_calibration();
    p.request_co2_calibration();
    // The station has accepted runs that the lost profile did not know.
    p.request_tvoc_reset(7);
    p.request_tvoc_reset(7);
    let runs = |p: &Preferences| (p.pm25.run, p.co2_calibration_run, p.tvoc_reset_run);
    assert_eq!(runs(&p), (2, 2, 9));
    assert!(p.co2_calibrate);

    let dir = std::env::temp_dir().join(format!("sensor-requests-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    p.save(&dir).unwrap();
    let loaded = Preferences::load_station(&dir, "");
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(loaded.unwrap(), p);

    let mut defaults = Preferences::default();
    defaults.carry_runs(&p);
    assert_eq!(runs(&defaults), runs(&p));
    assert!(!defaults.co2_calibrate);
}
