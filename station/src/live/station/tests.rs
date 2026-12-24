use super::*;
const NOW: u64 = 1_797_336_000;

#[test]
fn setup_resumes_before_profile_commit_and_leaves_running_station_untouched() {
    crate::supervisor::shutdown::fixture("setup-resume", |_, dir| {
        let path = dir.join("history.sqlite3");
        let ini = format!("co2_type=2\n[tvoc]\nrestore_timestamp={NOW}\nbaseline=ab62ff09");
        fs::write(&path, []).unwrap();
        // Power loss after file creation, then again after importing one seed.
        let db = Archive::open(&path).unwrap();
        db.put("heat", "previous seed").unwrap();
        drop(db);
        let mut db = Archive::open(&path).unwrap();
        assert_eq!(db.get("profile").unwrap(), None);
        provision(&db, &ini, NOW, || panic!("seed already imported")).unwrap();
        assert_eq!(
            db.get("profile").unwrap().as_deref(),
            Some(profile(Co2::S8))
        );
        assert_eq!(db.get("heat").unwrap().as_deref(), Some("previous seed"));
        let value = db.get("baseline").unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Baseline>(&value).unwrap().value,
            "ab62ff09"
        );
        db.accept(NOW * 1000, [Some(630.), None, None, None])
            .unwrap();
        db.checkpoint().unwrap();
        // A missing seed on a provisioned station must stay missing.
        db.connection()
            .execute("DELETE FROM state WHERE key='baseline'", [])
            .unwrap();
        drop(db);
        let bytes = fs::read(&path).unwrap();
        let db = Archive::open(&path).unwrap();
        provision(&db, &ini, NOW, || panic!("already provisioned")).unwrap();
        assert!(db.has_history());
        drop(db);
        assert_eq!(fs::read(&path).unwrap(), bytes);
    });
}

#[test]
fn setup_rejects_another_profile_or_unclaimed_measurements() {
    crate::supervisor::shutdown::fixture("setup-conflict", |_, dir| {
        let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        db.accept(NOW * 1000, [Some(650.), None, None, None])
            .unwrap();
        db.checkpoint().unwrap();
        assert!(provision(&db, "co2_type=2", NOW, || None).is_err());
        assert_eq!(db.get("profile").unwrap(), None);
        db.put("profile", "another board").unwrap();
        assert!(provision(&db, "co2_type=2", NOW, || None).is_err());
        assert_eq!(db.get("profile").unwrap().as_deref(), Some("another board"));
    });
}

