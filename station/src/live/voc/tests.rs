use super::*;
use crate::supervisor::shutdown::fixture;
use serde_json::json;

const AT: u64 = 1_797_336_000_000;
const POINT: Values = [Some(800.), Some(25.), Some(50.), Some(210.)];

#[test]
fn stock_formula_uses_mg_per_cubic_metre() {
    for (c, rh, mg) in [
        (-20., 100., 1078),
        (0., 100., 4849),
        (15., 0., 0),
        (20., 50., 8621),
        (25., 50., 11484),
        (25.9, 37.3, 9010),
        (50., 100., 82785),
    ] {
        assert_eq!(absolute_humidity(c, rh), Some(mg));
    }
    for (c, rh) in [(99999., 10.), (20., 99999.), (f32::NAN, 1.), (10., -1.)] {
        assert!(absolute_humidity(c, rh).is_none());
    }
}

#[test]
fn version_gate_and_humidity_write_failures_do_not_mask_measurements() {
    fixture("voc-compensate", |_, dir| {
        let node = dir.join(hardware::VOC);
        fs::create_dir(&node).unwrap();
        let version = node.join("featureset_version");
        let humidity = node.join("absolute_humidity");
        fs::write(node.join("iaq_measure"), "tvoc 250\n").unwrap();
        for v in [None, Some("31"), Some("0x22"), Some("32"), Some("34\n")] {
            if let Some(text) = v {
                fs::write(&version, text).unwrap();
            }
            fs::write(&humidity, "").unwrap();
            let mut gas = Sensor::new(dir, TvocStart::Prepare(Duration::ZERO));
            let read = |gas: &mut Sensor| assert_eq!(gas.read().unwrap().ppb, 200.);
            let mut incomplete = POINT;
            incomplete[2] = None;
            gas.compensate_next(incomplete);
            read(&mut gas);
            assert_eq!(fs::read(&humidity).unwrap(), b"");
            gas.compensate_next(POINT);
            let expected = match v {
                Some("32" | "34\n") => Humidity::Waiting,
                Some("31") => Humidity::Unsupported,
                _ => Humidity::VersionUnknown,
            };
            assert_eq!(gas.humidity, expected);
            read(&mut gas);
            if matches!(v, Some("32" | "34\n")) {
                assert_eq!(gas.humidity, Humidity::Written(11484));
                assert_eq!(fs::read(&humidity).unwrap(), b"11484\n");
                fs::remove_file(&humidity).unwrap();
                read(&mut gas);
                assert_eq!(gas.humidity, Humidity::WriteFailed(11484));
                assert!(!humidity.exists());
                read(&mut gas);
                assert_eq!(gas.humidity_failures, 2);
                fs::write(&humidity, "").unwrap();
                gas.compensate_next([None; 4]);
                read(&mut gas);
                assert_eq!(gas.humidity, Humidity::Written(11484));
                assert_eq!(gas.humidity_failures, 2);
                assert_eq!(fs::read(&humidity).unwrap(), b"11484\n");
            } else {
                assert_eq!(gas.humidity, expected);
                assert_eq!(gas.humidity_failures, 0);
                assert!(fs::read(&humidity).unwrap().is_empty());
            }
        }
    });
}

#[test]
fn due_baseline_waits_for_confirmed_time_without_stopping_compensation() {
    fixture("voc-clock", |_, dir| {
        let node = dir.join(hardware::VOC);
        fs::create_dir(&node).unwrap();
        fs::write(node.join("featureset_version"), "34").unwrap();
        fs::write(node.join("iaq_baseline"), "1234abcd").unwrap();
        let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let mut gas = Sensor::new(dir, TvocStart::Prepare(Duration::ZERO));
        gas.compensate_next(POINT);
        gas.check_baseline(&db, None, HOUR, true).unwrap();
        assert_eq!(gas.last_humidity, Some(11484));
        assert!(db.get("baseline").unwrap().is_none());
        gas.check_baseline(&db, Some(AT), HOUR + Duration::from_secs(2), true)
            .unwrap();
        let data: serde_json::Value =
            serde_json::from_str(&db.get("baseline").unwrap().unwrap()).unwrap();
        assert_eq!(data["saved_s"], AT / 1000);
    });
}

