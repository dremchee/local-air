//! Read-only comparison against a consistent local copy of Snow.db.
use anyhow::{bail, ensure, Context, Result};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};

const STEP: i64 = 900;
const MAX_AGE: i64 = 6000;
const SENSORS: [(&str, &str, &str); 5] = [
    ("co2", "co2e", "ppm"),
    ("temperature", "temp", "°C"),
    ("humidity", "humi", "%"),
    ("tvoc", "tvoc", "ppb"),
    ("pm25", "pm25", "μg/m³"),
];

pub fn readonly(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path.canonicalize()?, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("BEGIN")?;
    ensure!(
        db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok",
        "invalid database: {}",
        path.display()
    );
    Ok(db)
}
fn bounds(db: &Connection) -> Result<(i64, i64)> {
    let one = |s| db.query_row(s, [], |r| r.get::<_, i64>(0));
    ensure!(
        one("PRAGMA application_id")? == 0x4c4f4253 && one("PRAGMA user_version")? == 1,
        "expected an observation database (LOBS v1)"
    );
    ensure!(
        one("SELECT count(*) FROM sqlite_master WHERE name='capture'")? == 0,
        "direct recording cannot establish simultaneous SnowApp readings"
    );
    let (start, end) = db.query_row("SELECT min(at_ms),max(at_ms) FROM observations", [], |r| {
        Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?))
    })?;
    start.zip(end).context("empty observation database")
}
fn point(samples: Option<&Connection>, reference: &Connection, ts: i64) -> Result<Value> {
    let mut readings = json!({});
    let time = ts.checked_mul(1000).context("timestamp overflow")?;
    for (key, table, unit) in SENSORS {
        let query = format!("SELECT value FROM table_{table}_data WHERE timeStamp=? LIMIT 2");
        let mut statement = reference.prepare_cached(&query)?;
        let mut rows = statement.query([ts])?;
        let row = rows.next()?;
        let present = row.is_some();
        let snow = row
            .map(|r| r.get::<_, Option<f64>>(0))
            .transpose()?
            .flatten();
        ensure!(
            rows.next()?.is_none(),
            "ambiguous reference for {key} at {ts}"
        );
        let mut item = json!({"snowapp":snow});
        // The newest sample may represent a filter reset. Never skip it in
        // favour of an older ready value or a future reading.
        let sample = match samples {
            Some(db) => db
                .query_row(
                    "SELECT at_ms,raw,value,unit,ready FROM observations
                 WHERE sensor=? AND at_ms BETWEEN ? AND ? ORDER BY at_ms DESC LIMIT 1",
                    params![key, time.saturating_sub(MAX_AGE), time],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, Option<f64>>(1)?,
                            r.get::<_, Option<f64>>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, i64>(4)?,
                        ))
                    },
                )
                .optional()?,
            None => None,
        };
        if let Some((at, raw, value, actual, ready)) = sample {
            ensure!(
                actual == unit,
                "unexpected unit for {key} at {at}: {actual}"
            );
            if ready != 1 {
                item["not_ready"] = json!(true)
            } else {
                let value = value.context("missing ready reading")?;
                ensure!(
                    value.is_finite() && raw.is_none_or(f64::is_finite),
                    "non-finite measurement"
                );
                item = json!({"snowapp":snow,"age_ms":time-at,"raw":raw,"rust":value,"unit":unit});
                if let Some(v) = snow {
                    ensure!((value - v).is_finite());
                    item["delta"] = json!(value - v)
                }
            }
        } else if !present {
            item = Value::Null;
        }
        readings[key] = item;
    }
    Ok(json!({"unix_s":ts,"readings":readings}))
}
fn report(paths: &[impl AsRef<Path>], reference: &Path, end: Option<i64>) -> Result<(bool, Value)> {
    let snow = readonly(reference)?;
    let Some(end) = end else {
        ensure!(paths.len() == 1, "multiple captures require --day-ending");
        let db = readonly(paths[0].as_ref())?;
        let (first, last) = bounds(&db)?;
        let ts = last.div_euclid(STEP * 1000) * STEP;
        ensure!(
            ts.checked_mul(1000).is_some_and(|time| time >= first),
            "no quarter-hour boundary in this capture"
        );
        let slot = point(Some(&db), &snow, ts)?;
        return Ok((
            SENSORS[..4]
                .iter()
                .all(|(k, ..)| slot["readings"][k].get("delta").is_some()),
            slot,
        ));
    };
    ensure!(
        (STEP * 95..=i64::MAX / 1000).contains(&end) && end % STEP == 0,
        "--day-ending must be a quarter-hour boundary in Unix seconds"
    );
    let first = end - 95 * STEP;
    let times = || (0..96).map(|n| first + n * STEP);
    let mut points = BTreeMap::new();
    for path in paths {
        let db = readonly(path.as_ref())?;
        let (lo, hi) = bounds(&db)?;
        for ts in times().filter(|t| (lo..=hi).contains(&(t * 1000))) {
            ensure!(
                !points.contains_key(&ts),
                "overlapping observations at {ts}"
            );
            points.insert(ts, point(Some(&db), &snow, ts)?);
        }
    }
    let observed = points.len();
    let slots = times()
        .map(|t| points.remove(&t).map_or_else(|| point(None, &snow, t), Ok))
        .collect::<Result<Vec<_>>>()?;
    let mut summary = json!({});
    let mut ok = true;
    for (key, _, unit) in SENSORS {
        let values = slots.iter().map(|s| &s["readings"][key]);
        let count = |field: &str| values.clone().filter(|v| !v[field].is_null()).count();
        let pairs = values
            .clone()
            .filter_map(|v| Some((v["delta"].as_f64()?, v["age_ms"].as_i64()?)));
        let exact = pairs.clone().filter(|(d, _)| *d == 0.).count();
        ok &= if key == "pm25" {
            count("snowapp") == 0 && count("rust") == 0
        } else {
            exact == 96
        };
        summary[key] = json!({
            "unit": unit,
            "snowapp": count("snowapp"),
            "observed": count("rust"),
            "paired": pairs.clone().count(),
            "exact": exact,
            "max_abs_delta": pairs.clone().map(|(d, _)| d.abs()).reduce(f64::max),
            "max_age_ms": pairs.map(|(_, age)| age).max()
        });
    }
    Ok((
        ok,
        json!({
            "start_s": first,
            "end_s": end,
            "step_s": STEP,
            "max_age_ms": MAX_AGE,
            "observed_slots": observed,
            "summary": summary,
            "exact_day_without_pm25": ok,
            "slots": slots
        }),
    ))
}
pub fn print_report(args: Vec<String>) -> Result<()> {
    let mut args = args.into_iter();
    let mut files = Vec::new();
    let mut end = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--day-ending" => end = Some(args.next().context("expected Unix seconds")?.parse()?),
            "-h" | "--help" => {
                println!("compare-live [--day-ending UNIX_S] SAMPLES... SNOW_COPY");
                return Ok(());
            }
            s if s.starts_with('-') => bail!("unknown option {s}"),
            _ => files.push(arg),
        }
    }
    ensure!(files.len() >= 2, "expected samples and Snow.db copy");
    let reference = files.pop().unwrap();
    let (ok, data) = report(&files, Path::new(&reference), end)?;
    println!("{}", serde_json::to_string_pretty(&data)?);
    if !ok {
        eprintln!(
            "{}",
            if end.is_some() {
                "day missing or different readings"
            } else {
                "incomplete comparison"
            }
        );
        std::process::exit(1)
    }
    Ok(())
}