#[test]
fn a_damaged_history_does_not_stop_the_supervisor() {
    crate::supervisor::shutdown::fixture("damaged-ready", |_, dir| {
        let path = dir.join("history.sqlite3");
        let check = || ready(&path, || Archive::open(&path).map(Some), Co2::S8);
        for bytes in [vec![], vec![0; 40], vec![0xa5; 8192]] {
            fs::write(&path, &bytes).unwrap();
            check().unwrap();
            // Only the collector may change the file.
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        fs::remove_file(&path).unwrap();
        // The setup has not finished, or the board is another one.
        assert!(check().is_err());
        let db = Archive::open(&path).unwrap();
        db.put("profile", profile(Co2::Scd30)).unwrap();
        assert!(check().is_err());
        db.put("profile", profile(Co2::S8)).unwrap();
        check().unwrap();
        assert!(ready(&path, || Ok(None), Co2::S8).is_err());
    });
}

fn baseline(value: &str, age: u64) -> Baseline {
    Baseline {
        saved_s: NOW - age,
        value: value.to_owned(),
    }
}

#[test]
fn heat_restoration_checks_sample_age_and_range() {
    let saved = |basic| {
        serde_json::to_string(&(
            NOW,
            trh::Heat {
                basic,
                ..Default::default()
            },
        ))
        .unwrap()
    };
    let data = saved(1.25);
    assert_eq!(
        restored_heat(Some(&data), NOW + 1799).0.unwrap().1.basic,
        1.25
    );
    assert!(restored_heat(Some(&data), NOW + 1800).0.is_none());
    assert!(restored_heat(Some(&data), NOW - 1).0.is_none());
    assert!(restored_heat(Some(&saved(99999.)), NOW).0.is_none());
    assert!(restored_heat(Some("bad data"), NOW).0.is_none());
}

#[test]
fn first_sample_rechecks_age_and_primes_the_filter_once_per_elapsed_second() {
    let heat = trh::Heat {
        basic: 0.9,
        brightness: 0.42,
        cpu_load: 0.07,
        ..Default::default()
    };
    let saved = serde_json::to_string(&(NOW, heat)).unwrap();
    let raw = trh::decode("24755,28985").unwrap();
    let panel = trh::DeviceState {
        screen_on: false,
        brightness: 0,
        cpu_load: 0,
        charging: false,
        current_ma: 4190,
        wifi: false,
    };
    for time in [None, Some((NOW - 1) * 1000), Some((NOW + 1800) * 1000)] {
        let mut seed = restored_heat(Some(&saved), NOW);
        assert!(seed.take_filter(time, raw, panel).is_none());
        assert!(seed.take_filter(Some(NOW * 1000), raw, panel).is_none());
    }
    for seconds in [0, 1, 19, 20, 61, 1799] {
        let mut seed = restored_heat(Some(&saved), NOW);
        let ms = Some((NOW + seconds) * 1000 + 999);
        let (mut resumed, age) = seed.take_filter(ms, raw, panel).unwrap();
        assert_eq!(age, seconds);
        assert!(seed.take_filter(ms, raw, panel).is_none());
        let mut reference = trh::Filter::new(heat);
        for _ in 0..seconds {
            reference.update(raw, panel);
        }
        if seconds > 0 {
            assert!(resumed.heat().brightness < heat.brightness);
            assert!(resumed.heat().cpu_load < heat.cpu_load);
        }
        // A change in the next sample exposes an incorrect moving window
        // even if the final heat components alone appear identical.
        for sample in [raw, trh::decode("27755,32000").unwrap()] {
            assert_eq!(
                resumed.update(sample, panel),
                reference.update(sample, panel)
            );
        }
    }
}

#[test]
fn stale_future_and_corrupt_baselines_are_rejected() {
    assert!(baseline("ab62ff09", 604799).valid(NOW));
    assert!(!baseline("ab62ff09", 604800).valid(NOW));
    assert!(!baseline("ab62ff09", 0).valid(NOW - 1));
    for text in [
        "00000000",
        "FFFFFFFF",
        "ab62ff0",
        "0x11223344",
        "1234Z678",
        "abcd\n123",
    ] {
        assert!(!baseline(text, 10).valid(NOW));
    }
}

#[test]
fn only_autonomous_boot_can_start_without_a_date_and_skips_both_seeds() {
    crate::supervisor::shutdown::fixture("rtc-start", |_, dir| {
        let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let at = NOW * 1000;
        db.accept(at, [Some(630.), None, None, None]).unwrap();
        db.put(
            "baseline",
            &serde_json::to_string(&baseline("ab62ff09", 10)).unwrap(),
        )
        .unwrap();
        db.put(
            "heat",
            &serde_json::to_string(&(
                NOW,
                trh::Heat {
                    basic: 1.25,
                    ..Default::default()
                },
            ))
            .unwrap(),
        )
        .unwrap();
        let mode = Boot::Appliance { rtc_failed: false };
        for wall in [None, Some(0), Some(at - 1), Some(u64::MAX)] {
            assert!(Clock::start(&db, wall, &Boot::Strict).is_none());
            let clock = Clock::start(&db, wall, &mode).unwrap();
            assert_eq!(clock.confirmed_seconds(), None);
        }
        let mut clock = Clock::start(&db, Some(at), &Boot::Appliance { rtc_failed: true }).unwrap();
        for tick in [2000, 4000, 6000] {
            assert_eq!(clock.sample(&db, tick, Some(at + tick)).ms, 0);
        }
        let seed = startup_seed(&db, clock.confirmed_seconds()).unwrap();
        assert!(seed.baseline.is_none());
        assert!(seed.heat.0.is_none());
        let corrected = at + 60000;
        assert_eq!(clock.sample(&db, 8000, Some(corrected)).ms, 0);
        assert!(clock.sample(&db, 10000, Some(corrected + 2000)).trusted);
        for mode in [mode, Boot::Strict] {
            let ordinary = Clock::start(&db, Some(at), &mode).unwrap();
            let seed = startup_seed(&db, ordinary.confirmed_seconds()).unwrap();
            assert_eq!(seed.heat.0.unwrap().1.basic, 1.25);
            assert_eq!(seed.baseline.unwrap().1, Duration::from_secs(10));
        }
    });
}

#[test]
fn startup_uses_only_selected_nodes_and_checks_readback() {
    let dir = std::env::temp_dir().join(format!("init-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let bus = dir.join(VOC);
    fs::create_dir(&bus).unwrap();
    let shared = dir.join("shared");
    let co2 = dir.join("co2");
    let iaq = bus.join("iaq_init");
    let value = bus.join("iaq_baseline");
    for path in [&shared, &co2, &iaq, &value] {
        fs::write(path, "").unwrap();
    }
    assert_eq!(
        initialize(&shared, Co2::S8, &co2, &dir, None).unwrap(),
        TvocStart::Initialize
    );
    assert!(fs::read(&value).unwrap().is_empty());
    for path in [&shared, &co2, &iaq] {
        assert_eq!(fs::read(path).unwrap(), b"1\n");
    }
    assert_eq!(
        initialize(
            &shared,
            Co2::S8,
            &co2,
            &dir,
            Some((baseline("1234abcd", 10), Duration::from_secs(10)))
        )
        .unwrap(),
        TvocStart::Prepare(Duration::from_secs(720))
    );
    assert_eq!(fs::read(&value).unwrap(), b"1234abcd\n");
    // Simulate a driver returning more bytes than the expected value.
    fs::write(&value, "unexpected-response").unwrap();
    assert_eq!(
        initialize(
            &shared,
            Co2::S8,
            &co2,
            &dir,
            Some((baseline("1234abcd", 10), Duration::from_secs(10)))
        )
        .unwrap(),
        TvocStart::Initialize
    );
    for path in [&shared, &co2, &iaq, &value] {
        fs::remove_file(path).unwrap();
    }
    assert!(initialize(&shared, Co2::S8, &co2, &dir, None).is_err());
    fs::remove_dir(bus).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn scd30_archive_cannot_be_reused_as_s8_or_vice_versa() {
    crate::supervisor::shutdown::fixture("co2-profile", |_, dir| {
        for (kind, ini, other) in [
            (Co2::Scd30, "co2_type=1", "co2_type=2"),
            (Co2::S8, "co2_type=2", "co2_type=1"),
        ] {
            let db = Archive::open(&dir.join(kind.name())).unwrap();
            provision(&db, ini, NOW, || None).unwrap();
            assert!(provision(&db, other, NOW, || None).is_err());
            assert_eq!(db.get("profile").unwrap().as_deref(), Some(profile(kind)));
        }
    });
}

#[test]
fn early_board_starts_without_s8_power_control() {
    crate::supervisor::shutdown::fixture("scd30-start", |_, dir| {
        let d = dir.join("3-0061");
        fs::create_dir(&d).unwrap();
        fs::write(d.join("name"), "co2_scd30").unwrap();
        for attr in [
            "set_interval",
            "triggle_measure",
            "ready_status",
            "read_data",
            "co2",
        ] {
            fs::write(d.join(format!("scd30_{attr}")), "").unwrap();
        }
        let sensor = dir.join("pwm-sensor");
        fs::write(&sensor, "").unwrap();
        fs::create_dir_all(dir.join(VOC)).unwrap();
        fs::write(dir.join(VOC).join("iaq_init"), "").unwrap();
        let s8_power = dir.join("pwm-co2");
        initialize(&sensor, Co2::Scd30, &s8_power, dir, None).unwrap();
        assert!(!s8_power.exists());
        assert_eq!(
            fs::read_to_string(d.join("scd30_triggle_measure")).unwrap(),
            "1\n"
        );
    });
}
