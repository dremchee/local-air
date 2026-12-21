use super::super::{history, parse, recovery::recover, restore, RestoreStep};
use super::{export, params, recent, sample, settings, snapshot, Connection, Temp, Value, STEP};
use crate::web::backup_data::{apply, check};
use crate::{
    app::preferences::Preferences,
    locale::Locale,
    nav::{Navigation, Page},
};
use std::{env, fs, os::unix::fs::MetadataExt, path::Path, process::Command};

const CHECKPOINT: &str = "CGS1_TEST_RESTORE_EXIT_AT";
const RECOVERY: &str = "CGS1_TEST_RESTORE_RECOVERY";
const PRIVATE: &[(&str, &[u8])] = &[
    ("wifi.json", b"test Wi-Fi credentials"),
    ("mqtt.json", b"test MQTT credentials"),
    ("web-login.v1", b"test web credentials"),
    ("weather.json", b"test weather preferences"),
    ("ota/installed", b"test installed version"),
];

pub(in crate::services::backup) fn checkpoint(label: &str) {
    if std::env::var("CGS1_TEST_RESTORE_EXIT_AT").is_ok_and(|at| at == label) {
        std::process::exit(91);
    }
}

fn quarters(dir: &Path) -> Vec<Value> {
    let body = export(dir, &settings()).unwrap();
    let value: Value = serde_json::from_slice(&body).unwrap();
    value["quarters"].as_array().unwrap().clone()
}

struct Setup {
    dir: Temp,
    slot: u64,
    original: Preferences,
    restored: Preferences,
    old_history: Vec<Value>,
    merged_history: Vec<Value>,
}

impl Setup {
    fn new() -> Self {
        let slot = recent();
        let source = Temp::new();
        let db = source.archive();
        sample(&db, slot, 700);
        sample(&db, slot + STEP, 800);
        sample(&db, slot + 2 * STEP, 900);
        db.execute("UPDATE state SET value='source-only'", [])
            .unwrap();
        drop(db);

        let mut nav = Navigation::co2();
        nav.can_pm25 = true;
        nav.screen.prefs.manual = 750;
        nav.screen.prefs.automatic = false;
        nav.screen.prefs.locale = Locale::Fr;
        nav.screen.prefs.offsets.0[1].milli = 125;
        nav.screen.prefs.pm25.enabled = true;
        nav.screen.prefs.percent = true;
        let body = export(&source.0, &snapshot(&nav).unwrap()).unwrap();

        let dir = Temp::new();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir.0, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.0.join("backup.json"), body).unwrap();
        fs::create_dir(dir.0.join("ota")).unwrap();
        for &(name, data) in PRIVATE {
            fs::write(dir.0.join(name), data).unwrap();
        }

        let mut original = Preferences::default();
        original.manual = 125;
        original.pm25.enabled = false;
        original.pm25.run = 41;
        original.co2_calibration_run = 27;
        original.co2_abc = Some(false);
        original.tvoc_reset_run = 88;
        original.tvoc_warning_dismissed = true;
        original.web_enabled = true;
        original.correction = 3600;
        original.location = crate::location::Selection::from_key("Europe/Moscow");
        original.save(&dir.0).unwrap();

        let mut restored = original;
        restored.manual = 750;
        restored.automatic = false;
        restored.locale = Locale::Fr;
        restored.offsets.0[1].milli = 125;
        restored.pm25.enabled = true;
        restored.pm25.run += 1;
        restored.percent = true;

        let db = dir.archive();
        sample(&db, slot - STEP, 600);
        sample(&db, slot, 999);
        // The entire local acquisition, including both companions, wins.
        db.execute("UPDATE particles SET value=9 WHERE slot_ms=?", [slot])
            .unwrap();
        db.execute(
            "UPDATE display_changes SET humidity=45 WHERE slot_ms=?",
            [slot],
        )
        .unwrap();
        // A recorder checkpoint at a slot that will also receive an imported quarter.
        db.execute(
            "INSERT INTO readings VALUES(?,0,?,1234,23,55,17)",
            params![slot + STEP, slot + STEP - 200],
        )
        .unwrap();
        db.execute(
            "INSERT INTO particles VALUES(?,0,?,19)",
            params![slot + STEP, slot + STEP - 200],
        )
        .unwrap();
        drop(db);