const END: i64 = 1797334200;
const FIRST: i64 = END - 95 * STEP;
const SERIES: [(f64, i64); 4] = [(705., 1422), (22.5, 365), (33.5, 365), (287.875, 6000)];
fn record(path: &Path, slots: impl Iterator<Item = i64>) -> Result<()> {
    let mut db = Connection::open(path)?;
    db.execute_batch(
        "PRAGMA application_id=0x4C4F4253;
         PRAGMA user_version=1;
         CREATE TABLE observations(at_ms INTEGER, sensor TEXT, raw REAL, value REAL,
             unit TEXT, ready INTEGER, PRIMARY KEY(sensor,at_ms)) WITHOUT ROWID;",
    )?;
    let tx = db.transaction()?;
    for slot in slots {
        for ((key, _, unit), (base, age)) in SENSORS.into_iter().zip(SERIES) {
            for (offset, v) in [(-age, base + slot as f64), (1, base + slot as f64 + 1.)] {
                tx.execute(
                    "INSERT INTO observations VALUES(?,?,?,?,?,1)",
                    params![(FIRST + slot * STEP) * 1000 + offset, key, v, v, unit],
                )?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}
pub fn regression() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let snow = temp.path().join("Snow.db");
    let live = temp.path().join("samples #1.sqlite3");
    record(&live, 0..96)?;
    {
        let mut db = Connection::open(&snow)?;
        let tx = db.transaction()?;
        tx.execute_batch("CREATE TABLE table_pm25_data(timeStamp INTEGER, value REAL)")?;
        for ((_, name, _), (base, _)) in SENSORS.into_iter().zip(SERIES) {
            tx.execute_batch(&format!(
                "CREATE TABLE table_{name}_data(timeStamp INTEGER, value REAL)"
            ))?;
            for i in 0..96 {
                tx.execute(
                    &format!("INSERT INTO table_{name}_data VALUES(?,?)"),
                    params![FIRST + i * STEP, base + i as f64],
                )?;
            }
        }
        tx.commit()?;
    }
    let files = (0..96)
        .rev()
        .map(|i| {
            let p = temp.path().join(format!("{i}.db"));
            record(&p, std::iter::once(i))?;
            Ok(p)
        })
        .collect::<Result<Vec<_>>>()?;
    let snapshot = || {
        fs::read_dir(temp.path())?
            .map(|e| {
                let p = e?.path();
                Ok((p.clone(), fs::read(&p)?))
            })
            .collect::<Result<BTreeMap<_, _>>>()
    };
    let before = snapshot()?;
    let (ok, day) = report(&files, &snow, Some(END))?;
    ensure!(ok && day["observed_slots"] == 96 && snapshot()? == before);
    for (slot, time) in day["slots"]
        .as_array()
        .unwrap()
        .iter()
        .zip((0..96).map(|i| FIRST + i * STEP))
    {
        ensure!(slot["unix_s"] == time);
    }
    for ((key, ..), (_, age)) in SENSORS.into_iter().zip(SERIES) {
        ensure!(day["summary"][key]["max_age_ms"] == age && day["summary"][key]["exact"] == 96)
    }
    ensure!(day["summary"]["pm25"]["max_abs_delta"].is_null());
    let (ok, one) = report(&[&live], &snow, None)?;
    ensure!(ok && one["unix_s"] == END && one["readings"]["pm25"].is_null());
    ensure!(
        one["readings"]["co2"]
            == json!({"snowapp":800.,"raw":800.,"rust":800.,"delta":0.,"age_ms":1422,"unit":"ppm"})
    );
    let (ok, sparse) = report(&files[..1], &snow, Some(END))?;
    ensure!(
        !ok && sparse["observed_slots"] == 1
            && sparse["summary"]["humidity"]["paired"] == 1
            && sparse["slots"][0]["readings"]["co2"] == json!({"snowapp":705.})
    );
    let bad = |paths: &[&Path], end, reason: &str| -> Result<()> {
        ensure!(
            report(paths, &snow, Some(end))
                .unwrap_err()
                .to_string()
                .contains(reason),
            "{reason}"
        );
        Ok(())
    };
    bad(&[&live], END + 1, "quarter-hour boundary")?;
    bad(&[&live, &live], END, "overlapping observations")?;
    let edit = |file: &Path, sql: &str| Connection::open(file)?.execute_batch(sql);
    let missing = || -> Result<Value> {
        let (ok, value) = report(&[&live], &snow, Some(END))?;
        ensure!(!ok);
        Ok(value)
    };
    edit(
        &live,
        &format!(
            "UPDATE observations SET at_ms=at_ms-1 WHERE at_ms={};
         INSERT INTO observations VALUES({},'temperature',20,20,'°C',0);",
            FIRST * 1000 - 6000,
            FIRST * 1000 - 1
        ),
    )?;
    let holes = missing()?;
    ensure!(
        holes["summary"]["tvoc"]["paired"] == 95
            && holes["summary"]["temperature"]["paired"] == 95
            && holes["slots"][0]["readings"]["temperature"]["not_ready"] == true
            && holes["slots"][0]["readings"]["tvoc"].get("rust").is_none()
    );
    edit(
        &snow,
        &format!("INSERT INTO table_pm25_data VALUES({FIRST},0);"),
    )?;
    ensure!(missing()?["summary"]["pm25"]["snowapp"] == 1);
    edit(&live,&format!("UPDATE observations SET at_ms=at_ms+1 WHERE at_ms={};DELETE FROM observations WHERE ready=0;",FIRST*1000-6001))?;
    edit(&snow,&format!("UPDATE table_temp_data SET timeStamp=timeStamp+1; UPDATE table_tvoc_data SET value=value+0.125 WHERE timeStamp={END};"))?;
    let shifted = missing()?;
    ensure!(
        shifted["summary"]["temperature"]["paired"] == 0
            && shifted["summary"]["tvoc"]["exact"] == 95
            && shifted["slots"][95]["readings"]["tvoc"]["delta"] == -0.125
    );
    edit(
        &snow,
        &format!("INSERT INTO table_humi_data VALUES({END},55);"),
    )?;
    bad(&[&live], END, "ambiguous reference")?;
    for (sql, reason) in [
        (
            "UPDATE observations SET unit='mg/m³' WHERE sensor='tvoc'",
            "unexpected unit",
        ),
        ("CREATE TABLE capture(source TEXT)", "direct recording"),
        ("PRAGMA application_id=0x4C414952", "LOBS v1"),
    ] {
        edit(&live, sql)?;
        bad(&[&live], END, reason)?;
    }
    println!("PASS single and daily SQLite comparisons, 96 captures, missing/invalid readings");
    Ok(())
}
#[test]
fn verify_comparisons() {
    regression().unwrap()
}
