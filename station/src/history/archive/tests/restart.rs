use super::*;
use air_offsets::Adjustment;
use std::process::Command;

fn offsets() -> Offsets {
    let mut profile = Offsets::default();
    profile.0[CO2] = Adjustment {
        milli: -20_000,
        percent: false,
    };
    profile
}

#[test]
fn reader_recovers_last_observation_not_quarter_label() {
    with_path("read-floor", |file| {
        let mut writer = Archive::open(file).unwrap();
        writer.accept(T - 2000, V).unwrap();
        assert!(writer.accept(T + 2000, V).unwrap());
        let reader = Archive::read_only(file).unwrap();
        assert_eq!(reader.clock_floor_ms(), T - 2000);
        assert!(reader.clock_valid(T - 1000));
        drop(reader);
        writer.checkpoint().unwrap();
        drop(writer);
        let reader = Archive::read_only(file).unwrap();
        assert!(!reader.clock_valid(T + 1999));
        assert!(reader.clock_valid(T + 2000));
        assert_eq!(
            reader.clock_floor_ms(),
            Archive::open(file).unwrap().clock_floor_ms()
        );
    })
}

#[test]
fn full_database_reuses_expired_pages_before_growing() {
    with_path("retention-pages", |file| {
        let mut db = Archive::open(file).unwrap();
        // Keep the main B-tree just below its first split, with no free pages.
        let pages = number(&db, "PRAGMA page_count");
        db.db
            .execute_batch(&format!("PRAGMA max_page_count={pages}"))
            .unwrap();
        let mut full = false;
        for i in 0..256 {
            if let Err(e) = db.accept_with_pm(T + i * STEP, V, Some(12.)) {
                let code = e
                    .downcast_ref::<rusqlite::Error>()
                    .and_then(|e| e.sqlite_error_code());
                assert_eq!(code, Some(rusqlite::ErrorCode::DiskFull));
                full = true;
                break;
            }
        }
        assert!(full);
        let high = db.clock_floor_ms();
        assert_eq!(
            number(&db, "SELECT max(observed_ms) FROM readings"),
            high as i64
        );
        // A dozen expired slots can be reused. Non-expired data must survive.
        let count = number(&db, "SELECT count(*) FROM readings");
        assert!(count > 12);
        let next = T + RETENTION + 11 * STEP;
        db.db
            .execute_batch(
                "CREATE TEMP TRIGGER fail_insert BEFORE INSERT ON readings
            BEGIN SELECT RAISE(ABORT,'write failure after pruning'); END;",
            )
            .unwrap();
        assert!(db.accept_with_pm(next, V, Some(35.)).is_err());
        assert_eq!(db.high, high);
        for table in ["readings", "particles"] {
            assert_eq!(number(&db, &format!("SELECT count(*) FROM {table}")), count);
            assert_eq!(
                number(&db, &format!("SELECT min(slot_ms) FROM {table}")),
                T as i64
            );
        }
        db.db.execute_batch("DROP TRIGGER fail_insert").unwrap();
        assert!(db.accept_with_pm(next, V, Some(35.)).unwrap());
        for table in ["readings", "particles"] {
            assert_eq!(
                number(&db, &format!("SELECT count(*) FROM {table}")),
                count - 11
            );
            assert_eq!(
                number(&db, &format!("SELECT min(slot_ms) FROM {table}")),
                (T + 12 * STEP) as i64
            );
        }
        assert_eq!(
            number(&db, "SELECT count(*) FROM particles WHERE value=35.0"),
            1
        );
        assert_eq!(number(&db, "PRAGMA page_count"), pages);
    })
}

const OLD: u64 = T - RETENTION + STEP;
const NEXT: u64 = T + STEP;
const NEW_VALUES: Values = [Some(730.), Some(21.), Some(35.), Some(120.)];

fn heat(basic: f64) -> Heat {
    Heat {
        basic,
        ..Heat::default()
    }
}

#[test]
fn repeated_quarter_cannot_replace_the_committed_filter() {
    with_path("duplicate-heat", |file| {
        let mut writer = Archive::open(file).unwrap();
        writer
            .accept_station(T, V, Some(7.), offsets(), Some(heat(0.5)))
            .unwrap();
        drop(writer);
        let mut writer = Archive::open(file).unwrap();
        writer
            .accept_station(T, NEW_VALUES, Some(44.), offsets(), Some(heat(1.5)))
            .unwrap();
        let expected = serde_json::to_string(&(T / 1000, heat(0.5))).unwrap();
        assert_eq!(writer.get("heat").unwrap(), Some(expected));
        assert_eq!(number(&writer, "SELECT value=7 FROM particles"), 1);
    });
}

