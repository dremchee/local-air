use super::*;
use crate::{history::archive::STEP, supervisor::shutdown::fixture};
use std::os::unix::fs::MetadataExt;

const T: u64 = 1_797_336_000_000;
const PROFILE: &str = "CGS1-S8-SHT3x-SGPC10";
const PAGE: usize = 4096;

/// A provisioned archive of ten days.
fn station(path: &Path) -> Vec<u8> {
    let mut db = Archive::open(path).unwrap();
    db.put("profile", PROFILE).unwrap();
    db.put("baseline", "saved baseline").unwrap();
    for slot in 0..960 {
        db.accept(T + slot * STEP, [Some(630.), Some(21.5), Some(45.), None])
            .unwrap();
    }
    db.checkpoint().unwrap();
    drop(db);
    fs::read(path).unwrap()
}

fn assert_measures(path: &Path) {
    let mut db = open_or_replace(path, PROFILE).unwrap();
    assert_eq!(db.get("profile").unwrap().as_deref(), Some(PROFILE));
    assert!(!db.has_history());
    assert!(db
        .accept(T + 960 * STEP, [Some(700.), None, None, None])
        .unwrap());
    drop(db);
    // The next start keeps what was measured since.
    assert!(open_or_replace(path, PROFILE).unwrap().has_history());
    assert_eq!(fs::metadata(path).unwrap().nlink(), 1);
}

#[test]
fn a_damaged_history_is_set_aside_and_measurements_go_on() {
    fixture("history-damaged", |_, dir| {
        let path = dir.join("history.sqlite3");
        let good = station(&path);
        assert!(good.len() > 8 * PAGE);
        let damage = |range: std::ops::Range<usize>| {
            let mut bytes = good.clone();
            bytes[range].fill(0xa5);
            bytes
        };
        for (name, bytes) in [
            ("header", damage(0..PAGE)),
            ("schema", damage(100..PAGE)),
            ("pages", damage(PAGE..good.len())),
            ("short", good[..40].to_vec()),
            ("cut", good[..PAGE].to_vec()),
            ("garbage", vec![0; good.len()]),
        ] {
            fs::write(&path, &bytes).unwrap();
            let error = open(&path).err().expect(name);
            assert!(is_damaged(&*error), "{name}: {error}");
            assert_measures(&path);
            assert_eq!(fs::read(named(&path, ASIDE)).unwrap(), bytes, "{name}");
            assert!(!named(&path, NEW).exists(), "{name}");
        }
        // Nothing is worth keeping of an empty file.
        let kept = fs::read(named(&path, ASIDE)).unwrap();
        fs::write(&path, []).unwrap();
        assert_measures(&path);
        assert_eq!(fs::read(named(&path, ASIDE)).unwrap(), kept);
    });
}

#[test]
fn a_replacement_goes_on_after_a_power_loss_and_drops_the_old_journal() {
    fixture("history-replaced", |_, dir| {
        let path = dir.join("history.sqlite3");
        let mut bytes = station(&path);
        bytes[..PAGE].fill(0xa5);
        fs::write(&path, &bytes).unwrap();
        // It ended between keeping the old file and renaming the new one.
        fs::hard_link(&path, named(&path, ASIDE)).unwrap();
        fs::write(named(&path, NEW), "half").unwrap();
        fs::write(named(&named(&path, NEW), JOURNAL), "half").unwrap();
        fs::write(named(&path, JOURNAL), "of the old file").unwrap();
        assert_measures(&path);
        assert_eq!(fs::read(named(&path, ASIDE)).unwrap(), bytes);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    });
}

/// All quarters of a file, by table and slot.
fn quarters(path: &Path) -> std::collections::BTreeMap<(&'static str, u64), String> {
    let db = Connection::open(path).unwrap();
    let mut all = std::collections::BTreeMap::new();
    for (table, sql) in [
        ("readings", "SELECT slot_ms,quote(observed_ms)||quote(co2)||quote(temperature)||quote(humidity)||quote(tvoc) FROM readings WHERE is_quarter=1"),
        ("particles", "SELECT slot_ms,quote(observed_ms)||quote(value) FROM particles WHERE is_quarter=1"),
        ("display_changes", "SELECT slot_ms,quote(observed_ms)||quote(co2)||quote(pm25) FROM display_changes"),
    ] {
        let mut query = db.prepare(sql).unwrap();
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        all.extend(rows.map(|row| row.unwrap()).map(|(slot, row)| ((table, slot), row)));
    }
    all
}

