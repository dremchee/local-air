use super::super::tests::{recent, Temp};
use super::*;
use std::fs;

fn quarter(t: u64) -> Quarter {
    Quarter(
        t,
        t,
        [Some(730.), None, None, None, Some(7.)],
        Some([None, None, None, None, Some(8.)]),
    )
}

#[test]
fn recovery_refuses_symbolic_and_hard_links() {
    let tmp = Temp::new();
    drop(tmp.archive());
    let rows = [quarter(recent())];
    merge_pending(&tmp.0, &rows, b"saved").unwrap();
    let link = Temp::new();
    std::os::unix::fs::symlink(tmp.path(), link.path()).unwrap();
    assert_eq!(pending(&link.0), Err(500));
    assert_eq!(finish(&link.0, b"saved"), Err(500));
    fs::remove_file(link.path()).unwrap();
    fs::hard_link(tmp.path(), link.path()).unwrap();
    assert_eq!(pending(&tmp.0), Err(500));
    assert_eq!(finish(&link.0, b"saved"), Err(500));
    fs::remove_file(link.path()).unwrap();
    assert_eq!(pending(&tmp.0), Ok(Some(b"saved".to_vec())));
}

#[test]
fn committed_profile_is_exclusive_until_matching_cleanup() {
    let tmp = Temp::new();
    assert_eq!(pending(&tmp.0), Err(500));
    assert!(!tmp.path().exists());
    let db = tmp.archive();
    assert_eq!(pending(&tmp.0), Ok(None));
    let t = recent();
    let record = [0xff; MAX_RECORD];
    assert_eq!(merge_pending(&tmp.0, &[quarter(t)], &record), Ok(1));
    assert_eq!(pending(&tmp.0), Ok(Some(record.to_vec())));
    for next in [record.as_slice(), b"other"] {
        assert_eq!(merge_pending(&tmp.0, &[quarter(t + STEP)], next), Err(409));
    }
    assert_eq!(finish(&tmp.0, b"other"), Err(409));
    assert_eq!(pending(&tmp.0), Ok(Some(record.to_vec())));
    assert_eq!(read(&tmp.0).unwrap().len(), 1);
    finish(&tmp.0, &record).unwrap();
    assert_eq!(pending(&tmp.0), Ok(None));
    assert_eq!(merge_pending(&tmp.0, &[quarter(t)], b"new"), Ok(0));
    assert_eq!(pending(&tmp.0), Ok(Some(b"new".to_vec())));
    let state: String = db
        .query_row("SELECT value FROM state WHERE key='secret'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(state, "never-export");
}

#[test]
fn invalid_records_never_become_an_empty_recovery() {
    let tmp = Temp::new();
    let db = tmp.archive();
    let rows = [quarter(recent())];
    assert_eq!(merge_pending(&tmp.0, &rows, b""), Err(500));
    assert_eq!(merge_pending(&tmp.0, &rows, &[0; MAX_RECORD + 1]), Err(500));
    assert!(read(&tmp.0).unwrap().is_empty());
    db.execute_batch("CREATE TABLE panel_restore(id,profile)")
        .unwrap();
    for entry in [
        "(1,zeroblob(4097))",
        "(1,X'')",
        "(1,'text')",
        "(2,X'01')",
        "(1,X'01'),(1,X'02')",
    ] {
        db.execute_batch(&format!(
            "DELETE FROM panel_restore; INSERT INTO panel_restore VALUES {entry}"
        ))
        .unwrap();
        assert_eq!(pending(&tmp.0), Err(500), "{entry}");
    }
}

#[test]
fn failed_import_rolls_back_the_profile_and_all_samples() {
    let tmp = Temp::new();
    let db = tmp.archive();
    db.execute_batch(
        "CREATE TRIGGER fail BEFORE INSERT ON display_changes
         BEGIN SELECT RAISE(ABORT,'test'); END;",
    )
    .unwrap();
    let rows = [quarter(recent())];
    assert_eq!(merge_pending(&tmp.0, &rows, b"test"), Err(500));
    assert_eq!(pending(&tmp.0), Ok(None));
    assert!(read(&tmp.0).unwrap().is_empty());
    db.execute_batch("DROP TRIGGER fail").unwrap();
    assert_eq!(merge_pending(&tmp.0, &rows, b"retry"), Ok(1));
    assert_eq!(pending(&tmp.0), Ok(Some(b"retry".to_vec())));
}

#[test]
fn interrupted_cleanup_recovers_the_committed_profile_from_the_hot_journal() {
    let tmp = Temp::new();
    let mut db = tmp.archive();
    merge_pending(&tmp.0, &[quarter(recent())], b"saved").unwrap();
    let before = fs::read(tmp.path()).unwrap();

    // Capture the dirty database and journal before the deletion commits.
    let copy = Temp::new();
    let tx = db.transaction().unwrap();
    tx.execute("DELETE FROM panel_restore", []).unwrap();
    tx.cache_flush().unwrap();
    fs::copy(tmp.path(), copy.path()).unwrap();
    let journal = copy.path().with_extension("sqlite3-journal");
    fs::copy(tmp.path().with_extension("sqlite3-journal"), &journal).unwrap();
    drop(tx);
    assert!(fs::read(copy.path()).unwrap() != before);
    assert!(read(&copy.0).is_err());
    assert!(journal.exists());
    assert_eq!(pending(&copy.0), Ok(Some(b"saved".to_vec())));
    assert!(!journal.exists());
    assert!(fs::read(copy.path()).unwrap() == before);
    let integrity: String = Connection::open(copy.path())
        .unwrap()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    finish(&copy.0, b"saved").unwrap();
    assert_eq!(pending(&copy.0), Ok(None));
    assert_eq!(read(&copy.0).unwrap().len(), 1);
}

#[test]
fn restore_writer_recovers_wal_before_committing_in_delete_mode() {
    use rusqlite::config::DbConfig;

    let tmp = Temp::new();
    let db = tmp.archive();
    let mode: String = db
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
        .unwrap();
    db.execute("INSERT INTO state VALUES('wal-test','committed')", [])
        .unwrap();
    drop(db);
    assert!(tmp.path().with_extension("sqlite3-wal").exists());
    assert_eq!(merge_pending(&tmp.0, &[quarter(recent())], b"saved"), Ok(1));
    let db = Connection::open(tmp.path()).unwrap();
    let mode: String = db
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    let value: String = db
        .query_row("SELECT value FROM state WHERE key='wal-test'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(value, "committed");
    assert!(!tmp.path().with_extension("sqlite3-wal").exists());
    assert!(!tmp.path().with_extension("sqlite3-shm").exists());
}
