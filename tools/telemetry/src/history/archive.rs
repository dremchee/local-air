//! Read-only independent verification of a standalone copy of the station archive.
use super::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::os::unix::ffi::OsStrExt;

pub fn open(path: &Path) -> Result<Connection> {
    let path = path.canonicalize()?;
    let mut uri = "file:".to_owned();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.".contains(&byte) {
            uri.push(byte as char)
        } else {
            uri.push_str(&format!("%{byte:02X}"))
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    let db = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    let rows = db
        .prepare("PRAGMA integrity_check")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(rows == ["ok"], "SQLite integrity check failed");
    Ok(db)
}
pub fn points(db: &Connection, display: bool) -> Result<Vec<Point>> {
    let columns = if display {
        "CASE WHEN r.co2 IS NOT NULL THEN COALESCE(d.co2,r.co2) END,
    CASE WHEN r.temperature IS NOT NULL THEN COALESCE(d.temperature,r.temperature) END,
    CASE WHEN r.humidity IS NOT NULL THEN COALESCE(d.humidity,r.humidity) END,
    CASE WHEN r.tvoc IS NOT NULL THEN COALESCE(d.tvoc,r.tvoc) END,
    CASE WHEN p.value IS NOT NULL THEN COALESCE(d.pm25,p.value) END"
    } else {
        "r.co2,r.temperature,r.humidity,r.tvoc,p.value"
    };
    let corrections = if display {
        "LEFT JOIN display_changes d ON d.slot_ms=r.slot_ms AND d.observed_ms=r.observed_ms"
    } else {
        ""
    };
    let sql = format!(
        "SELECT r.slot_ms,r.observed_ms,{columns} FROM readings r LEFT JOIN particles p
   ON p.slot_ms=r.slot_ms AND p.is_quarter=r.is_quarter AND p.observed_ms=r.observed_ms
   {corrections} WHERE r.is_quarter=1 ORDER BY r.slot_ms"
    );
    let mut stmt = db.prepare(&sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(Point {
            slot: r.get(0)?,
            observed: r.get(1)?,
            values: [r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?],
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn check_times(
    db: &Connection,
    rows: &[Point],
    first: i64,
    last: i64,
    snapshots: &[&Value],
) -> Result<Option<i64>> {
    ensure!(
        last >= first
            && snapshots.iter().all(|s| s["now_ms"]
                .as_i64()
                .is_some_and(|n| (first - 6000..last + 1000).contains(&n))
                && s["clock_trusted"] != false),
        "untrusted snapshot or disagreement with device clock"
    );
    ensure!(
        db.query_row("PRAGMA application_id", [], |r| r.get::<_, i32>(0))?
            == i32::from_be_bytes(*b"LAH1"),
        "unexpected archive identifier"
    );
    let mut max = None;
    for r in rows {
        let age = r.slot.checked_sub(r.observed).context("invalid quarter")?;
        ensure!(
            r.slot < last + 1000 && r.slot % STEP == 0 && (0..=6000).contains(&age),
            "invalid observation time at quarter {}",
            r.slot
        );
        max = max.max(Some(age));
    }
    Ok(max)
}
/// Latest slot including the collector's is_quarter=0 checkpoint. Returns None for an empty table.
pub fn last_slot(db: &Connection, last: i64) -> Result<Option<i64>> {
    let slot = db.query_row("SELECT MAX(slot_ms) FROM readings", [], |r| {
        r.get::<_, Option<i64>>(0)
    })?;
    if let Some(s) = slot {
        ensure!(
            s >= 0 && s % STEP == 0 && s < last + 1000,
            "invalid latest archive slot {s}"
        );
    }
    Ok(slot)
}
pub fn current_quarter(rows: &[Point], now: i64) -> Result<i64> {
    let slot = now.div_euclid(STEP) * STEP;
    let earliest = if now - slot <= 6000 {
        slot - STEP
    } else {
        slot
    };
    let quarter = rows.last().context("empty archive")?.slot;
    ensure!(
        (earliest..=slot).contains(&quarter),
        "no current quarter for {}, retry after next recording",
        iso(slot)?
    );
    Ok(quarter)
}
pub fn iso(ms: i64) -> Result<String> {
    Ok(format!("{:.3}", jiff::Timestamp::from_millisecond(ms)?))
}
pub fn export(path: &Path, rows: &[Point]) -> Result<()> {
    let mut points = Vec::with_capacity(rows.len());
    for point in rows {
        let mut v = json!({"slot_ms":point.slot,"slot_utc":iso(point.slot)?,"observed_ms":point.observed,"observed_utc":iso(point.observed)?});
        for (k, n) in CHANNELS.iter().zip(point.values) {
            v[*k] = json!(n);
        }
        points.push(v);
    }
    let mut data = json!({"units":{"co2":"ppm","temperature":"°C","humidity":"%","tvoc":"ppb","pm25":"μg/m³"}});
    data["points"] = Value::Array(points);
    let mut file = std::io::BufWriter::new(create(path).context("cannot export ISO history")?);
    serde_json::to_writer_pretty(&mut file, &data)?;
    writeln!(file)?;
    file.flush()?;
    Ok(())
}
pub fn state(db: &Connection, k: &str) -> Result<Option<String>> {
    Ok(db
        .query_row("SELECT value FROM state WHERE key=?1", [k], |r| r.get(0))
        .optional()?)
}
pub fn status(raw: Option<&str>, now: i64, heat: bool) -> Value {
    let Some(s) = raw else {
        return json!({"status":"missing"});
    };
    let malformed = json!({"status":"malformed"});
    let Ok(data) = serde_json::from_str::<Value>(s) else {
        return malformed;
    };
    let (saved, max) = if heat {
        if data.as_array().is_none_or(|a| a.len() != 2)
            || ![
                "basic",
                "wifi",
                "brightness",
                "cpu_load",
                "battery",
                "charging",
                "warm_start",
                "warm_target",
            ]
            .iter()
            .all(|k| {
                data[1][*k]
                    .as_f64()
                    .is_some_and(|n| (-10.0..=10.0).contains(&n))
            })
        {
            return malformed;
        }
        (data[0].as_u64(), 1800)
    } else {
        let key = data["value"].as_str().unwrap_or("");
        if !pattern!(r"^[a-fA-F0-9]{8}$").is_match(key)
            || key == "00000000"
            || key.eq_ignore_ascii_case("ffffffff")
        {
            return malformed;
        }
        (data["saved_s"].as_u64(), 604800)
    };
    let Some(saved) = saved else { return malformed };
    let Ok(age) = i64::try_from(i128::from(now.div_euclid(1000)) - i128::from(saved)) else {
        return malformed;
    };
    let label = if age < 0 {
        "future"
    } else if age >= max {
        "expired"
    } else {
        "valid"
    };
    json!({"status":label,"saved_s":saved,"age_s":age})
}
