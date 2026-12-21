use super::*;
use device_paths::RESTORE_MARKER;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

fn archive() -> Vec<u8> {
    let source = Temp::new();
    sample(&source.archive(), recent(), 750);
    let mut profile = settings();
    profile["manual"] = json!(731);
    export(&source.0, &profile).unwrap()
}

fn interrupt(dst: &Temp) {
    drop(dst.archive());
    let mut nav = Navigation::co2();
    nav.screen.prefs.manual = 150;
    nav.screen.prefs.web_enabled = true;
    nav.screen.prefs.save(&dst.0).unwrap();
    let result = restore(&dst.0, parse(&archive()).unwrap(), |route, _| {
        if route == RestoreStep::Check {
            return Ok(());
        }
        assert_eq!(route, RestoreStep::Apply);
        Err(503)
    });
    assert_eq!(result, Err(503));
    assert!(recovery::present(&dst.0).unwrap());
    assert_eq!(history::read(&dst.0).unwrap().len(), 1);
}

#[test]
fn rejected_preflight_never_modifies_history_or_publishes_intent() {
    let dir = Temp::new();
    drop(dir.archive());
    let mut nav = Navigation::co2();
    nav.screen.save_error = true;
    let result = restore(&dir.0, parse(&archive()).unwrap(), |route, body| {
        assert_eq!(route, RestoreStep::Check);
        check(&nav, body).map(drop)
    });
    assert_eq!(result, Err(409));
    assert!(history::read(&dir.0).unwrap().is_empty());
    assert!(!recovery::present(&dir.0).unwrap());
    assert_eq!(history::pending(&dir.0), Ok(None));
}

#[test]
fn interrupted_request_retains_only_the_approved_profile_and_blocks_new_imports() {
    let dst = Temp::new();
    interrupt(&dst);
    let record = history::pending(&dst.0).unwrap().unwrap();
    let mut approved = settings();
    approved["manual"] = json!(731);
    assert_eq!(serde_json::from_slice::<Value>(&record).unwrap(), approved);
    assert_eq!(
        restore(&dst.0, parse(&archive()).unwrap(), |_, _| panic!()),
        Err(409)
    );
    let before = fs::read(dst.0.join("display.json")).unwrap();
    let marker = dst.0.join(RESTORE_MARKER);
    let original = fs::read(&marker).unwrap();
    assert_eq!(fs::metadata(&marker).unwrap().mode() & 0o777, 0o600);
    let refused = || {
        assert!(recovery::recover(&dst.0).is_err());
        assert_eq!(fs::read(dst.0.join("display.json")).unwrap(), before);
        assert_eq!(history::pending(&dst.0).unwrap().unwrap(), record);
    };
    fs::write(&marker, b"{").unwrap();
    refused();
    fs::write(&marker, format!(r#"{{"sha256":"{}"}}"#, "f".repeat(64))).unwrap();
    refused();
    fs::write(&marker, &original).unwrap();
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o644)).unwrap();
    refused();
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
    let other = dst.0.join("other");
    fs::hard_link(&marker, &other).unwrap();
    refused();
    fs::remove_file(&marker).unwrap();
    symlink(&other, &marker).unwrap();
    refused();
    fs::remove_file(&marker).unwrap();
    fs::rename(&other, &marker).unwrap();
    let reset = dst.0.join(device_paths::RESET_MARKER);
    fs::write(&reset, "conflict").unwrap();
    refused();
    fs::remove_file(reset).unwrap();
    assert!(recovery::recover(&dst.0).unwrap());
    let current = Preferences::load_station(&dst.0, "").unwrap();
    assert_eq!(current.manual, 731);
    assert!(current.web_enabled);
    assert!(!recovery::recover(&dst.0).unwrap());
    assert_eq!(history::pending(&dst.0), Ok(None));
}

#[test]
fn damaged_local_display_cannot_be_overwritten_by_recovery() {
    let dst = Temp::new();
    interrupt(&dst);
    let display = dst.0.join("display.json");
    let original = fs::read(&display).unwrap();
    fs::write(&display, b"{").unwrap();
    assert!(recovery::recover(&dst.0).is_err());
    assert!(history::pending(&dst.0).unwrap().is_some());
    assert_eq!(fs::read(&display).unwrap(), b"{");
    fs::write(&display, original).unwrap();
    assert!(recovery::recover(&dst.0).unwrap());
}

#[test]
fn month_restore_is_bounded_and_repeatable() {
    let src = Temp::new();
    let mut db = src.archive();
    let end = recent();
    let tx = db.transaction().unwrap();
    for i in 0..31 * 96 {
        sample(&tx, end - i * STEP, 750);
    }
    tx.commit().unwrap();
    let bytes = export(&src.0, &settings()).unwrap();
    assert!(bytes.len() <= MAX_BYTES);
    let dst = Temp::new();
    let target = dst.archive();
    sample(&target, end, 900);
    let inserted = import(&dst.0, &bytes).unwrap();
    assert!((2968..2976).contains(&inserted));
    assert_eq!(import(&dst.0, &bytes), Ok(0));
    for table in ["readings", "display_changes", "particles"] {
        assert_eq!(
            target
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, usize>(0))
                .unwrap(),
            inserted + 1
        );
    }
    assert_eq!(
        target
            .query_row("SELECT co2 FROM readings WHERE slot_ms=?", [end], |r| r
                .get::<_, f64>(0))
            .unwrap(),
        900.
    );
    assert_eq!(
        target
            .query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}
