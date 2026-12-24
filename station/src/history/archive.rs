//! Wall-clock device history. Deliberately separate from simulations (LAIR) and traces (LOBS).
use super::{
    database::{open_file, resolve_parent},
    series_by_date, valid, Window,
};
use crate::sensors::trh::Heat;
use air_offsets::{Offsets, CO2, HUMIDITY, PM25, TEMPERATURE, TVOC};
pub(crate) use air_sensors::archive::STEP;
use air_sensors::{
    archive::{CLOCK, ID, MAX_PAGES, ORDER, QUARTERS, TOLERANCE, VERSION},
    Sensor,
};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::{json, Value};
use std::{collections::VecDeque, error::Error, path::Path, time::Duration};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Only these samples can ever become chart points. Checkpoints remain raw.
pub(crate) fn quarter_candidate(at: u64) -> bool {
    let elapsed = at % STEP;
    elapsed == 0 || STEP - elapsed <= TOLERANCE
}

const DAY: u64 = 96 * STEP;
const RETENTION: u64 = QUARTERS as u64 * STEP;
/// Calendar days for requests without a zone: Europe/Moscow on this CGS1.
/// The SQL view `daily` uses the same '+3 hours'. Stored slots are always UTC.
pub const DEFAULT_DAY_OFFSET_S: u32 = 3 * 3600;
const OFFSET: u64 = DEFAULT_DAY_OFFSET_S as u64 * 1000;
/// The sensors of the archive columns, in their stored order. PM2.5 has
/// its own table.
pub const SENSORS: [Sensor; 4] = [ORDER[0], ORDER[1], ORDER[2], ORDER[3]];
pub const CHANNELS: [&str; 4] = [
    SENSORS[0].key(),
    SENSORS[1].key(),
    SENSORS[2].key(),
    SENSORS[3].key(),
];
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
    // Quarters not written yet, oldest first, with their slots.
    unsaved: VecDeque<(u64, Sample)>,
    busy_attempts: u32,
    // Set while writing fails. The next attempt waits for this device time.
    retry_at: Option<u64>,
    // The last sample before a clock fault. It may only become a checkpoint.
    stranded: Option<Sample>,
    high: u64,
    // The time a clock was set back to, until `rewind` has succeeded.
    floor: Option<u64>,
}

/// Opening the database and finishing a shutdown can wait for readers.
const WRITE_BUSY: Duration = Duration::from_millis(2500);
/// During acquisition even a single 2 s stall would reset the climate filter.
const POLL_BUSY: Duration = Duration::from_millis(100);
/// Five later 2 s cycles give a busy quarter about ten seconds to commit.
const BUSY_RETRIES: u32 = 5;
/// Storage that keeps failing is tried again once a minute.
const RETRY_MS: u64 = 60_000;
/// One day of quarters waits in memory for storage to work again.
const MAX_UNSAVED: usize = 96;