        let old_history = quarters(&dir.0);
        let mut merged_history = old_history.clone();
        merged_history.extend(quarters(&source.0).into_iter().skip(1));
        Self {
            dir,
            slot,
            original,
            restored,
            old_history,
            merged_history,
        }
    }

    fn marker(&self, present: bool) {
        let path = self.dir.0.join(device_paths::RESTORE_MARKER);
        if present {
            let m = fs::symlink_metadata(path).unwrap();
            assert!(m.is_file());
            assert_eq!(m.nlink(), 1);
            assert_eq!(m.mode() & 0o7777, 0o600);
        } else {
            assert!(!path.exists());
        }
    }

    fn profile(&self, restored: bool) {
        assert_eq!(
            Preferences::load_station(&self.dir.0, "").unwrap(),
            if restored {
                self.restored
            } else {
                self.original
            }
        );
        for &(name, data) in PRIVATE {
            assert_eq!(fs::read(self.dir.0.join(name)).unwrap(), data, "{name}");
        }
    }

    fn history(&self, restored: bool) {
        let expected = if restored {
            &self.merged_history
        } else {
            &self.old_history
        };
        assert_eq!(&quarters(&self.dir.0), expected);
        let db = Connection::open(self.dir.path()).unwrap();
        for table in ["readings", "particles", "display_changes"] {
            let count: usize = db
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(
                count,
                expected.len() + usize::from(table != "display_changes"),
                "{table}"
            );
        }
        let state: Vec<(String, String)> = db
            .prepare("SELECT key,value FROM state")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(state, [("secret".into(), "never-export".into())]);
        let checkpoint: (u64, f64, f64, f64, f64, f64) = db
            .query_row(
                "SELECT r.observed_ms,r.co2,r.temperature,r.humidity,r.tvoc,p.value
             FROM readings r JOIN particles p USING(slot_ms,is_quarter,observed_ms)
             WHERE r.slot_ms=? AND r.is_quarter=0",
                [self.slot + STEP],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            checkpoint,
            (self.slot + STEP - 200, 1234., 23., 55., 17., 19.)
        );
    }

    fn clean(&self, restored: bool) {
        self.marker(false);
        self.profile(restored);
        self.history(restored);
        assert!(history::pending(&self.dir.0).unwrap().is_none());
    }

    fn recover(&self) -> bool {
        recover(&self.dir.0).unwrap()
    }
}

fn run_restore(dir: &Path) -> Result<usize, u16> {
    let mut nav = Navigation::co2();
    nav.can_pm25 = true;
    nav.page = Page::Web;
    nav.screen.prefs = Preferences::load_station(dir, "").unwrap();
    let backup = parse(&fs::read(dir.join("backup.json")).unwrap())?;
    restore(dir, backup, |request, profile| match request {
        RestoreStep::Check => check(&nav, profile).map(drop),
        RestoreStep::Apply => {
            apply(&mut nav, profile, &mut |n| n.screen.prefs.save(dir).is_ok()).map(drop)
        }
    })
}

fn interrupt(dir: &Path, label: &str, recovering: bool) {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", "services::backup::tests::power::child"])
        .current_dir(dir)
        .env(CHECKPOINT, label)
        .env_remove(RECOVERY);
    if recovering {
        command.env(RECOVERY, "1");
    }
    let output = command.output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(91),
        "did not reach {label} (recovering={recovering}): {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn child() {
    if env::var_os(CHECKPOINT).is_none() {
        return;
    }
    let dir = env::current_dir().unwrap();
    if env::var_os(RECOVERY).is_some() {
        recover(&dir).unwrap();
    } else {
        run_restore(&dir).unwrap();
    }
    panic!("expected power loss at the selected checkpoint");
}

#[test]
fn process_loss_at_each_restore_step() {
    for label in [
        "prepared",
        "published",
        "before-commit",
        "committed",
        "saved",
        "cleared",
        "finished",
    ] {
        let setup = Setup::new();
        interrupt(&setup.dir.0, label, false);
        let committed = matches!(label, "committed" | "saved" | "cleared" | "finished");
        let saved = matches!(label, "saved" | "cleared" | "finished");
        let pending = !matches!(label, "prepared" | "finished");
        setup.marker(pending);
        setup.profile(saved);
        // Recovery must itself be able to open the hot journal at before-commit.
        if committed {
            setup.history(true);
        }
        assert_eq!(setup.recover(), pending, "{label}");
        setup.clean(committed);
        assert!(!setup.recover());
        setup.clean(committed);
        if !committed {
            // Neither an unpublished temporary marker nor a rolled-back SQL
            // transaction may stop the operator from retrying the import.
            assert_eq!(run_restore(&setup.dir.0), Ok(2));
            setup.clean(true);
        }
    }
}

#[test]
fn process_loss_at_each_recovery_step() {
    for label in ["saved", "cleared", "finished"] {
        let setup = Setup::new();
        interrupt(&setup.dir.0, "committed", false);
        setup.marker(true);
        setup.profile(false);
        interrupt(&setup.dir.0, label, true);
        let pending = label != "finished";
        setup.marker(pending);
        setup.profile(true);
        setup.history(true);
        assert_eq!(setup.recover(), pending, "{label}");
        setup.clean(true);
        assert!(!setup.recover());
        setup.clean(true);
    }
}