#[test]
fn one_bad_page_loses_only_its_own_quarters() {
    fixture("history-salvage", |_, dir| {
        const DAYS: u64 = 30;
        let path = dir.join("history.sqlite3");
        let mut db = Archive::open(&path).unwrap();
        db.put("profile", PROFILE).unwrap();
        db.put("baseline", "saved baseline").unwrap();
        let tx = db.db.transaction().unwrap();
        for i in 0..DAYS * 96 {
            let (slot, n) = (T + i * STEP, i as f64);
            tx.execute(
                "INSERT INTO readings VALUES(?,1,?,?,21.5,NULL,?)",
                rusqlite::params![slot, slot + 1000, 600. + n, n],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO particles VALUES(?,1,?,?)",
                rusqlite::params![slot, slot + 1000, n / 10.],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO display_changes VALUES(?,?,?,NULL,NULL,NULL,NULL)",
                rusqlite::params![slot, slot + 1000, 601. + n],
            )
            .unwrap();
        }
        tx.commit().unwrap();
        drop(db);
        let good = fs::read(&path).unwrap();
        let before = quarters(&path);
        assert_eq!(before.len() as u64, 3 * DAYS * 96);
        let pages = good.len() / PAGE;
        let mut roots = 0;
        for page in 1..pages {
            let mut bytes = good.clone();
            bytes[page * PAGE..(page + 1) * PAGE].fill(0xa5);
            fs::write(&path, &bytes).unwrap();
            let error = open(&path).err().expect("a bad page goes unnoticed");
            assert!(is_damaged(&*error), "page {page}: {error}");
            drop(open_or_replace(&path, PROFILE).unwrap());
            let after = quarters(&path);
            assert!(after.iter().all(|(key, row)| before.get(key) == Some(row)));
            let lost = before.len() - after.len();
            if lost as u64 == DAYS * 96 {
                roots += 1;
            } else {
                assert!(lost < 250, "page {page}: {lost}");
            }
            let db = open(&path).unwrap();
            assert_eq!(db.get("profile").unwrap().as_deref(), Some(PROFILE));
            assert_eq!(
                db.connection()
                    .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                    .unwrap(),
                "ok"
            );
        }
        // Only the root page of a table hides all of it, and nothing else.
        assert_eq!(roots, 3);
    });
}

#[test]
fn an_impossible_row_does_not_hold_back_the_clock() {
    fixture("history-rows", |_, dir| {
        let path = dir.join("history.sqlite3");
        station(&path);
        let db = Archive::open(&path).unwrap();
        let far = T + 20_000 * 96 * STEP;
        for (slot, observed, co2) in [(T + 7, T + 8, 1.), (far, T, 1.)] {
            db.connection()
                .execute(
                    "INSERT INTO readings VALUES(?,1,?,?,NULL,NULL,NULL)",
                    rusqlite::params![slot, observed, co2],
                )
                .unwrap();
        }
        drop(db);
        replace(&path, PROFILE).unwrap();
        let db = open(&path).unwrap();
        assert!(db.clock_floor_ms() < T + 960 * STEP);
        assert!(db.has_history());
    });
}

#[test]
fn readable_sensor_corrections_move_to_the_new_history() {
    fixture("history-seeds", |_, dir| {
        let path = dir.join("history.sqlite3");
        station(&path);
        replace(&path, PROFILE).unwrap();
        let db = open(&path).unwrap();
        assert_eq!(
            db.get("baseline").unwrap().as_deref(),
            Some("saved baseline")
        );
        assert_eq!(db.get("heat").unwrap(), None);
    });
}

#[test]
fn a_file_that_is_not_damaged_is_never_replaced() {
    fixture("history-foreign", |_, dir| {
        let path = dir.join("history.sqlite3");
        station(&path);
        let db = Archive::open(&path).unwrap();
        db.connection()
            .execute_batch("PRAGMA user_version=2")
            .unwrap();
        drop(db);
        let newer = fs::read(&path).unwrap();
        assert!(open_or_replace(&path, PROFILE).is_err());
        assert_eq!(fs::read(&path).unwrap(), newer);
        fs::remove_file(&path).unwrap();
        // A database of another program.
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE other(x)")
            .unwrap();
        assert!(open_or_replace(&path, PROFILE).is_err());
        // Another process holds the database.
        fs::remove_file(&path).unwrap();
        station(&path);
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert!(open_or_replace(&path, PROFILE).is_err());
        assert!(!named(&path, ASIDE).exists());
    });
}
