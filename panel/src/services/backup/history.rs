//! LAH1 compatibility with station/src/history/archive.rs. Take only public
//! quarter samples. Checkpoints and the state table belong to the recorder.
use rusqlite::{params, Connection, ErrorCode, OpenFlags, TransactionBehavior};
use serde::{de, Deserialize, Serialize};
use std::{
    fmt,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const STEP: u64 = 900_000;
const LIMIT: usize = 31 * 96;
const MAX_RECORD: usize = 4096;
const CLOCK: std::ops::Range<u64> = 1_577_836_800_000..4_102_444_800_000;

// UTC slot, observation, raw channels and sparse corrected values.
// Both arrays use LAH1 order: CO2, temperature, humidity, tVOC, PM2.5.
#[derive(Serialize, Deserialize)]
pub(super) struct Quarter(u64, u64, [Option<f32>; 5], Option<[Option<f64>; 5]>);

pub(super) fn decode<'de, D: de::Deserializer<'de>>(d: D) -> Result<Vec<Quarter>, D::Error> {
    struct Rows;
    impl<'de> de::Visitor<'de> for Rows {
        type Value = Vec<Quarter>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("at most 31 days of quarters")
        }
        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            while let Some(row) = seq.next_element()? {
                if rows.len() == LIMIT {
                    return Err(de::Error::invalid_length(LIMIT + 1, &self));
                }
                rows.push(row);
            }
            Ok(rows)
        }
    }
    d.deserialize_seq(Rows)
}

pub(super) fn check(rows: &[Quarter]) -> Result<(), u16> {
    let mut previous = 0;
    for &Quarter(slot, at, raw, display) in rows {
        if !CLOCK.contains(&slot)
            || !CLOCK.contains(&at)
            || !slot.is_multiple_of(STEP)
            || slot <= previous
            || at > slot
            || slot - at > 6000
            || display.is_some_and(|d| d.iter().all(Option::is_none))
        {
            return Err(422);
        }
        let changes = display.unwrap_or_default();
        for (i, (min, max)) in [
            (0., 9999.),
            (-20., 60.),
            (0., 100.),
            (0., 2187.),
            (0., 999.),
        ]
        .into_iter()
        .enumerate()
        {
            let range = min..=max;
            if raw[i].is_some_and(|x| !range.contains(&f64::from(x)))
                || changes[i].is_some_and(|x| raw[i].is_none() || !range.contains(&x))
            {
                return Err(422);
            }
        }
        previous = slot;
    }
    if let Some(first) = rows.first() {
        if previous - first.0 >= STEP * LIMIT as u64 {
            return Err(422);
        }
    }
    Ok(())
}

fn path(dir: &Path) -> PathBuf {
    if dir == Path::new(device_paths::CONFIG) {
        device_paths::HISTORY.into()
    } else {
        dir.join("history.sqlite3")
    }
}

fn sql(e: rusqlite::Error) -> u16 {
    match e.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => 409,
        _ => 500,
    }
}

fn open(path: &Path, mode: OpenFlags) -> Result<Connection, u16> {
    let m = path.symlink_metadata().map_err(|_| 500u16)?;
    if !m.is_file() || m.nlink() != 1 || m.uid() != rustix::process::geteuid().as_raw() {
        return Err(500);
    }
    // macOS /tmp is itself a symlink. Resolve only the parent.
    let parent = path
        .parent()
        .ok_or(500u16)?
        .canonicalize()
        .map_err(|_| 500u16)?;
    let file = parent.join(path.file_name().ok_or(500u16)?);
    let db =
        Connection::open_with_flags(file, mode | OpenFlags::SQLITE_OPEN_NOFOLLOW).map_err(sql)?;
    db.busy_timeout(Duration::from_millis(500)).map_err(sql)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA cache_size=-256;")
        .map_err(sql)?;
    let id: u32 = db
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .map_err(sql)?;
    let version: u32 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(sql)?;
    if id != u32::from_be_bytes(*b"LAH1") || version != 1 {
        return Err(500);
    }
    if mode == OpenFlags::SQLITE_OPEN_READ_WRITE {
        let journal: String = db
            .query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))
            .map_err(sql)?;
        if journal != "delete" {
            return Err(409);
        }
        // Persist deletion of the rollback journal before the display writer
        // can observe a successful commit, even if its directory is separate.
        db.execute_batch("PRAGMA synchronous=EXTRA; PRAGMA max_page_count=512;")
            .map_err(sql)?;
    }
    Ok(db)
}

pub(super) fn read(dir: &Path) -> Result<Vec<Quarter>, u16> {
    let file = path(dir);
    if dir != Path::new(device_paths::CONFIG)
        && file
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        // A development preview has no station.
        return Ok(Vec::new());
    }
    let mut db = open(&file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let tx = db.transaction().map_err(sql)?;
    let mut samples = Vec::new();
    {
        let mut statement = tx
            .prepare(
                "SELECT r.slot_ms,r.observed_ms,r.co2,r.temperature,r.humidity,r.tvoc,p.value,
                    d.co2,d.temperature,d.humidity,d.tvoc,d.pm25
             FROM readings r
             LEFT JOIN particles p USING(slot_ms,is_quarter,observed_ms)
             LEFT JOIN display_changes d USING(slot_ms,observed_ms)
             WHERE r.is_quarter=1 ORDER BY r.slot_ms LIMIT ?",
            )
            .map_err(sql)?;
        let mut rows = statement.query([LIMIT + 1]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            if samples.len() == LIMIT {
                return Err(500);
            }
            let raw = [
                row.get(2).map_err(sql)?,
                row.get(3).map_err(sql)?,
                row.get(4).map_err(sql)?,
                row.get(5).map_err(sql)?,
                row.get(6).map_err(sql)?,
            ];
            let changes: [Option<f64>; 5] = [
                row.get(7).map_err(sql)?,
                row.get(8).map_err(sql)?,
                row.get(9).map_err(sql)?,
                row.get(10).map_err(sql)?,
                row.get(11).map_err(sql)?,
            ];
            samples.push(Quarter(
                row.get(0).map_err(sql)?,
                row.get(1).map_err(sql)?,
                raw,
                changes.iter().any(Option::is_some).then_some(changes),
            ));
        }
    }
    tx.commit().map_err(sql)?;
    Ok(samples)
}

