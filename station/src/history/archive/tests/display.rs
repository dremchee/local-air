use super::*;
use air_offsets::Adjustment;

fn fixed(milli: i32) -> Adjustment {
    Adjustment {
        milli,
        percent: false,
    }
}

fn relative(milli: i32) -> Adjustment {
    Adjustment {
        milli,
        percent: true,
    }
}

fn profile() -> Offsets {
    Offsets([
        fixed(-1_500),
        relative(25_000),
        relative(-25_000),
        fixed(3_500),
        fixed(900),
    ])
}

fn day(db: &Archive, now: u64) -> Value {
    db.display_history_with_offset(now, Window::Day, None)
        .unwrap()
}

#[test]
fn selected_sample_keeps_its_own_profile_and_raw_indices_across_reopen() {
    with_path("display-edge", |path| {
        let mut writer = Archive::open(path).unwrap();
        let raw = [Some(1000.), Some(22.1), Some(50.), Some(200.)];
        assert!(!writer.accept_with_pm(T - 6001, V, Some(99.)).unwrap());
        assert!(!writer
            .accept_with_offsets(T - 6000, raw, Some(10.), profile())
            .unwrap());
        assert!(writer.accept_with_pm(T + 6000, V, Some(40.)).unwrap());
        writer.checkpoint().unwrap();
        drop(writer);

        let reader = Archive::read_only(path).unwrap();
        assert_eq!(number(&reader, "SELECT count(*) FROM display_changes"), 1);
        assert_eq!(
            number(&reader, "SELECT observed_ms FROM display_changes"),
            (T - 6000) as i64
        );
        let original = reader.history(T, Window::Day).unwrap();
        let shown = day(&reader, T);
        assert!(original.get("offsets_applied").is_none());
        assert_eq!(shown["offsets_applied"], true);
        assert_eq!(shown["indices"], original["indices"]);
        assert_eq!(shown["indices"]["poa"][95], 80);
        // 22.1f32 widened directly would cross the 23-degree grade boundary.
        for (sensor, before, after) in [
            ("pm25", 10_f32, 8.5),
            ("tvoc", 200., 250.),
            ("co2", 1000., 750.),
            ("humidity", 50., 53.5),
            ("temperature", 22.1, 23.),
        ] {
            assert_eq!(original["sensors"][sensor][95], json!(before));
            assert_eq!(shown["sensors"][sensor][95], after);
            assert!(shown["sensors"][sensor][94].is_null());
        }
    });
}

#[test]
fn display_values_keep_f64_precision_but_indices_use_unadjusted_pairs() {
    with_path("display-precision", |path| {
        let mut db = Archive::open(path).unwrap();
        let mut offsets = Offsets::default();
        offsets.0[TEMPERATURE] = fixed(40_000);
        offsets.0[HUMIDITY] = relative(12_345);
        db.accept_with_offsets(T, [None, Some(20.), Some(50.), None], None, offsets)
            .unwrap();
        let shown = day(&db, T);
        assert_eq!(shown["sensors"]["temperature"][95], 60.);
        assert_eq!(
            shown["sensors"]["humidity"][95],
            offsets.apply(HUMIDITY, 50.)
        );
        // 60 °C would be outside the PMV input range.
        assert_eq!(shown["indices"]["pmv"][95], -1);
        assert!(shown["indices"]["poa"][95].is_null());
        assert_eq!(
            shown["indices"],
            db.history(T, Window::Day).unwrap()["indices"]
        );
    });
}

