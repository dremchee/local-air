//! Copying the quarters that can still be read from a damaged archive.
use crate::history::{archive::STEP, valid};
use air_sensors::archive::{CLOCK, QUARTERS, TOLERANCE};
use rusqlite::{params_from_iter, types::Value, Connection, Row, Transaction};

/// The tables with one row for each quarter, their filter and the readings
/// after `slot_ms` and `observed_ms`. One bad table does not lose the others.
const TABLES: [(&str, &str, &str, &str); 3] = [
    (
        "readings",
        "is_quarter=1 AND",
        "is_quarter,",
        "co2,temperature,humidity,tvoc",
    ),
    ("particles", "is_quarter=1 AND", "is_quarter,", "value"),
    (
        "display_changes",
        "",
        "",
        "co2,temperature,humidity,tvoc,pm25",
    ),
];

/// Returns how many quarters were saved.
pub(super) fn copy(old: &Connection, new: &mut Connection) -> rusqlite::Result<usize> {
    let tx = new.transaction()?;
    let mut saved = 0;
    for (i, table) in TABLES.into_iter().enumerate() {
        let count = copy_table(old, &tx, table)?;
        if i == 0 {
            saved = count;
        }
    }
    tx.commit()?;
    Ok(saved)
}

fn copy_table(
    old: &Connection,
    tx: &Transaction<'_>,
    (table, filter, quarter, readings): (&str, &str, &str, &str),
) -> rusqlite::Result<usize> {
    let edge = |order| {
        let sql = format!(
            "SELECT slot_ms,observed_ms FROM {table} WHERE {filter} 1 ORDER BY slot_ms {order}"
        );
        let mut query = old.prepare(&sql).ok()?;
        let mut rows = query.query([]).ok()?;
        while let Some(row) = rows.next().ok()? {
            if let Some((slot, _)) = quarter_of(row, 0) {
                return Some(slot);
            }
        }
        None
    };
    let span = QUARTERS as u64 * STEP;
    // One end may be on a bad page. Retention limits how far away it is.
    let (mut next, last) = match (edge("ASC"), edge("DESC")) {
        (Some(first), Some(last)) => (first.max(last.saturating_sub(span)), last),
        (Some(first), None) => (first, first + span),
        (None, Some(last)) => (last.saturating_sub(span), last),
        (None, None) => return Ok(0),
    };
    let Ok(mut query) = old.prepare(&format!(
        "SELECT slot_ms,observed_ms,{readings} FROM {table}
         WHERE {filter} slot_ms BETWEEN ? AND ? ORDER BY slot_ms"
    )) else {
        return Ok(0);
    };
    let columns = readings.split(',').count();
    let marks = ",?".repeat(columns);
    let one = if quarter.is_empty() { "" } else { "1," };
    let mut insert = tx.prepare(&format!(
        "INSERT OR IGNORE INTO {table}(slot_ms,{quarter}observed_ms,{readings})
         VALUES(?,{one}?{marks})"
    ))?;
    let mut saved = 0;
    while next <= last {
        let Ok(mut rows) = query.query([next, last]) else {
            return Ok(saved);
        };
        let whole = loop {
            match rows.next() {
                Ok(Some(row)) => {
                    if let Some((slot, values)) = quarter_of(row, columns) {
                        saved += insert.execute(params_from_iter(values))?;
                        next = next.max(slot + STEP);
                    }
                }
                Ok(None) => break true,
                Err(_) => break false,
            }
        };
        if whole {
            break;
        }
        // Look behind the bad page, a quarter at a time.
        next += STEP;
    }
    Ok(saved)
}

fn plausible(slot: u64) -> bool {
    slot % STEP == 0 && CLOCK.contains(&slot)
}

/// Both times of a row have to agree: one wrong date would hold back the clock.
fn quarter_of(row: &Row<'_>, columns: usize) -> Option<(u64, Vec<Value>)> {
    let (slot, observed): (u64, u64) = (row.get(0).ok()?, row.get(1).ok()?);
    if !plausible(slot) || !(slot - TOLERANCE..slot + STEP).contains(&observed) {
        return None;
    }
    let values = (0..columns + 2)
        .map(|i| row.get::<_, Value>(i).ok())
        .collect::<Option<Vec<_>>>()?;
    values[2..]
        .iter()
        .all(|value| match value {
            Value::Null => true,
            Value::Real(v) => valid(*v as f32),
            _ => false,
        })
        .then_some((slot, values))
}