/// A concurrent reader or another writer held the lock beyond the busy timeout.
pub fn is_busy(e: &(dyn Error + 'static)) -> bool {
    matches!(
        e.downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// The database refused a read or a write, as opposed to a rejected sample.
/// Measurements go on, and the archive keeps what it could not save.
pub fn is_storage(e: &(dyn Error + 'static)) -> bool {
    e.is::<rusqlite::Error>()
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
        // Recovery and the read-only snapshots depend on rollback journals.
        let mode: String = db.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
        if mode != "delete" {
            return Err("history requires DELETE journal mode".into());
        }
        db.execute_batch(&format!(
            "PRAGMA trusted_schema=OFF; PRAGMA synchronous=FULL; PRAGMA max_page_count={MAX_PAGES};",
        ))?;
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
        } else if id != ID || version != VERSION {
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
            floor: None,
            db,
            pending: None,
            unsaved: VecDeque::new(),
            busy_attempts: 0,
            retry_at: None,
            stranded: None,
            high,
        })
    }

    pub fn read_only(path: &Path) -> Result<Self> {
        let db = Connection::open_with_flags(
            resolve_parent(path)?,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        Self::read_only_connection(db)
    }

    /// The USB preview can supply a read-only in-memory snapshot of the same archive.
    pub fn read_only_connection(db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_millis(500))?;
        db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")?;
        if db.query_row("PRAGMA application_id", [], |r| r.get::<_, u32>(0))? != ID
            || db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? != VERSION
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
            floor: None,
            db,
            pending: None,
            unsaved: VecDeque::new(),
            busy_attempts: 0,
            retry_at: None,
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
        let columns = self.quarters(first, now, window, &date, display)?;
        let mut data = json!({"simulated":false,"window":name,"now_ms":now,"start_ms":first,
                "end_ms":end,"step_ms":step});
        columns.attach(&mut data);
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
        let columns = self.quarters(first, now, Window::Month, &date, display)?;
        let mut data = json!({"simulated":false,"window":"30d","now_ms":now,"start_ms":first,
            "end_ms":starts[29] * 1000,"step_ms":null,"day_starts_s":starts});
        columns.attach(&mut data);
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
    ) -> rusqlite::Result<super::Columns> {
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
        series_by_date(rows, window, now, date, changed, display)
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

    pub(crate) fn remove(&self, key: &str) -> Result<()> {
        self.db.execute("DELETE FROM state WHERE key=?", [key])?;
        Ok(())
    }

    fn write_state(db: &Connection, key: &str, value: &str) -> Result<()> {
        db.execute(
            "INSERT INTO state VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value
             WHERE state.value!=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Write the first `count` waiting quarters and the `partial` samples in
    /// one transaction: a day of them, one by one, could take longer than the
    /// supervisor waits for the collector. Retention counts from the newest
    /// waiting quarter, so an older one can use the pages of expired rows.
    fn store(&mut self, count: usize, partial: &[Sample]) -> Result<()> {
        let newest = self.unsaved.back().map_or(0, |last| last.0);
        let mut high = self.high;
        let tx = self.db.transaction()?;
        for &(slot, quarter) in self.unsaved.iter().take(count) {
            Self::write_sample(&tx, slot, true, quarter, newest)?;
            high = high.max(quarter.at);
        }
        for &sample in partial {
            let slot = sample.at / STEP * STEP;
            Self::write_sample(&tx, slot, false, sample, slot)?;
            high = high.max(sample.at);
        }
        tx.commit()?;
        self.high = high;
        self.unsaved.drain(..count);
        Ok(())
    }

    /// When not everything fits, save at least the oldest quarter.
    fn store_oldest(&mut self, e: &(dyn Error + 'static)) -> bool {
        !is_busy(e) && !self.unsaved.is_empty() && self.store(1, &[]).is_ok()
    }

    fn write_sample(
        tx: &rusqlite::Transaction<'_>,
        slot: u64,
        quarter: bool,
        sample: Sample,
        newest: u64,
    ) -> Result<()> {
        let Sample {
            at,
            values: v,
            pm25,
            ..
        } = sample;
        // Include the current quarter and allow for longer local days.
        let cutoff = newest.saturating_sub(RETENTION - STEP);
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
        self.floor.unwrap_or(self.high).max(CLOCK.start)
    }

    /// Whether `at` is before a sample that is already dated.
    pub(crate) fn is_behind(&self, at: u64) -> bool {
        let waiting = self.pending.into_iter().chain(self.stranded);
        at < waiting.map(|sample| sample.at).fold(self.high, u64::max)
    }

    /// The confirmed time is `at`, but a clock that was ahead has already dated
    /// later samples. They are deleted, so that the history goes on at once.
    /// False while the storage fails: the next cycles try again, and the time
    /// stays valid meanwhile.
    pub(crate) fn rewind(&mut self, at: u64) -> Result<bool> {
        self.strand();
        self.stranded = self.stranded.filter(|sample| sample.at <= at);
        self.unsaved.retain(|(_, quarter)| quarter.at <= at);
        // Samples of a running cycle can be a little older than its stamp.
        let floor = at.saturating_sub(TOLERANCE);
        self.floor = Some(self.floor.map_or(floor, |old| old.min(floor)));
        if self.retry_waits(at) {
            return Ok(false);
        }
        match self.delete_after(at) {
            Ok(deleted) => {
                air_journal::report!("history deleted {deleted} samples dated ahead of the clock");
                self.floor = None;
                self.recovered();
                Ok(true)
            }
            Err(e) => {
                if !is_busy(&*e) {
                    self.retry_at = Some(at + RETRY_MS);
                }
                Err(e)
            }
        }
    }

    fn delete_after(&mut self, at: u64) -> Result<usize> {
        let tx = self.db.transaction()?;
        let deleted = tx.execute("DELETE FROM readings WHERE observed_ms>?", [at])?;
        tx.execute("DELETE FROM particles WHERE observed_ms>?", [at])?;
        tx.execute("DELETE FROM display_changes WHERE observed_ms>?", [at])?;
        let high = tx.query_row(
            "SELECT coalesce(max(observed_ms),0) FROM readings",
            [],
            |r| r.get(0),
        )?;
        tx.commit()?;
        self.high = high;
        Ok(deleted)
    }

    /// A clock set back must not postpone the retry any further.
    fn retry_waits(&self, at: u64) -> bool {
        self.retry_at
            .is_some_and(|retry| (1..=RETRY_MS).contains(&retry.saturating_sub(at)))
    }

    pub(crate) fn clock_valid(&self, at: u64) -> bool {
        (self.clock_floor_ms()..CLOCK.end).contains(&at)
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
        if !self.clock_valid(at) || self.is_behind(at) {
            return Err("untrusted or backwards device clock".into());
        }
        if v.iter().flatten().any(|x| !valid(*x))
            || pm25.is_some_and(|x| !(0.0..=999.0).contains(&x))
        {
            return Err("invalid measurement".into());
        }
        self.floor = None;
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
        if slot == at {
            self.queue(slot, sample);
        } else if let Some(prev) = self.pending {
            if prev.at < slot && slot - prev.at <= TOLERANCE && at - slot <= TOLERANCE {
                self.queue(slot, prev);
            }
        }
        self.pending = Some(sample);
        if self.retry_waits(at) {
            return Ok(false);
        }
        let flushed = self.flush();
        if flushed.is_err() {
            self.retry_at = Some(at + RETRY_MS);
        }
        flushed
    }

    /// A quarter is still expected to reach the database within seconds.
    pub(crate) fn quarter_pending(&self) -> bool {
        self.retry_at.is_none() && !self.unsaved.is_empty()
    }

    pub(crate) fn failing(&self) -> bool {
        self.retry_at.is_some()
    }

    fn queue(&mut self, slot: u64, quarter: Sample) {
        if self.unsaved.back().is_some_and(|last| last.0 == slot) {
            return;
        }
        if self.unsaved.len() == MAX_UNSAVED {
            if let Some((lost, _)) = self.unsaved.pop_front() {
                air_journal::report!("history dropped unsaved quarter {lost}");
            }
        }
        self.unsaved.push_back((slot, quarter));
    }

    /// Write the waiting quarters. A busy database is retried for a few
    /// cycles before it counts as failing.
    fn flush(&mut self) -> Result<bool> {
        let Some(&(slot, _)) = self.unsaved.front() else {
            self.recovered();
            return Ok(false);
        };
        match self.store(self.unsaved.len(), &[]) {
            Ok(()) => {
                self.recovered();
                Ok(true)
            }
            Err(e) if is_busy(&*e) && self.busy_attempts < BUSY_RETRIES => {
                self.busy_attempts += 1;
                air_journal::report!(
                    "history busy, quarter {slot} deferred ({}/{BUSY_RETRIES})",
                    self.busy_attempts
                );
                Ok(false)
            }
            // The next cycle goes on with the rest.
            Err(e) if self.store_oldest(&*e) => Ok(true),
            Err(e) => {
                if self.retry_at.is_none() {
                    air_journal::report!("history not saved, quarter {slot} kept: {e}");
                }
                Err(e)
            }
        }
    }

    fn recovered(&mut self) {
        self.busy_attempts = 0;
        if self.retry_at.take().is_some() {
            air_journal::report!("history saved again");
        }
    }

    /// End a continuous run of valid samples. A later correction must not
    /// turn the last reading before a clock fault into a new quarter.
    pub(crate) fn strand(&mut self) {
        self.stranded = self.pending.take().or(self.stranded);
    }

    /// Waiting quarters are written first. On error unsaved samples stay in memory.
    pub fn checkpoint(&mut self) -> Result<()> {
        let partial: Vec<_> = self.stranded.into_iter().chain(self.pending).collect();
        if partial.is_empty() && self.unsaved.is_empty() {
            self.recovered();
            return Ok(());
        }
        if let Err(e) = self.store(self.unsaved.len(), &partial) {
            self.store_oldest(&*e);
            return Err(e);
        }
        self.stranded = None;
        self.recovered();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