#[test]
fn daily_extrema_use_each_quarter_before_grouping_and_preserve_missing_channels() {
    with_path("display-month", |path| {
        let mut db = Archive::open(path).unwrap();
        let midnight = T / DAY * DAY;
        let now = midnight + 2 * STEP;
        let starts = std::array::from_fn(|i| (midnight - 29 * DAY + i as u64 * DAY) / 1000);
        let mut raised = Offsets::default();
        raised.0[CO2] = fixed(800_000);
        let mut lowered = Offsets::default();
        lowered.0[CO2] = relative(-90_000);
        let raw = |co2| [Some(co2), Some(21.), Some(45.), None];
        db.accept_with_offsets(midnight - STEP, raw(600.), None, profile())
            .unwrap();
        db.accept_with_offsets(midnight, raw(500.), Some(0.), raised)
            .unwrap();
        db.accept(midnight + STEP, raw(900.)).unwrap();
        db.accept_with_offsets(now, raw(1100.), None, lowered)
            .unwrap();
        db.accept_with_offsets(now + STEP, raw(2000.), None, raised)
            .unwrap();

        let original = db.history_with_offset(now, Window::Month, Some(0)).unwrap();
        assert_eq!(
            original["sensors"]["co2"][29],
            json!({"min":500., "max":1100.})
        );
        let shown = db
            .display_history_with_offset(now, Window::Month, Some(0))
            .unwrap();
        let calendar = db.display_history_by_days(now, &starts).unwrap();
        assert_eq!(shown["day_offset_s"], 0);
        assert_eq!(calendar["day_starts_s"], json!(starts));
        assert!(calendar["step_ms"].is_null());
        assert!(original.get("band_counts").is_none());
        for data in [shown, calendar] {
            assert_eq!(data["band_counts"]["co2"][29], json!([2, 1, 0, 0, 0, 0, 0]));
            assert_eq!(
                data["band_counts"]["pm25"][29],
                json!([1, 0, 0, 0, 0, 0, 0])
            );
            assert!(data["band_counts"]["tvoc"].is_null());
            assert_eq!(data["offsets_applied"], true);
            assert_eq!(data["sensors"]["co2"][28], json!({"min":450., "max":450.}));
            assert_eq!(data["sensors"]["co2"][29], json!({"min":400., "max":1300.}));
            assert_eq!(data["sensors"]["pm25"][29], json!({"min":0., "max":0.}));
            assert!(data["sensors"]["tvoc"][28].is_null());
            assert!(data["sensors"]["pm25"][28].is_null());
            assert_eq!(data["indices"], original["indices"]);
        }
        assert_eq!(day(&db, now)["sensors"]["co2"][94], 900.);
        assert!(db.display_history_by_days(midnight - 1, &starts).is_err());
        assert!(db
            .display_history_with_offset(now, Window::Day, Some(0))
            .is_err());
        assert!(db
            .display_history_with_offset(now, Window::Month, Some(86400))
            .is_err());
    });
}

