use super::{binary, Server, STATE};
use air_service::{
    model::Status,
    simulation::{Scenario, Simulation},
    storage::{Database, Recorder, Settings, Window, STEP},
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = env::temp_dir().join(format!(
            "air-sqlite-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir.join("history.sqlite3"))
    }

    fn open(&self) -> Database {
        Database::open(Some(&self.0)).unwrap()
    }

    fn run(&self, args: &[&str]) -> Value {
        let out = binary()
            .args(["--simulate", "--db"])
            .arg(&self.0)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}

#[test]
fn day_replay_restarts_without_duplicates_and_reading_past_hides_future() {
    let f = Fixture::new();
    f.run(&["--scenario", "day", "--pm25-off", "--at-ms", "86400000"]);
    let result = f.run(&["--history", "24h"]);
    assert_eq!(result["scenario"], "day");
    assert_eq!(result["now_ms"], 96 * STEP);
    let count = |key: &str| {
        result["sensors"][key]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v.is_number())
            .count()
    };
    assert_eq!(
        [
            count("co2"),
            count("pm25"),
            count("temperature"),
            count("humidity"),
            count("tvoc")
        ],
        [96, 0, 96, 96, 81]
    );
    let past = f.run(&["--at-ms", "900000", "--history", "24h"]);
    assert!(past["sensors"]["co2"][94].is_null());
    assert_eq!(past["sensors"]["co2"][95], 747.0);
    assert_eq!(result, f.run(&["--history", "24h"]));
    f.run(&["--pm25-on", "--at-ms", "87300000"]);
    let next = f.run(&["--history", "24h"]);
    assert!(next["sensors"]["pm25"][94].is_null());
    assert!(next["sensors"]["pm25"][95].is_number());
    let conn = Connection::open(&f.0).unwrap();
    assert_eq!(
        conn.query_row("SELECT count(*) FROM quarters", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        97
    );
    assert_eq!(
        conn.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}

#[test]
fn service_resumes_checkpoint_and_exposes_settings_and_both_windows() {
    let f = Fixture::new();
    f.run(&["--scenario", "restart", "--pm25-off", "--at-ms", "1800000"]);
    let mut command = binary();
    command.arg("--db").arg(&f.0);
    let server = Server::launch_with(command, 0, 8).unwrap();
    let current = server.request(STATE, 200);
    assert!(current["now_ms"].as_u64().unwrap() >= 2 * STEP);
    assert_eq!(current["sensors"]["pm25"]["powered"], false);
    assert_eq!(current["sensors"].as_object().unwrap().len(), 5);
    assert_eq!(current["indices"], json!({"pmv":0,"poa":85}));
    let get = |path: &str| server.request(&format!("GET /v1/{path} HTTP/1.0\r\n\r\n"), 200);
    let settings = get("settings");
    assert_eq!(settings["settings"]["scenario"], "restart");
    assert_eq!(settings["settings"]["pm25_enabled"], false);
    assert_eq!(settings["settings"]["speed"], 10);
    let day = get("history/24h");
    let month = get("history/30d");
    assert_eq!(day["sensors"]["co2"][94], 747.0);
    assert_eq!(month["sensors"]["co2"][29]["min"], 747.0);
    for (key, expected) in [("pmv", 0), ("poa", 85)] {
        let quarters = day["indices"][key].as_array().unwrap();
        assert_eq!(quarters.len(), 96);
        assert!(quarters[..94].iter().all(Value::is_null));
        assert_eq!(quarters[94], expected);
        assert_eq!(quarters[95], expected);
        let days = month["indices"][key].as_array().unwrap();
        assert_eq!(days.len(), 30);
        assert!(days[..29].iter().all(Value::is_null));
        assert_eq!(days[29], json!({"min":expected,"max":expected}));
    }
    server.request("PUT /v1/settings HTTP/1.0\r\n\r\n", 405);
    drop(server);
    assert_eq!(f.open().settings().unwrap().speed, 10);
}

#[test]
fn interrupted_batch_rolls_back_and_locked_database_retries_without_loss() {
    let f = Fixture::new();
    let mut db = f.open();
    let mut sim = Simulation::new(Scenario::Warm, true);
    assert!(db
        .append(&[sim.advance_to(STEP), sim.advance_to(STEP + 1)])
        .is_err());
    assert_eq!(db.latest(Scenario::Warm).unwrap(), 0);
    let blocker = Connection::open(&f.0).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut recorder = Recorder::new(Settings::default(), 0);
    recorder.advance_to(STEP - 1);
    assert!(!recorder.has_pending());
    recorder.advance_to(STEP);
    assert!(recorder.flush(&mut db).is_err());
    assert!(recorder.has_pending());
    assert_eq!(
        recorder.advance_to(2 * STEP).sensors.co2.status,
        Status::Collecting
    );
    blocker.execute_batch("ROLLBACK").unwrap();
    recorder.flush(&mut db).unwrap();
    assert!(!recorder.has_pending());
    let data = f
        .open()
        .history(Scenario::Warm, 2 * STEP, Window::Day)
        .unwrap();
    assert_eq!(data["sensors"]["co2"][94], 747.0);
    assert_eq!(data["sensors"]["co2"][95], 747.0);
}

#[test]
fn foreign_files_and_newer_schema_are_left_untouched() {
    let f = Fixture::new();
    assert!(Database::open(Some(&f.0.with_file_name("Snow.db"))).is_err());
    let foreign = Connection::open(&f.0).unwrap();
    foreign
        .execute_batch("CREATE TABLE unrelated(v); INSERT INTO unrelated VALUES(1)")
        .unwrap();
    drop(foreign);
    let bytes = fs::read(&f.0).unwrap();
    assert!(Database::open(Some(&f.0)).is_err());
    assert_eq!(fs::read(&f.0).unwrap(), bytes);
    let newer = Fixture::new();
    drop(newer.open());
    Connection::open(&newer.0)
        .unwrap()
        .execute_batch("PRAGMA user_version=99")
        .unwrap();
    let bytes = fs::read(&newer.0).unwrap();
    assert!(Database::open(Some(&newer.0)).is_err());
    assert_eq!(fs::read(&newer.0).unwrap(), bytes);
}

#[test]
fn nulls_real_zero_day_extrema_and_scenario_isolation() {
    let mut db = Database::open(None).unwrap();
    let mut sim = Simulation::new(Scenario::Warm, true);
    let mut a = sim.advance_to(STEP);
    a.sensors.co2.value = Some(99999.0);
    a.sensors.temperature.value = Some(f32::INFINITY);
    a.sensors.humidity.value = Some(0.0);
    a.sensors.tvoc.sampled_ms = Some(0);
    a.sensors.pm25.status = Status::Abnormal;
    let mut b = sim.advance_to(2 * STEP);
    b.sensors.humidity.value = Some(50.0);
    let c = sim.advance_to(96 * STEP);
    db.append(&[a, b, c]).unwrap();
    db.append(&[b]).unwrap();
    let values = db.history(Scenario::Warm, STEP, Window::Day).unwrap();
    for key in ["co2", "temperature", "tvoc", "pm25"] {
        assert!(values["sensors"][key][95].is_null());
    }
    assert_eq!(values["sensors"]["humidity"][95], 0.0);
    assert!(values["indices"]["pmv"][95].is_null());
    assert!(values["indices"]["poa"][95].is_null());
    let monthly = db
        .history(Scenario::Warm, 96 * STEP, Window::Month)
        .unwrap();
    let rh = monthly["sensors"]["humidity"].as_array().unwrap();
    assert_eq!(rh.len(), 30);
    assert!(rh[27].is_null());
    assert_eq!(rh[28]["min"], 0.0);
    assert_eq!(rh[28]["max"], 50.0);
    assert_eq!(rh[29]["min"], rh[29]["max"]);
    assert_eq!(db.latest(Scenario::Cold).unwrap(), 0);
    assert!(db
        .save_settings(Settings {
            speed: 121,
            ..Settings::default()
        })
        .is_err());
    assert_eq!(db.settings().unwrap(), Settings::default());
}

#[test]
fn reset_replay_survives_restart_and_leaves_only_the_affected_slots_empty() {
    let f = Fixture::new();
    let snapshot = f.run(&["--scenario", "reset", "--at-ms", "900000"]);
    assert_eq!(snapshot["reset"]["co2"]["remaining_ms"], 60_000);
    assert_eq!(snapshot["reset"]["tvoc"]["remaining_ms"], 13_900_000);
    assert!(snapshot["sensors"]["co2"]["value"].is_null());
    assert!(snapshot["indices"]["poa"].is_null());
    assert_eq!(snapshot["indices"]["pmv"], 0);
    let saved = f.run(&["--at-ms", "15300000"]);
    assert_eq!(saved["reset"]["tvoc"]["error"], "baseline_save");
    assert_eq!(saved["sensors"]["tvoc"]["status"], "initializing");
    let mut command = binary();
    command.arg("--db").arg(&f.0);
    let server = Server::launch_with(command, 0, 8).unwrap();
    let state = server.request(STATE, 200);
    assert_eq!(state["scenario"], "reset");
    assert_eq!(state["reset"]["co2"]["phase"], "finished");
    assert_eq!(state["reset"]["tvoc"], saved["reset"]["tvoc"]);
    assert_eq!(state["sensors"]["tvoc"]["remaining_ms"], 0);
    assert!(state["sensors"]["tvoc"]["value"].is_null());
    server.request("POST /v1/reset HTTP/1.0\r\n\r\n", 405);
    drop(server);
    let result = f.run(&["--at-ms", "18900000", "--history", "24h"]);
    let last_21 = |key: &str| &result["sensors"][key].as_array().unwrap()[75..];
    assert!(last_21("co2")[0].is_null());
    let poa = &result["indices"]["poa"].as_array().unwrap()[75..];
    assert!(poa[0].is_null());
    assert!(poa[1..].iter().all(|v| v == 85));
    assert!(last_21("co2")[1..].iter().all(Value::is_number));
    assert!(last_21("tvoc")[..20].iter().all(Value::is_null));
    assert!(last_21("tvoc")[20].is_number());
    for key in ["pm25", "temperature", "humidity"] {
        assert!(last_21(key).iter().all(Value::is_number));
    }
}

#[test]
fn separate_fresh_temperature_and_humidity_samples_cannot_create_pmv() {
    let mut db = Database::open(None).unwrap();
    let mut sim = Simulation::new(Scenario::Warm, true);
    let first = sim.advance_to(STEP);
    let mut second = sim.advance_to(2 * STEP);
    let rh = &mut second.sensors.humidity;
    rh.sampled_ms = Some(second.now_ms - 1);
    rh.age_ms = Some(1);
    assert!(db.append(&[first, second]).is_err());
    assert_eq!(db.latest(Scenario::Warm).unwrap(), 0);
    // A genuinely missing channel is allowed, and the other reading survives.
    second.sensors.temperature.value = None;
    db.append(&[first, second]).unwrap();
    let day = db
        .history(Scenario::Warm, second.now_ms, Window::Day)
        .unwrap();
    assert!(day["indices"]["pmv"][94].is_number());
    assert!(day["indices"]["pmv"][95].is_null());
    assert!(day["sensors"]["humidity"][95].is_number());
    assert!(day["indices"]["poa"][95].is_number());
}
