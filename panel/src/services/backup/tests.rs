use super::*;
use crate::{
    app::App,
    nav::Page,
    web::backup_data::{apply, check, snapshot},
};
use rusqlite::{params, Connection};
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const STEP: u64 = 900_000;
pub(super) fn recent() -> u64 {
    (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        / STEP
        - 5)
        * STEP
}

pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "air-backup-{}",
            crate::hex(&crate::random::<8>().unwrap())
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    pub(super) fn path(&self) -> PathBuf {
        self.0.join("history.sqlite3")
    }
    pub(super) fn archive(&self) -> Connection {
        let db = Connection::open(self.path()).unwrap();
        db.execute_batch("PRAGMA application_id=0x4c414831; PRAGMA user_version=1;
            CREATE TABLE readings(slot_ms INTEGER,is_quarter INTEGER,observed_ms INTEGER,
                co2 REAL,temperature REAL,humidity REAL,tvoc REAL,PRIMARY KEY(slot_ms,is_quarter)) STRICT, WITHOUT ROWID;
            CREATE TABLE particles(slot_ms INTEGER,is_quarter INTEGER,observed_ms INTEGER,
                value REAL, PRIMARY KEY(slot_ms,is_quarter)) STRICT, WITHOUT ROWID;
            CREATE TABLE display_changes(slot_ms INTEGER PRIMARY KEY,observed_ms INTEGER,
                co2 REAL,temperature REAL,humidity REAL,tvoc REAL,pm25 REAL) STRICT, WITHOUT ROWID;
            CREATE TABLE state(key TEXT,value TEXT);
            INSERT INTO state VALUES('secret','never-export');").unwrap();
        db
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn import(dir: &Path, bytes: &[u8]) -> Result<usize, u16> {
    let mut nav = App::co2();
    nav.navigation.page = Page::Web;
    nav.sensors.can_pm25 = true;
    restore(dir, parse(bytes)?, |route, data| match route {
        RestoreStep::Check => check(&nav, data).map(drop),
        RestoreStep::Apply => {
            apply(&mut nav, data, &mut |n| n.screen.prefs.save(dir).is_ok()).map(drop)
        }
    })
}

fn settings() -> Value {
    snapshot(&App::co2()).unwrap()
}

fn sample(db: &Connection, t: u64, n: u32) {
    db.execute(
        "INSERT INTO readings VALUES(?,1,?,?,22,40,127)",
        params![t, t - 1000, n],
    )
    .unwrap();
    db.execute(
        "INSERT INTO particles VALUES(?,1,?,7)",
        params![t, t - 1000],
    )
    .unwrap();
    db.execute(
        "INSERT INTO display_changes VALUES(?,?,NULL,NULL,42,NULL,8)",
        params![t, t - 1000],
    )
    .unwrap();
}

#[test]
fn empty_preview_round_trip_preserves_private_settings_and_counters() {
    let tmp = Temp::new();
    let mut source = App::co2();
    source.screen.prefs.web_enabled = true;
    source.screen.prefs.tvoc_reset_run = 127;
    source.screen.prefs.pm25.run = 19;
    source.screen.prefs.manual = 750;
    source.screen.prefs.offsets.0[1].milli = 125;
    let bytes = export(&tmp.0, &snapshot(&source).unwrap()).unwrap();
    let text = std::str::from_utf8(&bytes).unwrap();
    for key in [
        "web_enabled",
        "co2_calibrate",
        "tvoc_reset_run",
        "pm25_run",
        "location",
        "correction",
        "password",
    ] {
        assert!(!text.contains(key));
    }
    let mut profile = Vec::new();
    let count = restore(&tmp.0, parse(&bytes).unwrap(), |route, data| {
        assert_eq!(route, RestoreStep::Apply);
        profile = data.to_vec();
        Ok(())
    })
    .unwrap();
    assert_eq!(count, 0);
    assert!(!tmp.path().exists());
    let mut nav = App::co2();
    let before = nav.screen.prefs;
    assert_eq!(apply(&mut nav, &profile, &mut |_| false), Err(500));
    assert_eq!(nav.screen.prefs, before);
    apply(&mut nav, &profile, &mut |_| true).unwrap();
    assert_eq!(nav.screen.prefs.manual, 750);
    assert_eq!(nav.screen.prefs.offsets.0[1].milli, 125);
    assert_eq!(nav.screen.prefs.tvoc_reset_run, before.tvoc_reset_run);
    assert_eq!(nav.screen.prefs.pm25.run, before.pm25.run);
    assert_eq!(nav.screen.prefs.web_enabled, before.web_enabled);
}

#[test]
fn addon_saver_and_night_schedule_travel_and_old_files_leave_them_alone() {
    use air_offsets::profile::pm25::Night;
    let mut source = App::co2();
    source.screen.prefs.select_saver(2);
    source.screen.prefs.saver_options.weather = false;
    source.screen.prefs.select_addon_saver(u64::MAX - 1);
    let pm25 = &mut source.screen.prefs.pm25;
    pm25.choose_interval(Night::Quarterly, 30);
    pm25.toggle_night();
    (pm25.own_night, pm25.from, pm25.to) = (true, 1290, 375);
    let new = snapshot(&source).unwrap();
    let restore = |nav: &mut App, data: &Value| {
        nav.navigation.page = Page::Web;
        apply(nav, &serde_json::to_vec(data).unwrap(), &mut |_| true)
    };
    let mut nav = App::co2();
    restore(&mut nav, &new).unwrap();
    assert_eq!(nav.screen.prefs, source.screen.prefs);

    // Missing fields in older backups leave newer preferences intact.
    let mut old = new.clone();
    old.as_object_mut().unwrap().remove("addon_saver").unwrap();
    old.as_object_mut()
        .unwrap()
        .remove("saver_options")
        .unwrap();
    old.as_object_mut()
        .unwrap()
        .remove("pm25_schedule")
        .unwrap();
    old["manual"] = json!(640);
    restore(&mut nav, &old).unwrap();
    source.screen.prefs.manual = 640;
    assert_eq!(nav.screen.prefs, source.screen.prefs);
    // Another built-in screensaver in it is still a choice to restore.
    old["saver"] = json!(0);
    restore(&mut nav, &old).unwrap();
    assert!(!nav.screen.prefs.addon_saver);
    assert_eq!(nav.screen.prefs.saver_kind(), 0);

    // A new file without an add-on brings the built-in screensaver back.
    nav.screen.prefs.select_addon_saver(7);
    restore(&mut nav, &settings()).unwrap();
    assert!(!nav.screen.prefs.addon_saver);
    assert_eq!(nav.screen.prefs.pm25.night, Night::Continuous);

    for (key, value) in [
        ("night", json!("sometimes")),
        ("last", json!("sometimes")),
        ("minutes", json!(20)),
        ("from", json!(1440)),
        ("extra", json!(1)),
    ] {
        let mut bad = new.clone();
        bad["pm25_schedule"][key] = value;
        assert_eq!(restore(&mut nav, &bad), Err(422), "{key}");
    }
}

#[test]
fn quarters_move_as_one_group_and_existing_rows_win() {
    let t = recent();
    let src = Temp::new();
    let db = src.archive();
    sample(&db, t, 700);
    sample(&db, t + STEP, 800);
    db.execute(
        "INSERT INTO readings VALUES(?,0,?,3333,NULL,NULL,NULL)",
        params![t, t + 200],
    )
    .unwrap();
    let body = export(&src.0, &settings()).unwrap();
    assert!(!std::str::from_utf8(&body).unwrap().contains("never-export"));
    let file: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(file["quarters"].as_array().unwrap().len(), 2);
    let dst = Temp::new();
    let target = dst.archive();
    target
        .execute(
            "INSERT INTO readings VALUES(?,1,?,999,NULL,NULL,NULL)",
            params![t, t],
        )
        .unwrap();
    assert_eq!(import(&dst.0, &body).unwrap(), 1);
    assert_eq!(import(&dst.0, &body).unwrap(), 0);
    let merged: Value = serde_json::from_slice(&export(&dst.0, &settings()).unwrap()).unwrap();
    assert_eq!(
        merged["quarters"][0],
        json!([t, t, [999., null, null, null, null], null])
    );
    assert_eq!(merged["quarters"][1], file["quarters"][1]);
}

#[test]
fn a_failed_companion_write_rolls_back_every_insert() {
    let src = Temp::new();
    let db = src.archive();
    let t = recent();
    sample(&db, t, 700);
    sample(&db, t + STEP, 800);
    let dst = Temp::new();
    let target = dst.archive();
    target
        .execute_batch(&format!(
            "CREATE TRIGGER fail BEFORE INSERT ON display_changes WHEN NEW.slot_ms>{t}
        BEGIN SELECT RAISE(ABORT, 'test'); END;"
        ))
        .unwrap();
    assert_eq!(
        import(&dst.0, &export(&src.0, &settings()).unwrap()),
        Err(500)
    );
    for table in ["readings", "particles", "display_changes"] {
        assert_eq!(
            target
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

#[test]
fn untrusted_files_are_rejected_before_any_write() {
    let validate = |body: &[u8]| parse(body).map(drop);
    let dir = Temp::new();
    let t = recent();
    sample(&dir.archive(), t, 700);
    let body = export(&dir.0, &settings()).unwrap();
    let valid: Value = serde_json::from_slice(&body).unwrap();
    for (pointer, value) in [
        ("/format", json!("unrecognized")),
        ("/settings/manual", json!(1200)),
        ("/settings/effect", json!("unknown")),
        ("/settings/offsets/3/0", json!(9999999)),
        ("/quarters/0/0", json!(t + 1)),
        ("/quarters/0/1", json!(t - 6001)),
        ("/quarters/0/2/4", json!(1000)),
        ("/quarters/0/2/2", Value::Null),
        ("/quarters/0/3/4", json!(-1)),
    ] {
        let mut bad = valid.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        assert_eq!(
            validate(&serde_json::to_vec(&bad).unwrap()),
            Err(422),
            "{pointer}"
        );
    }
    let mut bad = valid.clone();
    bad["settings"]["web_enabled"] = json!(false);
    assert_eq!(validate(&serde_json::to_vec(&bad).unwrap()), Err(422));
    bad = valid.clone();
    bad["quarters"]
        .as_array_mut()
        .unwrap()
        .push(valid["quarters"][0].clone());
    assert_eq!(validate(&serde_json::to_vec(&bad).unwrap()), Err(422));
    assert_eq!(validate(&vec![b' '; MAX_BYTES + 1]), Err(413));
}

#[test]
fn foreign_databases_and_final_symlinks_are_refused() {
    let tmp = Temp::new();
    let db = tmp.archive();
    db.execute_batch("PRAGMA application_id=1").unwrap();
    assert_eq!(export(&tmp.0, &settings()), Err(500));
    db.execute_batch("PRAGMA application_id=0x4c414831")
        .unwrap();
    let link = Temp::new();
    std::os::unix::fs::symlink(tmp.path(), link.path()).unwrap();
    assert_eq!(export(&link.0, &settings()), Err(500));
}

#[cfg(feature = "reset-sim")]
#[test]
fn actual_station_archive_round_trip_includes_display_corrections() {
    use air_service::{archive::Archive, history::Window};
    let t = recent();
    let src = Temp::new();
    let mut archive = Archive::open(&src.path()).unwrap();
    let mut offsets = air_offsets::Offsets::default();
    offsets.0[air_offsets::TEMPERATURE].milli = 1800;
    offsets.0[air_offsets::PM25].milli = -1000;
    archive
        .accept_with_offsets(
            t,
            [Some(789.), Some(24.1), Some(42.2), Some(15.)],
            Some(23.),
            offsets,
        )
        .unwrap();
    let body = export(&src.0, &settings()).unwrap();
    let dst = Temp::new();
    let new = Archive::open(&dst.path()).unwrap();
    assert_eq!(import(&dst.0, &body).unwrap(), 1);
    for window in [Window::Day, Window::Month] {
        assert_eq!(
            archive.history(t, window).unwrap(),
            new.history(t, window).unwrap()
        );
        assert_eq!(
            archive
                .display_history_with_offset(t, window, None)
                .unwrap(),
            new.display_history_with_offset(t, window, None).unwrap()
        );
    }
}

/// The recorder keeps its connection open during an import. Its checkpoint
/// and its own later samples win over the imported quarters.
#[cfg(feature = "reset-sim")]
#[test]
fn an_import_never_disturbs_an_active_recorder() {
    use air_service::archive::Archive;
    let t = recent();
    let src = Temp::new();
    let db = src.archive();
    for slot in 0..4 {
        sample(&db, t + slot * STEP, 700 + slot as u32);
    }
    let body = export(&src.0, &settings()).unwrap();

    let dst = Temp::new();
    let mut recorder = Archive::open(&dst.path()).unwrap();
    let own = |n: f32| [Some(n), Some(21.), Some(50.), Some(90.)];
    recorder.accept(t + STEP, own(901.)).unwrap();
    recorder.accept(t + 2 * STEP - 500, own(902.)).unwrap();
    recorder.checkpoint().unwrap();
    assert_eq!(import(&dst.0, &body).unwrap(), 3);

    let read = |sql: &str| -> Vec<(u64, f64)> {
        let db = Connection::open(dst.path()).unwrap();
        let mut q = db.prepare(sql).unwrap();
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(|r| r.unwrap()).collect()
    };
    let quarters = "SELECT slot_ms,co2 FROM readings WHERE is_quarter=1 ORDER BY slot_ms";
    let slots = |values: [f64; 4]| -> Vec<_> { (0..4).map(|i| t + i * STEP).zip(values).collect() };
    assert_eq!(read(quarters), slots([700., 901., 702., 703.]));
    assert_eq!(
        read("SELECT slot_ms,co2 FROM readings WHERE is_quarter=0"),
        [(t + STEP, 902.)]
    );
    // The boundary cycle selects the recorder's sample, 500 ms old. It
    // replaces the imported one together with its companion rows.
    recorder.accept(t + 2 * STEP + 1500, own(903.)).unwrap();
    assert_eq!(read(quarters), slots([700., 901., 902., 703.]));
    let imported = [(t, 7.), (t + 3 * STEP, 7.)];
    assert_eq!(
        read("SELECT slot_ms,value FROM particles ORDER BY slot_ms"),
        imported
    );
    assert_eq!(
        read("SELECT slot_ms,pm25 FROM display_changes ORDER BY slot_ms"),
        imported.map(|(slot, _)| (slot, 8.))
    );
}

#[test]
fn backup_keeps_opt_in_while_the_station_masks_the_switch() {
    let mut nav = App::co2();
    let saved = nav.screen.prefs;
    nav.sync_pm25(false, &saved);
    assert!(!nav.screen.prefs.pm25.enabled);
    let mut data = snapshot(&nav).unwrap();
    assert_eq!(data["pm25_enabled"], true);
    apply(&mut nav, &serde_json::to_vec(&data).unwrap(), &mut |_| true).unwrap();
    assert!(!nav.screen.prefs.pm25.enabled);
    assert_eq!(nav.screen.prefs.pm25.run, saved.pm25.run);
    data["pm25_enabled"] = json!(false);
    assert_eq!(
        apply(&mut nav, &serde_json::to_vec(&data).unwrap(), &mut |_| true),
        Err(409)
    );
}

pub(super) mod power;
mod recovery_cases;