#[test]
fn cold_start_without_clock_qualifies_locally_then_reads_again_for_storage() {
    fixture("voc-undated", |_, dir| {
        let node = dir.join(hardware::VOC);
        fs::create_dir(&node).unwrap();
        let path = node.join("iaq_baseline");
        let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let mut sensor = Sensor::new(dir, TvocStart::Initialize);
        fs::write(&path, "1234abcd").unwrap();
        // The baseline timer is independent of the current iaq_measure.
        sensor.check_baseline(&db, None, 4 * HOUR, false).unwrap();
        assert_eq!(sensor.progress(4 * HOUR), Progress::Ready);
        assert!(db.get("baseline").unwrap().is_none());
        fs::write(&path, "aabb0001").unwrap();
        sensor
            .check_baseline(&db, Some(AT), 4 * HOUR + Duration::from_secs(2), true)
            .unwrap();
        let b: serde_json::Value =
            serde_json::from_str(&db.get("baseline").unwrap().unwrap()).unwrap();
        assert_eq!(b, json!({"value":"aabb0001","saved_s":AT/1000}));
    });
}

#[test]
fn storage_error_does_not_undo_driver_readiness_or_change_the_previous_baseline() {
    fixture("voc-store-error", |_, dir| {
        let node = dir.join(hardware::VOC);
        fs::create_dir(&node).unwrap();
        let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let previous = r#"{"value":"abcdef12","saved_s":1577836800}"#;
        db.put("baseline", previous).unwrap();
        db.connection()
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        let mut sensor = Sensor::new(dir, TvocStart::Initialize);
        fs::write(node.join("iaq_baseline"), "1234abcd").unwrap();
        assert!(sensor
            .check_baseline(&db, Some(AT), 4 * HOUR, true)
            .is_err());
        assert_eq!(sensor.progress(4 * HOUR), Progress::Ready);
        assert_eq!(db.get("baseline").unwrap().as_deref(), Some(previous));
        db.connection()
            .execute_batch("PRAGMA query_only=OFF")
            .unwrap();
        sensor
            .check_baseline(&db, Some(AT + 3600000), 5 * HOUR, true)
            .unwrap();
        assert!(db.get("baseline").unwrap().unwrap().contains("1234abcd"));
    });
}

#[test]
fn hourly_baseline_only_after_ready_preserves_previous_on_failure() {
    fixture("voc-baseline", |_, dir| {
        let node = dir.join(hardware::VOC);
        fs::create_dir(&node).unwrap();
        let path = node.join("iaq_baseline");
        let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let mut sensor = Sensor::new(dir, TvocStart::Prepare(Duration::from_secs(720)));
        assert_eq!(
            sensor.progress(Duration::from_secs(719)),
            Progress::Preparing {
                left: Duration::from_secs(1),
                total: Duration::from_secs(720)
            }
        );
        assert_eq!(sensor.progress(Duration::from_secs(720)), Progress::Ready);
        let mut update = |s, values: Values| {
            sensor.check_baseline(
                &db,
                Some(AT + s * 1000),
                Duration::from_secs(s),
                values[3].is_some(),
            )
        };
        fs::write(&path, "0xAB62ff09\n").unwrap();
        update(3599, POINT).unwrap();
        update(3600, [None; 4]).unwrap();
        assert!(db.get("baseline").unwrap().is_none());
        update(3602, POINT).unwrap();
        let good = db.get("baseline").unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&good).unwrap(),
            json!({"value":"ab62ff09","saved_s":AT/1000+3602})
        );
        fs::write(&path, "0x0xab62ff09\n").unwrap();
        update(7201, POINT).unwrap();
        assert!(update(7202, POINT).is_err());
        fs::write(&path, "ffffffff\n").unwrap();
        assert!(update(10802, POINT).is_err());
        assert_eq!(db.get("baseline").unwrap(), Some(good));
        fs::write(&path, "1234abcd\n").unwrap();
        update(14402, POINT).unwrap();
        assert_eq!(sensor.progress(4 * HOUR), Progress::Ready);
        drop(db);
        let reopened = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let latest = reopened.get("baseline").unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&latest).unwrap(),
            json!({"value":"1234abcd","saved_s":AT/1000+14402})
        );
        let mut cold = Sensor::new(dir, TvocStart::Initialize);
        fs::write(&path, "c001beef\n").unwrap();
        cold.check_baseline(&reopened, Some(AT + 20_000_000), 3 * HOUR, true)
            .unwrap();
        assert_eq!(reopened.get("baseline").unwrap(), Some(latest.clone()));
        assert!(cold
            .check_baseline(&reopened, Some(1000), 4 * HOUR, true)
            .is_err());
        assert_eq!(reopened.get("baseline").unwrap(), Some(latest));
        cold.check_baseline(&reopened, Some(AT + 28_000_000), 5 * HOUR, true)
            .unwrap();
        assert!(reopened
            .get("baseline")
            .unwrap()
            .unwrap()
            .contains("c001beef"));
    });
}