#[test]
fn interrupted_page_writes_recover_and_allow_the_same_quarter() {
    with_path("partial-write", |file| {
        // Never open a supplied snapshot for writing, even to recover it.
        if let Some(snapshot) = std::env::var_os("LOCAL_AIR_HISTORY_COPY") {
            fs::write(file, fs::read(snapshot).unwrap()).unwrap();
        } else {
            let mut db = Archive::open(file).unwrap();
            db.accept(T, V).unwrap();
        }
        let mut writer = Archive::open(file).unwrap();
        let at = number(&writer, "SELECT max(slot_ms) FROM readings") as u64 + STEP;
        let page = number(&writer, "PRAGMA page_size") as usize;
        let before = fs::read(file).unwrap();
        let tx = writer.db.transaction().unwrap();
        let sample = Sample {
            at,
            values: NEW_VALUES,
            pm25: Some(44.),
            offsets: offsets(),
            heat: Some((at / 1000, heat(1.5))),
        };
        Archive::write_sample(&tx, at, true, sample).unwrap();
        tx.cache_flush().unwrap();
        let pending = fs::read(file).unwrap();
        let journal = fs::read(file.with_extension("sqlite3-journal")).unwrap();
        tx.commit().unwrap();
        drop(writer);
        let committed = fs::read(file).unwrap();

        // Replay an incomplete write of each dirty page with the rollback
        // journal intact. Compare both recovery and retry to clean snapshots.
        let mut cases = 0;
        for (index, bytes) in pending.chunks_exact(page).enumerate() {
            let start = index * page;
            if before.get(start..start + page) == Some(bytes) {
                continue;
            }
            for end in [start + page / 2, start + page] {
                let mut interrupted = before.clone();
                interrupted.resize(before.len().max(end), 0);
                interrupted[..end].copy_from_slice(&pending[..end]);
                if interrupted == before {
                    continue;
                }
                with_path("recover-page", |copy| {
                    fs::write(copy, interrupted).unwrap();
                    fs::write(copy.with_extension("sqlite3-journal"), &journal).unwrap();
                    let mut recovered = Archive::open(copy).unwrap();
                    assert!(fs::read(copy).unwrap() == before, "rollback at {end}");
                    assert!(recovered
                        .accept_station(at, NEW_VALUES, Some(44.), offsets(), Some(heat(1.5)))
                        .unwrap());
                    drop(recovered);
                    assert!(fs::read(copy).unwrap() == committed, "retry at {end}");
                });
                cases += 1;
            }
        }
        assert!(cases > 0);
        println!("Recovered and retried {cases} partial database writes");
    });
}

