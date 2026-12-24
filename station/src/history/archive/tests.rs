use super::*;
use std::fs;
mod display;
mod restart;
const T: u64 = 1_797_336_000_000;
const V: Values = [Some(860.), Some(22.4), Some(33.), None];

fn with_path(name: &str, f: impl FnOnce(&Path)) {
    let dir = std::env::temp_dir().join(format!("archive-{}-{name}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("history.sqlite3");
    f(&path);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
fn number(a: &Archive, sql: &str) -> i64 {
    a.db.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn disabling_particles_near_a_quarter_never_mixes_two_cycles() {
    for (name, off, expected, co2, pm) in [
        ("off-after", T + 1000, T - 2000, 770, Some(14)),
        ("off-before", T - 1000, T - 1000, 780, None),
        ("off-exact", T, T, 780, None),
    ] {
        with_path(name, |path| {
            let mut a = Archive::open(path).unwrap();
            let cycle = |value| [Some(value), Some(22.), Some(45.), Some(9.)];
            a.accept_with_pm(T - STEP, V, Some(8.)).unwrap();
            a.accept_with_pm(T - 2000, cycle(770.), Some(14.)).unwrap();
            a.accept_with_pm(off, cycle(780.), None).unwrap();
            if off < T {
                a.accept_with_pm(T + 1000, cycle(790.), None).unwrap();
            }
            a.checkpoint().unwrap();
            drop(a);
            let a = Archive::read_only(path).unwrap();
            let day = a.history(T + 1000, Window::Day).unwrap();
            assert_eq!(day["sensors"]["pm25"][94], 8.);
            assert_eq!(day["sensors"]["pm25"][95].as_f64(), pm.map(f64::from));
            assert_eq!(day["sensors"]["co2"][95], f64::from(co2));
            assert_eq!(
                number(
                    &a,
                    "SELECT max(observed_ms) FROM readings WHERE is_quarter=1"
                ),
                expected as i64
            );
            assert_eq!(
                number(&a, "SELECT count(*) FROM particles WHERE is_quarter=1"),
                1 + i64::from(pm.is_some())
            );
        });
    }
}

#[test]
fn profile_is_sampled_only_for_eligible_observations() {
    assert!(!quarter_candidate(T - 6001));
    assert!(quarter_candidate(T - 6000));
    assert!(quarter_candidate(T - 1));
    assert!(quarter_candidate(T));
    assert!(!quarter_candidate(T + 1));
}

#[test]
fn first_boundary_is_fresh_last_sample_not_mean_or_next_cycle() {
    with_path("edge", |path| {
        let mut a = Archive::open(path).unwrap();
        let mode: String =
            a.db.query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .unwrap();
        assert_eq!(mode, "delete");
        let mut next = V;
        next[0] = Some(930.);
        next[3] = Some(300.);
        assert!(!a.accept(T - 3900, next).unwrap());
        assert!(!a.accept(T - 1900, V).unwrap());
        assert!(a.accept(T + 100, next).unwrap());
        a.checkpoint().unwrap();
        a.put("key", "test").unwrap();
        drop(a);
        let mut a = Archive::open(path).unwrap();
        assert_eq!(a.get("key").unwrap().as_deref(), Some("test"));
        assert_eq!(
            number(
                &a,
                "SELECT count(*) FROM quarters WHERE co2=860 AND tvoc IS NULL"
            ),
            1
        );
        assert_eq!(
            number(&a, "SELECT observed_ms FROM quarters"),
            (T - 1900) as i64
        );
        assert_eq!(
            number(&a, "SELECT count(*) FROM daily WHERE sensor='tvoc'"),
            0
        );
        assert_eq!(
            number(
                &a,
                "SELECT count(*) FROM readings WHERE is_quarter=0 AND tvoc=300"
            ),
            1
        );
        assert!(a.accept(T - 1, V).is_err());
        assert_eq!(number(&a, "SELECT count(*) FROM readings"), 2);
    });
}

/// An open read transaction keeps a SHARED lock in rollback-journal mode.
fn hold_reader(path: &Path) -> Connection {
    let reader = Connection::open(path).unwrap();
    reader
        .execute_batch("BEGIN; SELECT count(*) FROM readings;")
        .unwrap();
    reader
}

#[test]
fn busy_quarter_is_retried_and_flushed_once_the_reader_finishes() {
    with_path("busy-retry", |path| {
        let mut a = Archive::open(path).unwrap();
        a.db.busy_timeout(Duration::ZERO).unwrap();
        assert!(!a.accept(T - 2000, V).unwrap());
        let reader = hold_reader(path);
        let mut next = V;
        next[0] = Some(930.);
        assert!(!a.accept(T + 1000, next).unwrap());
        assert!(a.quarter_pending());
        let err = a.checkpoint().unwrap_err();
        assert!(is_busy(&*err));
        assert!(!a.accept(T + 3000, next).unwrap());
        assert!(a.quarter_pending());
        reader.execute_batch("COMMIT").unwrap();
        assert!(a.accept(T + 5000, next).unwrap());
        assert_eq!(
            number(&a, "SELECT observed_ms FROM quarters"),
            (T - 2000) as i64
        );
        assert_eq!(number(&a, "SELECT CAST(co2 AS INTEGER) FROM quarters"), 860);
        assert!(!a.quarter_pending());
    });
}

#[test]
fn exact_busy_quarter_survives_until_the_final_checkpoint() {
    with_path("busy-exact", |path| {
        let mut a = Archive::open(path).unwrap();
        a.db.busy_timeout(Duration::ZERO).unwrap();
        let reader = hold_reader(path);
        assert!(!a.accept(T, V).unwrap());
        drop(reader);
        a.checkpoint().unwrap();
        assert_eq!(number(&a, "SELECT observed_ms FROM quarters"), T as i64);
    });
}

#[test]
fn persistent_contention_counts_as_failing_until_the_reader_leaves() {
    with_path("busy-bound", |path| {
        let mut a = Archive::open(path).unwrap();
        a.db.busy_timeout(Duration::ZERO).unwrap();
        let reader = hold_reader(path);
        for n in 0..u64::from(BUSY_RETRIES) {
            assert!(!a.accept(T + n * 2000, V).unwrap());
        }
        let err = a.accept(T + 10_000, V).unwrap_err();
        assert!(is_busy(&*err) && a.failing() && !a.quarter_pending());
        drop(reader);
        assert!(!a.accept(T + 12_000, V).unwrap());
        assert!(a.accept(T + 10_000 + RETRY_MS, V).unwrap());
        assert!(!a.failing());
        assert_eq!(number(&a, "SELECT observed_ms FROM quarters"), T as i64);
    });
}

#[test]
fn a_full_database_keeps_the_quarters_until_there_is_room() {
    with_path("full", |path| {
        let mut a = Archive::open(path).unwrap();
        let pages = number(&a, "PRAGMA page_count");
        a.db.execute_batch(&format!("PRAGMA max_page_count={pages};"))
            .unwrap();
        // Quarters fill the last pages until a write no longer fits.
        let mut n = 0;
        let error = loop {
            match a.accept(T + n * STEP, V) {
                Ok(true) => n += 1,
                other => break other.unwrap_err(),
            }
            assert!(n < 1000);
        };
        assert!(is_storage(&*error) && a.failing(), "{error}");
        assert!(!a.accept(T + (n + 1) * STEP, V).is_ok_and(|w| w));
        a.db.execute_batch(&format!("PRAGMA max_page_count={MAX_PAGES};"))
            .unwrap();
        assert!(a.accept(T + (n + 2) * STEP, V).unwrap());
        assert!(!a.failing());
        assert_eq!(number(&a, "SELECT count(*) FROM quarters"), (n + 3) as i64);
    });
}

/// Queue a day of quarters while another connection holds the database.
fn with_waiting_day(name: &str, f: impl FnOnce(&Path, Archive)) {
    with_path(name, |path| {
        let mut a = Archive::open(path).unwrap();
        a.db.busy_timeout(Duration::ZERO).unwrap();
        let other = Connection::open(path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        // Fractions take the most space, so a day needs more than one page.
        let values = [860.1, 22.4, 33.3, 9.1].map(Some);
        for n in 0..MAX_UNSAVED as u64 {
            assert!(!a.accept(T + n * STEP, values).is_ok_and(|written| written));
        }
        assert!(a.failing());
        other.execute_batch("ROLLBACK").unwrap();
        drop(other);
        f(path, a);
    });
}

#[test]
fn a_waiting_day_is_written_in_one_transaction() {
    // SQLite counts the write transactions in the header of the file.
    let writes = |path: &Path| {
        let header = fs::read(path).unwrap();
        u32::from_be_bytes(header[24..28].try_into().unwrap())
    };
    let day = MAX_UNSAVED as i64;
    with_waiting_day("day", |path, mut a| {
        let before = writes(path);
        let at = T + (day as u64 - 1) * STEP + RETRY_MS + 1000;
        assert!(a.accept(at, V).unwrap());
        assert_eq!(writes(path), before + 1);
        assert!(!a.failing());
        assert_eq!(number(&a, "SELECT count(*) FROM quarters"), day);
    });
    // On a stop the last sample goes with them.
    with_waiting_day("day-stop", |path, mut a| {
        let before = writes(path);
        a.checkpoint().unwrap();
        assert_eq!(writes(path), before + 1);
        assert_eq!(number(&a, "SELECT count(*) FROM readings"), day + 1);
    });
}

#[test]
fn a_waiting_day_that_does_not_fit_is_saved_from_the_oldest() {
    with_waiting_day("day-full", |_, mut a| {
        let pages = number(&a, "PRAGMA page_count");
        a.db.execute_batch(&format!("PRAGMA max_page_count={pages};"))
            .unwrap();
        let mut at = T + (MAX_UNSAVED as u64 - 1) * STEP + RETRY_MS + 1000;
        for saved in 1..=3 {
            assert!(a.accept(at, V).unwrap());
            assert!(a.failing());
            assert_eq!(number(&a, "SELECT count(*) FROM quarters"), saved);
            let newest = number(&a, "SELECT max(slot_ms) FROM quarters") as u64;
            assert_eq!(newest, T + (saved as u64 - 1) * STEP);
            at += 2000;
        }
        a.db.execute_batch(&format!("PRAGMA max_page_count={MAX_PAGES};"))
            .unwrap();
        assert!(a.accept(at, V).unwrap());
        assert!(!a.failing());
        let all = number(&a, "SELECT count(*) FROM quarters");
        assert_eq!(all, MAX_UNSAVED as i64);
    });
}

#[test]
fn a_waiting_quarter_is_saved_when_the_last_sample_is_refused() {
    with_path("refused", |path| {
        let mut a = Archive::open(path).unwrap();
        a.db.busy_timeout(Duration::ZERO).unwrap();
        let other = Connection::open(path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert!(!a.accept(T, V).unwrap());
        other.execute_batch("ROLLBACK").unwrap();
        a.db.execute_batch(
            "CREATE TEMP TRIGGER refuse BEFORE INSERT ON main.readings WHEN NOT NEW.is_quarter
             BEGIN SELECT RAISE(ABORT, 'full'); END",
        )
        .unwrap();
        assert!(a.checkpoint().is_err());
        assert_eq!(number(&a, "SELECT count(*) FROM quarters"), 1);
    });
}

#[test]
fn implicit_moscow_calendar_is_named_without_the_explicit_offset_field() {
    with_path("default-offset", |path| {
        let mut a = Archive::open(path).unwrap();
        a.accept(T, V).unwrap();
        let month = a.history(T, Window::Month).unwrap();
        assert_eq!(month["default_day_offset_s"], 10800);
        assert!(month.get("day_offset_s").is_none());
        let moscow = a
            .history_with_offset(T, Window::Month, Some(10800))
            .unwrap();
        assert_eq!(moscow["day_offset_s"], 10800);
        assert!(moscow.get("default_day_offset_s").is_none());
        assert_eq!(month["sensors"], moscow["sensors"]);
        assert_eq!(month["end_ms"], moscow["end_ms"]);
        let day = a.history(T, Window::Day).unwrap();
        assert!(day.get("default_day_offset_s").is_none());
    });
}

#[test]
fn independent_reader_sees_committed_points_and_empty_intervals() {
    with_path("reader", |path| {
        assert!(Archive::read_only(path).is_err());
        let mut writer = Archive::open(path).unwrap();
        let mut reader = Archive::read_only(path).unwrap();
        assert!(reader.accept(T, V).is_err());
        writer.accept(T, V).unwrap();
        writer
            .accept(T + STEP, [None, Some(24.0), None, None])
            .unwrap();
        writer
            .accept(
                T + STEP + 1000,
                [Some(999.), Some(27.), Some(36.), Some(111.)],
            )
            .unwrap();
        writer.checkpoint().unwrap();
        let day = reader.history(T + 2 * STEP, Window::Day).unwrap();
        assert_eq!(day["sensors"]["co2"].as_array().unwrap().len(), 96);
        assert_eq!(day["sensors"]["co2"][93], 860.);
        assert!(day["sensors"]["co2"][94].is_null());
        assert!(day["sensors"]["co2"][95].is_null());
        let month = reader.history(T + 2 * STEP, Window::Month).unwrap();
        assert_eq!(month["sensors"]["temperature"][29]["max"], 24.);
        assert!(month["sensors"]["tvoc"][29].is_null());
        assert!(month["sensors"]["co2"][28].is_null());
    });
}

#[test]
fn indices_use_synchronized_quarters_before_moscow_day_extrema() {
    with_path("indices", |path| {
        let mut a = Archive::open(path).unwrap();
        let midnight = (T + OFFSET) / DAY * DAY - OFFSET;
        let samples = [
            [Some(400.), Some(20.), Some(50.), None],
            [Some(1000.), Some(30.), Some(50.), None],
            // Both yield zero. Pairing daily lows/highs would yield -1 and +1.
            [Some(5000.), Some(25.), Some(23.4), None],
            [Some(934.), Some(21.), Some(32.8), None],
            [None, Some(40.), None, None],
            [None, None, Some(100.), None],
            [Some(0.), Some(51.), Some(45.), None],
        ];
        for (i, sample) in samples.into_iter().enumerate() {
            assert!(a
                .accept(midnight - 2 * STEP + i as u64 * STEP, sample)
                .unwrap());
        }
        let now = midnight + 5 * STEP;
        a.accept(now + 100, samples[0]).unwrap();
        a.checkpoint().unwrap();
        let day = a.history(now + 100, Window::Day).unwrap();
        assert_eq!(day["sensors"].as_object().unwrap().len(), 5);
        assert_eq!(day["indices"].as_object().unwrap().len(), 2);
        for (key, tail) in [
            ("pmv", json!([-1, 2, 0, 0, null, null, null, null])),
            ("poa", json!([92, 80, 0, 81, null, null, null, null])),
        ] {
            let values = day["indices"][key].as_array().unwrap();
            assert_eq!(values.len(), 96);
            assert!(values[..88].iter().all(Value::is_null));
            assert_eq!(&values[88..], tail.as_array().unwrap());
        }
        let month = a.history(now + 100, Window::Month).unwrap();
        for (key, yesterday, today) in [
            (
                "pmv",
                json!({"min": -1, "max": 2}),
                json!({"min": 0, "max": 0}),
            ),
            (
                "poa",
                json!({"min": 80, "max": 92}),
                json!({"min": 0, "max": 81}),
            ),
        ] {
            let values = month["indices"][key].as_array().unwrap();
            assert_eq!(values.len(), 30);
            assert!(values[..28].iter().all(Value::is_null));
            assert_eq!(values[28], yesterday);
            assert_eq!(values[29], today);
        }
    });
}

#[test]
fn gaps_bad_rtc_and_duplicates_do_not_fabricate_history() {
    with_path("gap", |path| {
        let mut a = Archive::open(path).unwrap();
        assert!(a.accept(1000, V).is_err());
        assert!(a.accept(T, [Some(f32::NAN); 4]).is_err());
        assert!(a.accept(T, [Some(99999.); 4]).is_err());
        a.accept(T - 6001, V).unwrap();
        assert!(!a.accept(T + 200, V).unwrap());
        assert!(!a.accept(T + 3 * STEP + 100, V).unwrap());
        assert_eq!(number(&a, "SELECT count(*) FROM quarters"), 0);
        a.accept(T + 4 * STEP, V).unwrap();
        a.accept(T + 4 * STEP, [None; 4]).unwrap();
        assert_eq!(number(&a, "SELECT count(*) FROM quarters WHERE co2=860"), 1);
    });
}

#[test]
fn clock_reset_preserves_pm_history_and_recording_resumes_after_correction() {
    with_path("clock-reset-pm", |path| {
        let last = T + STEP;
        let recovered = last + 2 * STEP;
        let mut a = Archive::open(path).unwrap();
        assert!(a.accept_with_pm(T, V, Some(8.)).unwrap());
        assert!(a.accept_with_pm(last, V, Some(12.)).unwrap());
        drop(a);

        let mut a = Archive::open(path).unwrap();
        let before = a.history(recovered, Window::Day).unwrap();
        for reset in [1000, T, last - 1] {
            assert_eq!(
                a.accept_with_pm(reset, V, Some(99.))
                    .unwrap_err()
                    .to_string(),
                "untrusted or backwards device clock"
            );
        }
        a.checkpoint().unwrap();
        assert_eq!(a.history(recovered, Window::Day).unwrap(), before);
        assert_eq!(number(&a, "SELECT count(*) FROM readings"), 2);
        assert_eq!(number(&a, "SELECT count(*) FROM particles"), 2);

        assert!(!a.accept_with_pm(recovered - 1000, V, Some(17.)).unwrap());
        assert!(a.accept_with_pm(recovered - 2000, V, Some(99.)).is_err());
        assert!(a.accept_with_pm(recovered + 1000, V, Some(30.)).unwrap());

        let day = a.history(recovered, Window::Day).unwrap();
        let pm = day["sensors"]["pm25"].as_array().unwrap();
        assert_eq!(
            &pm[92..],
            &[json!(8.0), json!(12.0), Value::Null, json!(17.0)]
        );
        let month = a.history(recovered, Window::Month).unwrap();
        assert_eq!(
            month["sensors"]["pm25"][29],
            json!({"min": 8.0, "max": 17.0})
        );
    });
}

#[test]
fn local_midnight_splits_all_seven_columns_at_the_requested_utc_instant() {
    for seconds in [-28800_i32, 0, 20700, 20701] {
        with_path("offset", |path| {
            let mut db = Archive::open(path).unwrap();
            let midnight = (T / DAY * DAY)
                .checked_add_signed(-i64::from(seconds) * 1000)
                .unwrap();
            let first_today = midnight.div_ceil(STEP) * STEP;
            db.accept_with_pm(
                first_today - STEP,
                [Some(500.), Some(20.), Some(45.), Some(10.)],
                Some(0.),
            )
            .unwrap();
            db.accept_with_pm(
                first_today,
                [Some(600.), Some(21.), Some(40.), Some(15.)],
                Some(9.),
            )
            .unwrap();
            let reader = Archive::read_only(path).unwrap();
            let before = reader
                .history_with_offset(midnight - 1, Window::Month, Some(seconds))
                .unwrap();
            assert_eq!(before["end_ms"], midnight - DAY);
            assert_eq!(before["sensors"]["co2"][29]["max"], 500.);
            let month = reader
                .history_with_offset(first_today, Window::Month, Some(seconds))
                .unwrap();
            assert_eq!(month["day_offset_s"], seconds);
            assert_eq!(month["end_ms"], midnight);
            assert_eq!(month["start_ms"], midnight - 29 * DAY);
            for (group, key, prev, today) in [
                ("sensors", "co2", 500., 600.),
                ("sensors", "temperature", 20., 21.),
                ("sensors", "humidity", 45., 40.),
                ("sensors", "tvoc", 10., 15.),
                ("sensors", "pm25", 0., 9.),
                ("indices", "pmv", -1., 0.),
                ("indices", "poa", 90., 88.),
            ] {
                let col = &month[group][key];
                for (i, want) in [(28, prev), (29, today)] {
                    assert_eq!(col[i]["min"].as_f64(), Some(want));
                    assert_eq!(col[i]["max"].as_f64(), Some(want));
                }
            }
            assert!(reader
                .history_with_offset(first_today, Window::Day, Some(seconds))
                .is_err());
            assert!(reader
                .history_with_offset(first_today, Window::Month, Some(86400))
                .is_err());
        });
    }
}

#[test]
fn short_and_long_days_preserve_quarters_and_both_occurrences_of_a_repeated_hour() {
    const HOUR: u64 = 4 * STEP;
    for hours in [23, 25] {
        with_path("season", |path| {
            let mut a = Archive::open(path).unwrap();
            let yesterday = T + 28 * DAY;
            let today = yesterday + hours * HOUR;
            let mut starts = std::array::from_fn(|i| (T + i as u64 * DAY) / 1000);
            starts[29] = today / 1000;
            starts[30] = (today + DAY) / 1000;
            a.accept_with_pm(T - STEP, V, Some(99.)).unwrap();
            a.accept_with_pm(T, V, Some(5.)).unwrap();
            // In the autumn both 02:00 readings have distinct UTC times.
            a.accept_with_pm(
                yesterday + 2 * HOUR,
                [Some(400.), Some(20.), Some(50.), Some(90.)],
                Some(8.),
            )
            .unwrap();
            a.accept_with_pm(
                yesterday + 3 * HOUR,
                [Some(1000.), Some(30.), Some(50.), Some(10.)],
                Some(0.),
            )
            .unwrap();
            a.accept(today - STEP, [None, None, Some(85.), None])
                .unwrap();
            a.accept(today, [None, Some(15.), None, None]).unwrap();
            a.accept_with_pm(today + STEP, V, Some(77.)).unwrap();

            let data = Archive::read_only(path)
                .unwrap()
                .history_by_days(today, &starts)
                .unwrap();
            assert_eq!(data["start_ms"], T);
            assert_eq!(data["end_ms"], today);
            assert_eq!(data["day_starts_s"], json!(starts));
            assert_eq!(data.get("step_ms"), Some(&Value::Null));
            assert!(data.get("day_offset_s").is_none());
            assert!(data.get("default_day_offset_s").is_none());
            assert_eq!(data["sensors"]["pm25"][0], json!({"min":5., "max":5.}));
            assert_eq!(
                data["sensors"]["temperature"][29],
                json!({"min":15., "max":15.})
            );
            for (group, key, low, high) in [
                ("sensors", "co2", 400., 1000.),
                ("sensors", "temperature", 20., 30.),
                ("sensors", "humidity", 50., 85.),
                ("sensors", "tvoc", 10., 90.),
                ("sensors", "pm25", 0., 8.),
                ("indices", "pmv", -1., 2.),
                ("indices", "poa", 80., 92.),
            ] {
                let values = data[group][key].as_array().unwrap();
                assert_eq!(values.len(), 30);
                assert!(values[1..28].iter().all(Value::is_null));
                assert_eq!(values[28]["min"].as_f64(), Some(low));
                assert_eq!(values[28]["max"].as_f64(), Some(high));
                if key != "temperature" {
                    assert!(values[29].is_null());
                }
            }
        });
    }
}

#[test]
fn calendar_limits_include_today_but_exclude_tomorrow() {
    with_path("limits", |path| {
        let a = Archive::open(path).unwrap();
        let today = T + 29 * DAY;
        let starts = std::array::from_fn(|i| (T + i as u64 * DAY) / 1000);
        assert!(a.history_by_days(today - 1, &starts).is_err());
        assert!(a.history_by_days(today, &starts).is_ok());
        assert!(a.history_by_days(today + DAY - 1, &starts).is_ok());
        assert!(a.history_by_days(today + DAY, &starts).is_err());
        for bad in [
            0,
            starts[0],
            starts[0] + 20 * 3600 - 1,
            starts[0] + 28 * 3600 + 1,
            u64::MAX,
        ] {
            let mut invalid = starts;
            invalid[1] = bad;
            assert!(a.history_by_days(today, &invalid).is_err());
        }
        for hours in [20, 28] {
            let mut valid = starts;
            valid[1] = starts[0] + hours * 3600;
            assert!(a.history_by_days(today, &valid).is_ok());
        }
        let mut longest = std::array::from_fn(|i| T / 1000 + i as u64 * 31 * 86400 / 30);
        let now = longest[29] * 1000;
        assert!(a.history_by_days(now, &longest).is_ok());
        longest[30] += 1;
        assert!(a.history_by_days(now, &longest).is_err());
        let overflow = std::array::from_fn(|i| u64::MAX - (30 - i as u64) * 86400);
        assert!(!valid_day_starts(&overflow, None));
    });
}

#[test]
fn rolling_retention_keeps_the_first_local_day_and_legacy_moscow_extremes() {
    with_path("days", |path| {
        let mut a = Archive::open(path).unwrap();
        let midnight = (T + OFFSET) / DAY * DAY - OFFSET;
        let oldest = midnight - DAY + 2 * STEP;
        a.accept_with_pm(oldest - DAY - STEP, V, Some(99.)).unwrap();
        a.accept_with_pm(oldest - DAY, V, Some(12.)).unwrap();
        a.accept_with_pm(oldest, V, Some(7.)).unwrap();
        for day in 0..30 {
            let t = midnight + day * DAY;
            a.accept(t, V).unwrap();
            a.accept(t + STEP, [Some(987.), None, None, Some(275.)])
                .unwrap();
            a.checkpoint().unwrap();
        }
        assert_eq!(number(&a, "SELECT count(*) FROM quarters"), 62);
        for table in ["readings", "particles"] {
            assert_eq!(
                number(&a, &format!("SELECT min(slot_ms) FROM {table}")),
                (oldest - DAY) as i64
            );
        }
        let now = midnight + 29 * DAY + STEP;
        let moscow = a.history(now, Window::Month).unwrap();
        assert!(moscow.get("day_offset_s").is_none());
        assert!(moscow["sensors"]["pm25"][0].is_null());
        assert_eq!(moscow["sensors"]["co2"][0], json!({"min":860., "max":987.}));
        let earlier = a
            .history_with_offset(now, Window::Month, Some(9000))
            .unwrap();
        assert_eq!(earlier["start_ms"], oldest);
        assert_eq!(earlier["sensors"]["pm25"][0], json!({"min":7., "max":7.}));
        assert_eq!(number(&a,"SELECT count(*) FROM daily WHERE sensor='co2' AND low=860 AND high=987 AND samples=2"),30);
        assert_eq!(
            number(
                &a,
                "SELECT count(*) FROM daily WHERE sensor='tvoc' AND samples=1"
            ),
            30
        );
    });
}

#[test]
fn legacy_reader_writer_and_downgrade_do_not_mix_cycles() {
    with_path("legacy-pm", |path| {
        let mut legacy = Archive::open(path).unwrap();
        legacy.accept(T, V).unwrap();
        legacy.put("baseline", "original").unwrap();
        legacy
            .db
            .execute_batch(
                "DROP VIEW channels; DROP TABLE particles; DROP TABLE display_changes;
                 CREATE VIEW channels AS
                    SELECT slot_ms,'co2' AS sensor,co2 AS value FROM quarters UNION ALL
                    SELECT slot_ms,'temperature',temperature FROM quarters UNION ALL
                    SELECT slot_ms,'humidity',humidity FROM quarters UNION ALL
                    SELECT slot_ms,'tvoc',tvoc FROM quarters;",
            )
            .unwrap();
        drop(legacy);
        let before = fs::read(path).unwrap();
        let reader = Archive::read_only(path).unwrap();
        let day = reader.history(T, Window::Day).unwrap();
        assert_eq!(day["sensors"]["co2"][95], 860.);
        assert_eq!(day["indices"]["poa"][95], 83);
        assert_eq!(day["indices"]["pmv"][95], 0);
        let pm = day["sensors"]["pm25"].as_array().unwrap();
        assert_eq!(pm.len(), 96);
        assert!(pm.iter().all(Value::is_null));
        let display = reader
            .display_history_with_offset(T, Window::Day, None)
            .unwrap();
        assert_eq!(display["offsets_applied"], true);
        assert_eq!(display["sensors"], day["sensors"]);
        assert_eq!(display["indices"], day["indices"]);
        assert_eq!(fs::read(path).unwrap(), before);

        let mut a = Archive::open(path).unwrap();
        assert_eq!(number(&a, "PRAGMA user_version"), 1);
        assert_eq!(a.get("baseline").unwrap().as_deref(), Some("original"));
        let boundary = T + STEP;
        a.accept_with_pm(boundary - 1000, V, Some(8.5)).unwrap();
        a.accept_with_pm(boundary + 1000, V, Some(19.)).unwrap();
        a.checkpoint().unwrap();
        let day = reader.history(boundary, Window::Day).unwrap();
        assert_eq!(day["sensors"]["pm25"][95], 8.5);
        assert!(day["sensors"]["pm25"][94].is_null());
        assert_eq!(
            number(
                &a,
                "SELECT count(*) FROM particles WHERE is_quarter=0 AND value=19"
            ),
            1
        );
        // Same seven positional values and same upsert as a v1 executable.
        a.db.execute(
            "INSERT INTO readings VALUES(?,1,?,920,NULL,NULL,NULL)
                 ON CONFLICT(slot_ms,is_quarter) DO UPDATE SET
                 observed_ms=excluded.observed_ms,co2=excluded.co2
                 WHERE excluded.observed_ms > readings.observed_ms",
            [boundary, boundary],
        )
        .unwrap();
        let day = reader.history(boundary, Window::Day).unwrap();
        assert_eq!(day["sensors"]["co2"][95], 920.);
        assert!(day["sensors"]["pm25"][95].is_null());
        assert_eq!(
            number(&a, "SELECT count(*) FROM daily WHERE sensor='pm25'"),
            0
        );
    });
}

#[test]
fn particles_respect_disabled_gaps_duplicate_writes_and_extremes() {
    with_path("particles", |path| {
        let mut a = Archive::open(path).unwrap();
        for bad in [f32::NAN, f32::INFINITY, -1., 1000., 99999.] {
            assert!(a.accept_with_pm(T, V, Some(bad)).is_err());
        }
        a.accept_with_pm(T, V, Some(0.)).unwrap();
        a.accept(T, V).unwrap();
        a.accept(T + STEP, V).unwrap();
        // Same timestamp, but the PM value belongs only to a checkpoint.
        a.accept_with_pm(T + STEP, V, Some(25.)).unwrap();
        a.checkpoint().unwrap();
        a.accept_with_pm(T + 2 * STEP, V, Some(999.)).unwrap();
        a.checkpoint().unwrap();
        a.accept(T + 2 * STEP + 1, V).unwrap();
        a.checkpoint().unwrap();
        assert_eq!(number(&a, "SELECT count(*) FROM particles"), 3);
        let day = a.history(T + 2 * STEP, Window::Day).unwrap();
        let pm = &day["sensors"]["pm25"];
        assert_eq!(pm[93], 0.);
        assert!(pm[94].is_null());
        assert_eq!(pm[95], 999.);
        let month = a.history(T + 2 * STEP, Window::Month).unwrap();
        assert_eq!(
            month["sensors"]["pm25"][29],
            json!({"min":0.0, "max":999.0})
        );
        assert_eq!(
            number(&a, "SELECT samples FROM daily WHERE sensor='pm25'"),
            2
        );
    });
}

#[test]
fn failed_particle_retention_rolls_back_both_tables() {
    with_path("atomic", |path| {
        let mut a = Archive::open(path).unwrap();
        a.accept_with_pm(T, V, Some(5.)).unwrap();
        a.checkpoint().unwrap();
        a.db.execute_batch(
            "CREATE TEMP TRIGGER fail_delete BEFORE DELETE ON particles
                 BEGIN SELECT RAISE(ABORT,'simulated failure'); END;",
        )
        .unwrap();
        let next = T + 31 * DAY;
        assert!(a.accept_with_pm(next, V, Some(7.)).is_err());
        for table in ["readings", "particles"] {
            assert_eq!(number(&a, &format!("SELECT count(*) FROM {table}")), 2);
            assert_eq!(
                number(&a, &format!("SELECT max(slot_ms) FROM {table}")),
                T as i64
            );
        }
        a.db.execute_batch("DROP TRIGGER fail_delete").unwrap();
        // The refused quarter was kept and is written with its own values.
        a.accept(next + RETRY_MS, V).unwrap();
        assert_eq!(number(&a, "SELECT count(*) FROM readings"), 1);
        assert_eq!(
            number(&a, "SELECT CAST(value AS INTEGER) FROM particles"),
            7
        );
    });
}

#[test]
fn rejects_foreign_database_and_unknown_version() {
    with_path("version", |path| {
        let other = Connection::open(path).unwrap();
        other
            .execute_batch("CREATE TABLE sample(x); INSERT INTO sample VALUES(5);")
            .unwrap();
        drop(other);
        let before = fs::read(path).unwrap();
        assert!(Archive::open(path).is_err());
        assert_eq!(fs::read(path).unwrap(), before);
        fs::remove_file(path).unwrap();
        let a = Archive::open(path).unwrap();
        a.db.execute_batch("PRAGMA user_version=2").unwrap();
        drop(a);
        assert!(Archive::open(path).is_err());
    });
}

#[test]
fn stored_columns_keep_their_sensors_and_order() {
    // Databases on devices and backups store columns in this order.
    assert_eq!(CHANNELS, ["co2", "temperature", "humidity", "tvoc"]);
}