#[test]
fn reset_request_reads_only_version_one_profiles() {
    let parse = |s: &str| reset_request(Some(s.as_bytes()));
    assert_eq!(parse(r#"{"version":1,"tvoc_reset_run":3}"#), Some(3));
    assert_eq!(parse(r#"{"version":1}"#), Some(0));
    assert_eq!(parse(r#"{"version":2,"tvoc_reset_run":3}"#), None);
    assert_eq!(parse("not json"), None);
    assert_eq!(reset_request(None), None);
}

#[test]
fn reset_runs_adopt_first_and_lower_runs_and_survive_restart() {
    fixture("voc-reset-runs", |_, dir| {
        let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let saved = r#"{"value":"abcdef12","saved_s":1577836800}"#;
        db.put("baseline", saved).unwrap();
        let mut runs = ResetRuns::load(&db).unwrap();
        assert!(!runs.take(&db, None).unwrap());
        // The first run seen is the panel's current counter, not a request.
        assert!(!runs.take(&db, Some(4)).unwrap());
        assert!(!runs.take(&db, Some(4)).unwrap());
        assert_eq!(db.get("baseline").unwrap().as_deref(), Some(saved));
        // Lost panel preferences start again from zero.
        assert!(!runs.take(&db, Some(0)).unwrap());
        assert_eq!(runs.applied(), Some(0));
        assert!(runs.take(&db, Some(1)).unwrap());
        assert!(db.get("baseline").unwrap().is_none());
        // A restart neither repeats the reset nor loses a later one.
        let mut runs = ResetRuns::load(&db).unwrap();
        assert_eq!(runs.applied(), Some(1));
        assert!(!runs.take(&db, Some(1)).unwrap());
        assert!(runs.take(&db, Some(2)).unwrap());
    });
}

#[test]
fn reset_repeats_iaq_init_after_900_s_and_reads_after_four_hours() {
    fixture("voc-reset", |_, dir| {
        let node = dir.join(hardware::VOC);
        fs::create_dir(&node).unwrap();
        fs::write(node.join("iaq_baseline"), "1234abcd").unwrap();
        let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let mut sensor = Sensor::new(dir, TvocStart::Prepare(Duration::ZERO));
        let from = 2 * HOUR;
        assert_eq!(sensor.progress(from), Progress::Ready);
        sensor.reset(from);
        assert_eq!(sensor.progress(from), Progress::Initializing(RESET_TOTAL));
        assert!(!sensor.clean_due(from + Duration::from_secs(899)));
        assert!(sensor.clean_due(from + RESET_CLEAN));
        assert!(!sensor.clean_due(from + RESET_CLEAN + Duration::from_secs(2)));
        // The hourly save waits for the end of the countdown.
        sensor
            .check_baseline(&db, Some(AT), from + 3 * HOUR, true)
            .unwrap();
        assert!(db.get("baseline").unwrap().is_none());
        let end = from + RESET_TOTAL;
        assert_eq!(
            sensor.progress(end - Duration::from_secs(1)),
            Progress::Initializing(Duration::from_secs(1))
        );
        sensor.check_baseline(&db, Some(AT), end, true).unwrap();
        assert_eq!(sensor.progress(end), Progress::Ready);
        assert!(db.get("baseline").unwrap().unwrap().contains("1234abcd"));
        // A missing node is only logged, as in SnowApp.
        clean(dir);
        fs::write(node.join("iaq_init"), "").unwrap();
        clean(dir);
        assert_eq!(fs::read(node.join("iaq_init")).unwrap(), b"1\n");
    });
}