#[test]
fn process_loss_on_each_side_of_commit() {
    const MARKER: &str = "LOCAL_AIR_ARCHIVE_CRASH_FIXTURE";
    const REPLACEMENT: u64 = T + 4000;
    if let Ok(phase) = std::env::var(MARKER) {
        // Only the isolated child enters this branch. Leave the actual SQLite
        // connection alive until the parent terminates this process.
        let here = std::env::current_dir().unwrap();
        assert!(here
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("archive-"));
        let file = here.join("history.sqlite3");
        let mut writer = Archive::open(&file).unwrap();
        assert_eq!(writer.high, T + 2000);
        let quarter = phase.starts_with("quarter-");
        let at = if quarter { NEXT } else { REPLACEMENT };
        if phase.ends_with("-before") {
            let tx = writer.db.transaction().unwrap();
            let sample = Sample {
                at,
                values: NEW_VALUES,
                pm25: Some(44.),
                offsets: offsets(),
                heat: Some((at / 1000, heat(1.5))),
            };
            Archive::write_sample(&tx, at / STEP * STEP, quarter, sample).unwrap();
            // Dirty pages reach the main file. Recovery must actually use
            // the journal, rather than just discard the process's RAM.
            tx.cache_flush().unwrap();
            signal_pause(&phase);
            std::thread::sleep(Duration::from_secs(30));
            drop(tx);
        } else {
            assert!(phase.ends_with("-after"));
            assert_eq!(
                writer
                    .accept_station(at, NEW_VALUES, Some(44.), offsets(), Some(heat(1.5)))
                    .unwrap(),
                quarter
            );
            if !quarter {
                writer.checkpoint().unwrap();
            }
            writer
                .accept_station(at + 2000, V, None, offsets(), Some(heat(2.5)))
                .unwrap();
            signal_pause(&phase);
            std::thread::sleep(Duration::from_secs(30));
        }
        panic!("test parent did not stop the child");
    }

    fn signal_pause(phase: &str) {
        // The parent can kill us as soon as the marker is visible.
        fs::write("paused.tmp", phase).unwrap();
        fs::rename("paused.tmp", "paused").unwrap();
    }

    for phase in [
        "quarter-before",
        "quarter-after",
        "checkpoint-before",
        "checkpoint-after",
    ] {
        with_path(&format!("kill-{phase}"), |file| {
            let dir = file.parent().unwrap();
            let paused = dir.join("paused");
            let journal = dir.join("history.sqlite3-journal");
            let mut db = Archive::open(file).unwrap();
            db.put("profile", "fixture").unwrap();
            db.put("baseline", "recorded").unwrap();
            for at in [OLD, T] {
                db.accept_with_offsets(at, V, Some(7.), offsets()).unwrap();
            }
            db.accept_station(T + 2000, V, Some(8.), offsets(), Some(heat(0.5)))
                .unwrap();
            db.checkpoint().unwrap();
            drop(db);
            let original = fs::read(file).unwrap();
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "history::archive::tests::restart::process_loss_on_each_side_of_commit",
                ])
                .current_dir(dir)
                .env(MARKER, phase)
                .spawn()
                .unwrap();
            let limit = std::time::Instant::now() + Duration::from_secs(10);
            while !paused.exists() && std::time::Instant::now() < limit {
                assert!(
                    child.try_wait().unwrap().is_none(),
                    "child failed before {phase} pause"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            child.kill().unwrap();
            assert!(!child.wait().unwrap().success());
            assert_eq!(fs::read_to_string(&paused).unwrap(), phase);
            fs::remove_file(paused).unwrap();
            assert!(fs::read(file).unwrap() != original);
            let committed = phase.ends_with("-after");
            let new_quarter = phase == "quarter-after";
            let new_checkpoint = phase == "checkpoint-after";
            if !committed {
                assert!(journal.metadata().unwrap().len() > 512);
                // The CLI is read-only. Only the next real writer may roll back.
                assert!(Archive::read_only(file).is_err());
                assert!(journal.exists());
            }
            let mut reopened = Archive::open(file).unwrap();
            assert!(!journal.exists());
            let integrity: String = reopened
                .db
                .query_row("PRAGMA integrity_check", [], |row| row.get(0))
                .unwrap();
            assert_eq!(integrity, "ok");
            assert_eq!(reopened.get("profile").unwrap().as_deref(), Some("fixture"));
            assert_eq!(
                reopened.get("baseline").unwrap().as_deref(),
                Some("recorded")
            );
            let checkpoint = if new_checkpoint {
                REPLACEMENT
            } else {
                T + 2000
            };
            assert_eq!(reopened.high, if new_quarter { NEXT } else { checkpoint });
            let expected = (
                reopened.high / 1000,
                heat(if committed { 1.5 } else { 0.5 }),
            );
            assert_eq!(
                reopened.get("heat").unwrap(),
                Some(serde_json::to_string(&expected).unwrap())
            );
            for table in ["readings", "particles", "display_changes"] {
                assert_eq!(
                    number(
                        &reopened,
                        &format!("SELECT count(*) FROM {table} WHERE slot_ms={OLD}")
                    ),
                    i64::from(!new_quarter)
                );
                assert_eq!(
                    number(
                        &reopened,
                        &format!("SELECT count(*) FROM {table} WHERE slot_ms={NEXT}")
                    ),
                    i64::from(new_quarter)
                );
            }
            assert_eq!(
                number(
                    &reopened,
                    "SELECT observed_ms FROM readings WHERE is_quarter=0"
                ),
                checkpoint as i64
            );
            assert_eq!(
                number(
                    &reopened,
                    "SELECT CAST(value AS INTEGER) FROM particles WHERE is_quarter=0"
                ),
                if new_checkpoint { 44 } else { 8 }
            );
            if !committed {
                assert_eq!(fs::read(file).unwrap(), original);
            }
            if !new_quarter {
                assert!(reopened
                    .accept_station(NEXT, NEW_VALUES, Some(44.), offsets(), Some(heat(1.5)))
                    .unwrap());
            }
            // The common recovery point must look identical in raw and adjusted charts.
            assert!(reopened.accept_with_pm(NEXT + STEP, V, Some(11.)).unwrap());
            drop(reopened);
            let reader = Archive::read_only(file).unwrap();
            assert_eq!(reader.clock_floor_ms(), NEXT + STEP);
            let raw = reader.history(NEXT + STEP, Window::Day).unwrap();
            let display = reader
                .display_history_with_offset(NEXT + STEP, Window::Day, None)
                .unwrap();
            assert_eq!(raw["sensors"]["co2"][94], 730.);
            assert_eq!(display["sensors"]["co2"][94], 710.);
            assert_eq!(display["sensors"]["pm25"][94], 44.);
            assert_eq!(raw["sensors"]["pm25"][95], 11.);
            assert_eq!(raw["indices"], display["indices"]);
        });
    }
}

#[test]
fn opening_history_checkpoints_existing_wal_and_restores_delete_mode() {
    use rusqlite::config::DbConfig;

    with_path("wal-to-delete", |file| {
        let mut archive = Archive::open(file).unwrap();
        archive.accept_with_pm(T, V, Some(7.)).unwrap();
        drop(archive);
        let db = Connection::open(file).unwrap();
        let mode: String = db
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
            .unwrap();
        db.execute("INSERT INTO state VALUES('wal-test','committed')", [])
            .unwrap();
        drop(db);
        assert!(file.with_extension("sqlite3-wal").exists());
        let archive = Archive::open(file).unwrap();
        let mode: String = archive
            .db
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "delete");
        assert_eq!(
            archive.get("wal-test").unwrap().as_deref(),
            Some("committed")
        );
        assert_eq!(
            archive.history(T, Window::Day).unwrap()["sensors"]["pm25"][95],
            7.
        );
        assert!(!file.with_extension("sqlite3-wal").exists());
        assert!(!file.with_extension("sqlite3-shm").exists());
    });
}
