//! Local-air simulation files only. The application id and schema version are
//! checked before running any writes against an existing database.
use super::{Scenario, Snapshot};
use crate::history::{self, database::open_file};
use crate::model::Reading;
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Serialize;
use serde_json::{json, Value};
use std::{error::Error, path::Path, time::Duration};

pub use crate::history::Window;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub const STEP: u64 = 900_000;
const DAY: u64 = 96 * STEP;
const APP_ID: u32 = u32::from_be_bytes(*b"LAIR");

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
pub struct Settings {
    pub scenario: Scenario,
    pub pm25_enabled: bool,
    pub speed: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scenario: Scenario::Warm,
            pm25_enabled: true,
            speed: 1,
        }
    }
}

impl Settings {
    fn validate(self) -> Result<Self> {
        if !(1..=120).contains(&self.speed) {
            return Err("speed must be 1..120".into());
        }
        Ok(self)
    }
}

pub struct Database(Connection);

fn scenario_key(scenario: Scenario) -> String {
    serde_json::to_value(scenario)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

impl Database {
    pub fn open(path: Option<&Path>) -> Result<Self> {
        let mut conn = match path {
            Some(p) => open_file(p, APP_ID)?,
            None => Connection::open_in_memory()?,
        };
        conn.busy_timeout(Duration::from_millis(100))?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id: u32 = tx.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match (id, version) {
            (0, 0)
                if tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
                    r.get::<_, u64>(0)
                })? == 0 =>
            {
                tx.execute_batch(
                    "
                    CREATE TABLE preferences (
                        id INTEGER PRIMARY KEY CHECK(id = 1),
                        settings TEXT NOT NULL
                    ) STRICT;
                    CREATE TABLE quarters (
                        scenario TEXT NOT NULL,
                        at_ms INTEGER NOT NULL CHECK(at_ms > 0 AND at_ms % 900000 = 0),
                        co2 REAL, pm25 REAL, temperature REAL, humidity REAL, tvoc REAL,
                        PRIMARY KEY (scenario, at_ms)
                    ) STRICT, WITHOUT ROWID;",
                )?;
                tx.execute(
                    "INSERT INTO preferences VALUES(1, ?)",
                    [serde_json::to_string(&Settings::default())?],
                )?;
                tx.pragma_update(None, "application_id", APP_ID)?;
                tx.pragma_update(None, "user_version", 1)?;
            }
            (APP_ID, 1) => {}
            _ => return Err("unsupported local-air database or schema version".into()),
        }
        tx.commit()?;
        Ok(Self(conn))
    }

    pub fn settings(&self) -> Result<Settings> {
        let text: String =
            self.0
                .query_row("SELECT settings FROM preferences WHERE id=1", [], |r| {
                    r.get(0)
                })?;
        serde_json::from_str::<Settings>(&text)?.validate()
    }

    pub fn save_settings(&self, settings: Settings) -> Result<()> {
        let text = serde_json::to_string(&settings.validate()?)?;
        if self
            .0
            .execute("UPDATE preferences SET settings=? WHERE id=1", [text])?
            != 1
        {
            return Err("preferences row missing".into());
        }
        Ok(())
    }

    pub fn latest(&self, scenario: Scenario) -> rusqlite::Result<u64> {
        self.0.query_row(
            "SELECT coalesce(max(at_ms),0) FROM quarters WHERE scenario=?",
            [scenario_key(scenario)],
            |row| row.get(0),
        )
    }

    pub fn append(&mut self, snapshots: &[Snapshot]) -> rusqlite::Result<()> {
        if snapshots.is_empty() {
            return Ok(());
        }
        let tx = self.0.transaction()?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO quarters
                (scenario,at_ms,co2,pm25,temperature,humidity,tvoc) VALUES (?,?,?,?,?,?,?)
                ON CONFLICT(scenario,at_ms) DO NOTHING",
            )?;
            for s in snapshots {
                if !s.simulated || s.version != 1 {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                let channels = s.sensors;
                let value =
                    |r: Reading| r.fresh_value(r.sampled_ms.and_then(|t| s.now_ms.checked_sub(t)));
                let temperature = value(channels.temperature);
                let humidity = value(channels.humidity);
                // The archive stores only one time per row. Reject a malformed
                // pair before discarding the two original acquisition times.
                if temperature.is_some() && humidity.is_some() && !channels.climate_paired() {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                insert.execute(params![
                    scenario_key(s.scenario),
                    s.now_ms,
                    value(channels.co2),
                    value(channels.pm25),
                    temperature,
                    humidity,
                    value(channels.tvoc)
                ])?;
            }
        }
        tx.commit()
    }

    pub fn history(&self, scenario: Scenario, now: u64, window: Window) -> rusqlite::Result<Value> {
        let (name, step, count) = match window {
            Window::Day => ("24h", STEP, 96),
            Window::Month => ("30d", DAY, 30),
        };
        let end = now / step * step;
        let start = end.saturating_sub((count - 1) * step);
        let mut statement = self.0.prepare(
            "SELECT at_ms,co2,temperature,humidity,tvoc,pm25
            FROM quarters WHERE scenario=? AND at_ms BETWEEN ? AND ? ORDER BY at_ms",
        )?;
        let rows = statement.query(params![scenario_key(scenario), start, now])?;
        let columns = history::series(rows, window, now, 0)?;
        let mut data = json!({"version":1, "simulated":true, "scenario":scenario, "now_ms":now,
            "window":name, "end_ms":end, "step_ms":step});
        columns.attach(&mut data);
        Ok(data)
    }
}

/// Sample exact boundaries even when a fast replay skips multiple intervals.
/// The caller owns pending rows until their transaction commits successfully.
pub struct Recorder {
    sim: crate::simulation::Simulation,
    next: u64,
    pending: Vec<Snapshot>,
}

impl Recorder {
    pub fn new(settings: Settings, latest: u64) -> Self {
        Self {
            sim: crate::simulation::Simulation::new(settings.scenario, settings.pm25_enabled),
            next: latest + STEP,
            pending: Vec::new(),
        }
    }

    pub fn advance_to(&mut self, now: u64) -> Snapshot {
        while self.next <= now {
            self.pending.push(self.sim.advance_to(self.next));
            self.next += STEP;
        }
        self.sim.advance_to(now)
    }

    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn flush(&mut self, database: &mut Database) -> rusqlite::Result<()> {
        database.append(&self.pending)?;
        self.pending.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_full_keeps_whole_batch_for_retry() {
        let mut db = Database::open(None).unwrap();
        // Limit just this connection, never fill the host filesystem.
        db.0.execute_batch("PRAGMA max_page_count=3").unwrap();
        let mut recorder = Recorder::new(Settings::default(), 0);
        recorder.advance_to(192 * STEP);
        let error = recorder.flush(&mut db).unwrap_err();
        assert_eq!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DiskFull)
        );
        assert!(recorder.has_pending());
        assert_eq!(db.latest(Scenario::Warm).unwrap(), 0);
        db.0.execute_batch("PRAGMA max_page_count=100").unwrap();
        recorder.flush(&mut db).unwrap();
        assert!(!recorder.has_pending());
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM quarters", [], |r| r.get::<_, u32>(0))
                .unwrap(),
            192
        );
    }
}