pub(super) fn pending(dir: &Path) -> Result<Option<Vec<u8>>, u16> {
    // The panel may be the first opener after a crash. SQLite needs write
    // access to roll back a hot journal before we inspect the schema.
    let db = open(&path(dir), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='panel_restore')",
            [],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if !exists {
        return Ok(None);
    }
    // Reject malformed records instead of treating them as absent. Bound
    // the payload in SQLite before copying any bytes into panel memory.
    let mut statement = db
        .prepare(
            "SELECT CASE WHEN id=1 AND length(profile) BETWEEN 1 AND ? THEN profile END
             FROM panel_restore LIMIT 2",
        )
        .map_err(sql)?;
    let mut rows = statement.query([MAX_RECORD]).map_err(sql)?;
    let Some(row) = rows.next().map_err(sql)? else {
        return Ok(None);
    };
    let record = row.get(0).map_err(sql)?;
    if rows.next().map_err(sql)?.is_some() {
        return Err(500);
    }
    Ok(Some(record))
}

pub(super) fn finish(dir: &Path, record: &[u8]) -> Result<(), u16> {
    if !(1..=MAX_RECORD).contains(&record.len()) {
        return Err(500);
    }
    let db = open(&path(dir), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let deleted = db
        .execute(
            "DELETE FROM panel_restore WHERE id=1 AND profile=?",
            [record],
        )
        .map_err(sql)?;
    if deleted != 1 {
        return Err(409);
    }
    Ok(())
}

pub(super) fn merge_pending(dir: &Path, rows: &[Quarter], record: &[u8]) -> Result<usize, u16> {
    if rows.is_empty() || !(1..=MAX_RECORD).contains(&record.len()) {
        return Err(500);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| 409u16)?
        .as_millis() as u64;
    if !CLOCK.contains(&now) || rows.last().is_some_and(|q| q.0 > now) {
        // A future row would advance the recorder's minimum accepted RTC.
        return Err(409);
    }
    let cutoff = now / STEP * STEP - STEP * (LIMIT as u64 - 1);
    let mut db = open(&path(dir), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    // Even when every slot already exists, the confirmed profile must
    // survive a crash between this commit and the panel settings save.
    tx.execute_batch(&format!(
        "CREATE TABLE IF NOT EXISTS panel_restore(
            id INTEGER PRIMARY KEY CHECK(id=1),
            profile BLOB NOT NULL CHECK(length(profile) BETWEEN 1 AND {MAX_RECORD})
         ) STRICT, WITHOUT ROWID;"
    ))
    .map_err(sql)?;
    let inserted = tx
        .execute(
            "INSERT INTO panel_restore(id,profile)
             SELECT 1,? WHERE NOT EXISTS(SELECT 1 FROM panel_restore)",
            [record],
        )
        .map_err(sql)?;
    if inserted != 1 {
        return Err(409);
    }
    let mut added = 0;
    {
        // Treat each acquisition as indivisible. Even a stale companion row
        // blocks import, so we never attach a foreign correction to a sample.
        let mut insert = tx
            .prepare(
                "INSERT INTO readings(slot_ms,is_quarter,observed_ms,co2,temperature,humidity,tvoc)
             SELECT ?1,1,?2,?3,?4,?5,?6
             WHERE NOT EXISTS (SELECT 1 FROM particles WHERE slot_ms=?1 AND is_quarter=1)
               AND NOT EXISTS (SELECT 1 FROM display_changes WHERE slot_ms=?1)
             ON CONFLICT(slot_ms,is_quarter) DO NOTHING",
            )
            .map_err(sql)?;
        let mut pm = tx
            .prepare("INSERT INTO particles(slot_ms,is_quarter,observed_ms,value) VALUES(?,1,?,?)")
            .map_err(sql)?;
        let mut change = tx.prepare(
            "INSERT INTO display_changes(slot_ms,observed_ms,co2,temperature,humidity,tvoc,pm25)
             VALUES(?,?,?,?,?,?,?)"
        ).map_err(sql)?;
        for &Quarter(slot, at, v, corrections) in rows {
            if slot < cutoff
                || insert
                    .execute(params![slot, at, v[0], v[1], v[2], v[3]])
                    .map_err(sql)?
                    == 0
            {
                continue;
            }
            if let Some(value) = v[4] {
                pm.execute(params![slot, at, value]).map_err(sql)?;
            }
            if let Some(d) = corrections {
                change
                    .execute(params![slot, at, d[0], d[1], d[2], d[3], d[4]])
                    .map_err(sql)?;
            }
            added += 1;
        }
    }
    #[cfg(test)]
    {
        // Force dirty pages to disk so the crash test exercises rollback.
        tx.cache_flush().map_err(sql)?;
        super::tests::power::checkpoint("before-commit");
    }
    tx.commit().map_err(sql)?;
    Ok(added)
}

#[cfg(test)]
mod tests;