#[test]
fn sparse_changes_skip_checkpoints_noops_and_stale_or_duplicate_observations() {
    with_path("display-sparse", |path| {
        let mut db = Archive::open(path).unwrap();
        let clamped = [Some(400.), Some(60.), Some(100.), Some(2187.)];
        db.accept_with_offsets(T, clamped, Some(0.), profile())
            .unwrap();
        db.accept_with_offsets(T + STEP, [None; 4], None, profile())
            .unwrap();
        db.accept_with_offsets(T + 2 * STEP - 6001, V, Some(1.), profile())
            .unwrap();
        assert!(!db
            .accept_with_offsets(T + 2 * STEP + 1, V, Some(2.), profile())
            .unwrap());
        db.checkpoint().unwrap();
        assert_eq!(number(&db, "SELECT count(*) FROM display_changes"), 0);
        let t = T + 3 * STEP;
        db.accept_with_offsets(t, clamped, Some(10.), profile())
            .unwrap();
        db.accept_with_pm(t, V, Some(88.)).unwrap();
        assert_eq!(number(&db, "SELECT count(*) FROM display_changes
            WHERE co2 IS NULL AND temperature IS NULL AND humidity IS NULL AND tvoc IS NULL AND pm25=8.5"), 1);
        let shown = day(&db, t);
        assert_eq!(shown["sensors"]["pm25"][95], 8.5);
        assert_eq!(shown["sensors"]["co2"][95], 400.);
        assert!(shown["sensors"]["co2"][94].is_null());
    });
}

#[test]
fn read_only_legacy_particles_upgrade_and_downgrade_do_not_mix_cycles() {
    with_path("display-upgrade", |path| {
        let mut legacy = Archive::open(path).unwrap();
        legacy.accept_with_pm(T, V, Some(7.)).unwrap();
        legacy
            .db
            .execute_batch("DROP TABLE display_changes")
            .unwrap();
        drop(legacy);
        let before = fs::read(path).unwrap();
        let reader = Archive::read_only(path).unwrap();
        let original = reader.history(T, Window::Day).unwrap();
        assert_eq!(day(&reader, T)["sensors"], original["sensors"]);
        assert_eq!(fs::read(path).unwrap(), before);

        let mut db = Archive::open(path).unwrap();
        assert_eq!(number(&db, "PRAGMA user_version"), 1);
        assert_eq!(
            number(
                &db,
                "SELECT count(*) FROM pragma_table_list
            WHERE name='display_changes' AND strict=1 AND wr=1"
            ),
            1
        );
        let t = T + STEP;
        db.accept_with_offsets(t - 1, V, Some(20.), profile())
            .unwrap();
        db.accept(t + 1, V).unwrap();
        let shown = day(&reader, t);
        assert_eq!(shown["sensors"]["pm25"][94], 7.);
        assert_eq!(shown["sensors"]["pm25"][95], 18.5);
        assert_eq!(shown["sensors"]["co2"][95], 645.);
        // A downgraded binary replaces the slot but knows nothing about display_changes.
        db.db
            .execute(
                "INSERT OR REPLACE INTO readings VALUES(?,1,?,950,NULL,NULL,NULL)",
                [t, t],
            )
            .unwrap();
        let replaced = day(&reader, t);
        assert_eq!(replaced["sensors"]["co2"][95], 950.);
        assert!(replaced["sensors"]["temperature"][95].is_null());
        assert!(replaced["sensors"]["pm25"][95].is_null());
    });
}

#[test]
fn replacing_a_quarter_and_retention_are_atomic_across_all_three_tables() {
    with_path("display-atomic", |path| {
        let mut db = Archive::open(path).unwrap();
        db.accept_with_offsets(T - 1, V, Some(5.), profile())
            .unwrap();
        db.accept(T + 1, V).unwrap();
        drop(db);
        let mut db = Archive::open(path).unwrap();
        db.db
            .execute_batch(
                "CREATE TEMP TRIGGER fail_delete BEFORE DELETE ON display_changes
            BEGIN SELECT RAISE(ABORT,'simulated failure'); END;",
            )
            .unwrap();
        assert!(db.accept(T, V).is_err());
        let later = T + RETENTION;
        assert!(db
            .accept_with_offsets(later, V, Some(7.), profile())
            .is_err());
        for table in ["readings", "particles", "display_changes"] {
            assert_eq!(number(&db, &format!("SELECT count(*) FROM {table}")), 1);
            assert_eq!(
                number(&db, &format!("SELECT observed_ms FROM {table}")),
                (T - 1) as i64
            );
        }
        // Drop the quarters that wait in memory: only the database is checked.
        drop(db);
        let mut db = Archive::open(path).unwrap();
        db.accept(T, V).unwrap();
        assert_eq!(number(&db, "SELECT count(*) FROM display_changes"), 0);
        db.accept_with_offsets(T + STEP, V, Some(7.), profile())
            .unwrap();
        db.accept(later, V).unwrap();
        assert_eq!(number(&db, "SELECT count(*) FROM display_changes"), 1);
        db.accept(later + STEP, V).unwrap();
        assert_eq!(number(&db, "SELECT count(*) FROM display_changes"), 0);
    });
}
