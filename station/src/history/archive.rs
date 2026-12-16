//! Wall-clock device history. Deliberately separate from simulations (LAIR) and traces (LOBS).
use super::{
    database::{open_file, resolve_parent},
    series_by_date, valid, Window,
};
use crate::sensors::trh::Heat;
use air_offsets::{Offsets, CO2, HUMIDITY, PM25, TEMPERATURE, TVOC};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Value};
use std::{error::Error, path::Path, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ID: u32 = u32::from_be_bytes(*b"LAH1");
pub(crate) const STEP: u64 = 900_000;
const TOLERANCE: u64 = 6000;

/// Only these samples can ever become chart points. Checkpoints remain raw.
pub(crate) fn quarter_candidate(at: u64) -> bool {
    let elapsed = at % STEP;
    elapsed == 0 || STEP - elapsed <= TOLERANCE
}

const DAY: u64 = 96 * STEP;
const RETENTION: u64 = 31 * DAY;
/// Calendar days for requests without a zone: Europe/Moscow on this CGS1.
/// The SQL view `daily` uses the same '+3 hours'. Stored slots are always UTC.
pub const DEFAULT_DAY_OFFSET_S: u32 = 3 * 3600;
const OFFSET: u64 = DEFAULT_DAY_OFFSET_S as u64 * 1000;
pub const CHANNELS: [&str; 4] = ["co2", "temperature", "humidity", "tvoc"];
pub type Values = [Option<f32>; 4];

/// Thirty UTC intervals in seconds, bounded by the archive's rolling retention.
/// A cold HTTP server can check their shape before it has a clock to compare.
pub fn valid_day_starts(starts: &[u64; 31], now_ms: Option<u64>) -> bool {
    starts[30] <= i64::MAX as u64 / 1000
        && starts
            .windows(2)
            .all(|pair| (20 * 3600..=28 * 3600).contains(&pair[1].saturating_sub(pair[0])))
        && starts[30] - starts[0] <= RETENTION / 1000
        && now_ms.is_none_or(|now| (starts[29]..starts[30]).contains(&(now / 1000)))
}

pub struct Archive {
    pub(crate) db: Connection,
    pending: Option<Sample>,
    // A quarter that hit SQLITE_BUSY, its slot and the attempts made so far.
    deferred: Option<(u64, Sample, u32)>,
    // The last sample before a clock fault. It may only become a checkpoint.
    stranded: Option<Sample>,
    high: u64,
}

/// Opening the database and finishing a shutdown can wait for readers.
const WRITE_BUSY: Duration = Duration::from_millis(2500);
/// During acquisition even a single 2 s stall would reset the climate filter.
const POLL_BUSY: Duration = Duration::from_millis(100);
/// Five later 2 s cycles give a busy quarter about ten seconds to commit.
const BUSY_RETRIES: u32 = 5;

/// A concurrent reader or another writer held the lock beyond the busy timeout.
pub fn is_busy(e: &(dyn Error + 'static)) -> bool {
    matches!(
        e.downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

#[derive(Clone, Copy)]
struct Sample {
    at: u64,
    values: Values,
    pm25: Option<f32>,
    offsets: Offsets,
    // Last valid SHT3x cycle, in seconds since the Unix epoch, and its filter state.
    heat: Option<(u64, Heat)>,
}

impl Sample {
    /// Only changed channels need a second value. Never correct a missing sample.
    fn store_display_changes(self, tx: &rusqlite::Transaction<'_>, slot: u64) -> Result<()> {
        let changed = |index, raw: Option<f32>| -> Result<Option<f64>> {
            let Some(raw) = raw.filter(|_| self.offsets.set_for(index)) else {
                return Ok(None);
            };
            // Match the panel's /v1/state path. Widening a binary f32 directly
            // can put the adjusted reading just above a colour threshold.
            let raw: f64 = serde_json::from_str(&serde_json::to_string(&raw)?)?;
            let value = self.offsets.apply(index, raw);
            Ok((value != raw).then_some(value))
        };
        let [co2, temp, rh, tvoc] = self.values;
        // Offsets follow panel order, whereas readings follow archive order.
        let changes = [
            changed(CO2, co2)?,
            changed(TEMPERATURE, temp)?,
            changed(HUMIDITY, rh)?,
            changed(TVOC, tvoc)?,
            changed(PM25, self.pm25)?,
        ];
        if changes.iter().any(Option::is_some) {
            let [co2, temp, rh, tvoc, pm25] = changes;
            tx.execute(
                "INSERT OR REPLACE INTO display_changes VALUES(?,?,?,?,?,?,?)",
                params![slot, self.at, co2, temp, rh, tvoc, pm25],
            )?;
        } else {
            tx.execute("DELETE FROM display_changes WHERE slot_ms=?", [slot])?;
        }
        Ok(())
    }
}

fn has_table(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?)",
        [name],
        |r| r.get(0),
    )
}

impl Archive {
    pub(crate) fn set_sampling(&self, active: bool) -> Result<()> {
        self.db
            .busy_timeout(if active { POLL_BUSY } else { WRITE_BUSY })?;
        Ok(())
    }

    pub fn open(path: &Path) -> Result<Self> {
        let mut db = open_file(path, ID)?;
        db.busy_timeout(WRITE_BUSY)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA max_page_count=512;",
        )?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let id: u32 = tx.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        let version: u32 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if id == 0
            && version == 0
            && tx.query_row("SELECT count(*) FROM sqlite_schema", [], |r| {
                r.get::<_, i32>(0)
            })? == 0
        {
            tx.execute_batch("PRAGMA application_id=0x4c414831;
                PRAGMA user_version=1;
                CREATE TABLE readings(
                    slot_ms INTEGER NOT NULL, is_quarter INTEGER NOT NULL CHECK(is_quarter IN (0,1)),
                    observed_ms INTEGER NOT NULL, co2 REAL, temperature REAL, humidity REAL, tvoc REAL,
                    PRIMARY KEY(slot_ms,is_quarter)
                ) STRICT, WITHOUT ROWID;
                CREATE TABLE state(key TEXT PRIMARY KEY,value TEXT NOT NULL) STRICT, WITHOUT ROWID;
                CREATE VIEW quarters AS SELECT slot_ms,observed_ms,co2,temperature,humidity,tvoc
                    FROM readings WHERE is_quarter=1;
                CREATE VIEW daily AS SELECT date(slot_ms/1000,'unixepoch','+3 hours') AS day,
                    sensor,min(value) AS low,max(value) AS high,count(value) AS samples
                    FROM channels WHERE value IS NOT NULL GROUP BY day,sensor;")?;
        } else if id != ID || version != 1 {
            return Err("unexpected history format".into());
        }
        // Old binaries insert seven positional fields into readings. Keep that
        // table and the v1 marker intact, including after reverting the binary.
        if !has_table(&tx, "particles")? {
            tx.execute_batch(
                "CREATE TABLE particles(
                    slot_ms INTEGER NOT NULL, is_quarter INTEGER NOT NULL CHECK(is_quarter IN (0,1)),
                    observed_ms INTEGER NOT NULL, value REAL NOT NULL CHECK(value BETWEEN 0 AND 999),
                    PRIMARY KEY(slot_ms,is_quarter)
                ) STRICT, WITHOUT ROWID;
                DROP VIEW IF EXISTS channels;
                CREATE VIEW channels AS
                    SELECT slot_ms,'co2' AS sensor,co2 AS value FROM quarters UNION ALL
                    SELECT slot_ms,'temperature',temperature FROM quarters UNION ALL
                    SELECT slot_ms,'humidity',humidity FROM quarters UNION ALL
                    SELECT slot_ms,'tvoc',tvoc FROM quarters UNION ALL
                    SELECT slot_ms,'pm25',value FROM readings
                        JOIN particles USING(slot_ms,is_quarter,observed_ms) WHERE is_quarter=1;",
            )?;
        }
        // Checkpoints and the original LAH1 views remain raw. This table is
        // sparse, with at most one row per quarter and NULL for unchanged values.
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS display_changes(
                slot_ms INTEGER PRIMARY KEY, observed_ms INTEGER NOT NULL,
                co2 REAL, temperature REAL, humidity REAL, tvoc REAL, pm25 REAL,
                CHECK(coalesce(co2, temperature, humidity, tvoc, pm25) IS NOT NULL)
            ) STRICT, WITHOUT ROWID;",
        )?;
        let high = tx.query_row(
            "SELECT coalesce(max(observed_ms),0) FROM readings",
            [],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(Self {
            db,
            pending: None,
            deferred: None,
            stranded: None,
            high,
        })
    }

    pub fn read_only(path: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(
            resolve_parent(path)?,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(Duration::from_millis(500))?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
        if db.query_row("PRAGMA application_id", [], |r| r.get::<_, u32>(0))? != ID
            || db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? != 1
        {
            return Err("unexpected history format".into());
        }
        // A checkpoint can be newer than the quarter in the same slot. A
        // quarter itself can be observed up to 6 s before its label. Both
        // rows in the newest slot are covered by the primary key lookup.
        let high = db.query_row(
            "SELECT coalesce(max(observed_ms),0) FROM readings
             WHERE slot_ms=(SELECT max(slot_ms) FROM readings)",
            [],
            |r| r.get(0),
        )?;
        Ok(Self {
            db,
            pending: None,
            deferred: None,
            stranded: None,
            high,
        })
    }

    /// Legacy clients and the CLI use Moscow dates. Quarter slots are always UTC.
    pub fn history(&self, now: u64, window: Window) -> Result<Value> {
        self.history_with_offset(now, window, None)
    }

    /// The display may request local calendar days without changing the recorder's UTC clock.
    /// Offsets differing by a whole day have identical UTC boundaries and relative day indices.
    pub fn history_with_offset(
        &self,
        now: u64,
        window: Window,
        day_offset_s: Option<i32>,
    ) -> Result<Value> {
        self.fixed_history(now, window, day_offset_s, false)
    }

    /// Each quarter uses its own measurement-time corrections, before daily aggregation.
    pub fn display_history_with_offset(
        &self,
        now: u64,
        window: Window,
        day_offset_s: Option<i32>,
    ) -> Result<Value> {
        self.fixed_history(now, window, day_offset_s, true)
    }

    fn fixed_history(
        &self,
        now: u64,
        window: Window,
        day_offset_s: Option<i32>,
        display: bool,
    ) -> Result<Value> {
        let offset = match (window, day_offset_s) {
            (_, None) => OFFSET,
            (Window::Month, Some(s @ -86399..=86399)) => s.rem_euclid(86400) as u64 * 1000,
            _ => return Err("invalid calendar offset".into()),
        };
        let (name, step, count, end) = match window {
            Window::Day => ("24h", STEP, 96, now / STEP * STEP),
            Window::Month => (
                "30d",
                DAY,
                30,
                ((now + offset) / DAY * DAY).saturating_sub(offset),
            ),
        };
        let first = end.saturating_sub((count - 1) * step);
        let date = |ms: u64| ((ms + offset) / DAY) as i32;
        let (sensors, indices) = self.quarters(first, now, window, &date, display)?;
        let mut data = json!({"simulated":false,"window":name,"now_ms":now,"start_ms":first,
                "end_ms":end,"step_ms":step,"sensors":sensors,"indices":indices});
        match (window, day_offset_s) {
            (_, Some(seconds)) => data["day_offset_s"] = json!(seconds),
            // The panel treats day_offset_s as an explicit request and rejects
            // it in a legacy response. Name the implicit calendar separately.
            (Window::Month, None) => data["default_day_offset_s"] = json!(DEFAULT_DAY_OFFSET_S),
            (Window::Day, None) => {}
        }
        if display {
            data["offsets_applied"] = json!(true);
        }
        Ok(data)
    }

    /// Local midnights in UTC seconds, including tomorrow's exclusive boundary.
    /// As in the other history methods, now and the response timestamps use ms.
    pub fn history_by_days(&self, now: u64, starts: &[u64; 31]) -> Result<Value> {
        self.calendar_history(now, starts, false)
    }

    /// Display values grouped by the requested calendar, including short and long days.
    pub fn display_history_by_days(&self, now: u64, starts: &[u64; 31]) -> Result<Value> {
        self.calendar_history(now, starts, true)
    }

    fn calendar_history(&self, now: u64, starts: &[u64; 31], display: bool) -> Result<Value> {
        if !valid_day_starts(starts, Some(now)) {
            return Err("invalid calendar boundaries".into());
        }
        let first = starts[0] * 1000;
        let date = |ms: u64| starts.partition_point(|&start| start <= ms / 1000) as i32;
        let (sensors, indices) = self.quarters(first, now, Window::Month, &date, display)?;
        let mut data = json!({"simulated":false,"window":"30d","now_ms":now,"start_ms":first,
            "end_ms":starts[29] * 1000,"step_ms":null,"day_starts_s":starts,
            "sensors":sensors,"indices":indices});
        if display {
            data["offsets_applied"] = json!(true);
        }
        Ok(data)
    }

    fn quarters(
        &self,
        first: u64,
        now: u64,
        window: Window,
        date: &dyn Fn(u64) -> i32,
        display: bool,
    ) -> rusqlite::Result<(Value, Value)> {
        // An older writer can overwrite readings without updating either
        // companion table. Join only the same acquisition cycle.
        let particles = has_table(&self.db, "particles")?;
        let changed = display && particles && has_table(&self.db, "display_changes")?;
        let sql = if changed {
            "SELECT slot_ms,r.co2,r.temperature,r.humidity,r.tvoc,value,
                    d.co2,d.temperature,d.humidity,d.tvoc,d.pm25
                FROM readings r LEFT JOIN particles USING(slot_ms,is_quarter,observed_ms)
                LEFT JOIN display_changes d USING(slot_ms,observed_ms)
                WHERE is_quarter=1 AND slot_ms BETWEEN ? AND ? ORDER BY slot_ms"
        } else if particles {
            "SELECT slot_ms,co2,temperature,humidity,tvoc,value FROM readings
                LEFT JOIN particles USING(slot_ms,is_quarter,observed_ms)
                WHERE is_quarter=1 AND slot_ms BETWEEN ? AND ? ORDER BY slot_ms"
        } else {
            "SELECT slot_ms,co2,temperature,humidity,tvoc,NULL
                FROM quarters WHERE slot_ms BETWEEN ? AND ? ORDER BY slot_ms"
        };
        let mut q = self.db.prepare(sql)?;
        let rows = q.query([first, now])?;
        series_by_date(rows, window, now, date, changed)
    }

    pub fn connection(&self) -> &Connection {
        &self.db
    }

    pub(crate) fn get(&self, key: &str) -> Result<Option<String>> {
        use rusqlite::OptionalExtension;
        Ok(self
            .db
            .query_row("SELECT value FROM state WHERE key=?", [key], |r| r.get(0))
            .optional()?)
    }

    pub(crate) fn put(&self, key: &str, value: &str) -> Result<()> {
        Self::write_state(&self.db, key, value)
    }

    fn write_state(db: &Connection, key: &str, value: &str) -> Result<()> {
        db.execute(
            "INSERT INTO state VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value
             WHERE state.value!=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    fn store(&mut self, slot: u64, quarter: bool, sample: Sample) -> Result<()> {
        let tx = self.db.transaction()?;
        Self::write_sample(&tx, slot, quarter, sample)?;
        tx.commit()?;
        self.high = self.high.max(sample.at);
        Ok(())
    }

    fn write_sample(
        tx: &rusqlite::Transaction<'_>,
        slot: u64,
        quarter: bool,
        sample: Sample,
    ) -> Result<()> {
        let Sample {
            at,
            values: v,
            pm25,
            ..
        } = sample;
        // Include the current quarter and allow for longer local days.
        let cutoff = slot.saturating_sub(RETENTION - STEP);
        // Release expired pages before a B-tree split can hit max_page_count.
        // On any later failure the same transaction restores the expired rows.
        tx.execute("DELETE FROM readings WHERE slot_ms<?", [cutoff])?;
        tx.execute("DELETE FROM particles WHERE slot_ms<?", [cutoff])?;
        tx.execute("DELETE FROM display_changes WHERE slot_ms<?", [cutoff])?;
        let changed = tx.execute("INSERT INTO readings VALUES(?,?,?,?,?,?,?)
            ON CONFLICT(slot_ms,is_quarter) DO UPDATE SET observed_ms=excluded.observed_ms,
            co2=excluded.co2,temperature=excluded.temperature,humidity=excluded.humidity,tvoc=excluded.tvoc
            WHERE excluded.observed_ms > readings.observed_ms",
            params![slot,quarter,at,v[0],v[1],v[2],v[3]])?;
        if changed != 0 {
            if let Some(value) = pm25 {
                tx.execute(
                    "INSERT OR REPLACE INTO particles VALUES(?,?,?,?)",
                    params![slot, quarter, at, value],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM particles WHERE slot_ms=? AND is_quarter=?",
                    params![slot, quarter],
                )?;
            }
            if quarter {
                sample.store_display_changes(tx, slot)?;
            }
            if let Some(heat) = sample.heat {
                Self::write_state(tx, "heat", &serde_json::to_string(&heat)?)?;
            }
        }
        Ok(())
    }

    // A plausible but far-future RTC must not age out the entire archive
    // on the first write. A confirmed restoration may deliberately span a longer gap.
    pub(crate) fn boot_clock_valid(&self, at: u64) -> bool {
        self.clock_valid(at)
            && (!self.has_history() || at / STEP < self.high / STEP + RETENTION / STEP)
    }

    pub(crate) fn has_history(&self) -> bool {
        self.high != 0
    }

    pub(crate) fn clock_floor_ms(&self) -> u64 {
        self.high.max(1_577_836_800_000)
    }

    pub(crate) fn clock_valid(&self, at: u64) -> bool {
        (self.clock_floor_ms()..4_102_444_800_000).contains(&at)
    }

    /// Only a fresh cycle at or before a boundary may represent that boundary.
    /// Short sessions keep a distinct checkpoint, never a fabricated quarter.
    pub fn accept(&mut self, at: u64, v: Values) -> Result<bool> {
        self.accept_with_pm(at, v, None)
    }

    pub fn accept_with_pm(&mut self, at: u64, v: Values, pm25: Option<f32>) -> Result<bool> {
        self.accept_with_offsets(at, v, pm25, Offsets::default())
    }

    /// Keep the offsets from the selected sample, even if they change across the boundary.
    pub fn accept_with_offsets(
        &mut self,
        at: u64,
        v: Values,
        pm25: Option<f32>,
        offsets: Offsets,
    ) -> Result<bool> {
        self.accept_station(at, v, pm25, offsets, None)
    }

    pub(crate) fn accept_station(
        &mut self,
        at: u64,
        v: Values,
        pm25: Option<f32>,
        offsets: Offsets,
        heat: Option<Heat>,
    ) -> Result<bool> {
        if !self.clock_valid(at) || self.pending.is_some_and(|prev| at < prev.at) {
            return Err("untrusted or backwards device clock".into());
        }
        if v.iter().flatten().any(|x| !valid(*x))
            || pm25.is_some_and(|x| !(0.0..=999.0).contains(&x))
        {
            return Err("invalid measurement".into());
        }
        let slot = at / STEP * STEP;
        let sample = Sample {
            at,
            values: v,
            pm25,
            offsets,
            // A failed read must not refresh the filter's age. A quarter
            // selected from the previous cycle retains that cycle's heat.
            heat: heat.map(|h| (at / 1000, h)).or_else(|| self.pending?.heat),
        };
        let mut written = match self.deferred {
            Some((slot, quarter, _)) => self.store_or_defer(slot, quarter)?,
            None => false,
        };
        if slot == at {
            written |= self.store_or_defer(slot, sample)?;
        } else if let Some(prev) = self.pending {
            if prev.at < slot && slot - prev.at <= TOLERANCE && at - slot <= TOLERANCE {
                written |= self.store_or_defer(slot, prev)?;
            }
        }
        self.pending = Some(sample);
        Ok(written)
    }

    pub(crate) fn quarter_pending(&self) -> bool {
        self.deferred.is_some()
    }

    /// Keep a busy quarter in memory for a few cycles. Persistent contention
    /// becomes an ordinary error, which is no longer classified as busy.
    fn store_or_defer(&mut self, slot: u64, quarter: Sample) -> Result<bool> {
        match self.store(slot, true, quarter) {
            Ok(()) => {
                if self.deferred.is_some_and(|d| d.0 == slot) {
                    self.deferred = None;
                }
                Ok(true)
            }
            Err(e) if is_busy(&*e) => {
                let attempts = 1 + self.deferred.filter(|d| d.0 == slot).map_or(0, |d| d.2);
                if attempts > BUSY_RETRIES {
                    return Err(format!("history stayed busy for quarter {slot}: {e}").into());
                }
                eprintln!("history busy, quarter {slot} deferred ({attempts}/{BUSY_RETRIES})");
                self.deferred = Some((slot, quarter, attempts));
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    /// End a continuous run of valid samples. A later correction must not
    /// turn the last reading before a clock fault into a new quarter.
    pub(crate) fn interrupt(&mut self) -> Result<()> {
        self.stranded = self.pending.take().or(self.stranded);
        self.checkpoint()
    }

    /// A deferred quarter is flushed first. On error unsaved samples stay in memory.
    pub fn checkpoint(&mut self) -> Result<()> {
        if let Some((slot, quarter, _)) = self.deferred {
            self.store(slot, true, quarter)?;
            self.deferred = None;
        }
        if let Some(sample) = self.stranded {
            self.store(sample.at / STEP * STEP, false, sample)?;
            self.stranded = None;
        }
        if let Some(sample) = self.pending {
            self.store(sample.at / STEP * STEP, false, sample)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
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
    fn persistent_contention_becomes_an_ordinary_error() {
        with_path("busy-bound", |path| {
            let mut a = Archive::open(path).unwrap();
            a.db.busy_timeout(Duration::ZERO).unwrap();
            let _reader = hold_reader(path);
            for n in 0..u64::from(BUSY_RETRIES) {
                assert!(!a.accept(T + n * 2000, V).unwrap());
            }
            let err = a.accept(T + 10_000, V).unwrap_err();
            assert!(!is_busy(&*err), "{err}");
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
            a.accept(next, V).unwrap();
            assert_eq!(number(&a, "SELECT count(*) FROM readings"), 1);
            assert_eq!(number(&a, "SELECT count(*) FROM particles"), 0);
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
}
