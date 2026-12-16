use anyhow::{ensure, Context, Result};
use rusqlite::{Connection, OpenFlags};
use std::{collections::BTreeMap, fs, path::Path};
type Fields<'a> = BTreeMap<&'a str, &'a str>;
fn records<'a>(log: &'a str, prefix: &str) -> Vec<Fields<'a>> {
    log.lines()
        .filter(|l| l.starts_with(prefix))
        .map(|l| {
            l.split_whitespace()
                .filter_map(|f| f.split_once('='))
                .collect()
        })
        .collect()
}
fn number(fields: &Fields, key: &str) -> Result<i64> {
    Ok(fields
        .get(key)
        .with_context(|| format!("missing {key}"))?
        .parse()?)
}
fn quantile(v: &[f64], fraction: f64) -> f64 {
    let n = (v.len() - 1) as f64 * fraction;
    let i = n.floor() as usize;
    v[i] + n.fract() * (v[n.ceil() as usize] - v[i])
}
pub fn check(dir: &Path) -> Result<()> {
    let log = fs::read_to_string(dir.join("panel.log"))?;
    let samples = records(&log, "sample=");
    let frames = records(&log, "frame=");
    let summaries = records(&log, "end ");
    ensure!(summaries.len() == 1, "missing or repeated summary");
    let end = &summaries[0];
    let db = Connection::open_with_flags(
        dir.join("samples.sqlite3"),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut stmt = db.prepare("SELECT at_ms, sensor, value, ready FROM observations")?;
    let mut measured = BTreeMap::<i64, BTreeMap<String, Option<f64>>>::new();
    let mut rows = stmt.query([])?;
    let mut count = 0;
    while let Some(r) = rows.next()? {
        measured.entry(r.get(0)?).or_default().insert(
            r.get(1)?,
            if r.get::<_, bool>(3)? {
                r.get(2)?
            } else {
                None
            },
        );
        count += 1;
    }
    ensure!(
        measured.len() == 60
            && samples.len() == 60
            && frames.len() >= 2
            && frames.len() as i64 == number(end, "frames")?,
        "expected 60 cycles and consistent frame count"
    );
    for (i, (sample, (at, values))) in samples.iter().zip(measured).enumerate() {
        ensure!(
            number(sample, "sample")? == i as i64 + 1 && number(sample, "at")? == at,
            "sample order or timestamp mismatch"
        );
        for key in ["co2", "temperature", "humidity", "tvoc"] {
            let actual = serde_json::from_str::<Option<f64>>(
                sample.get(key).context("sensor missing from log")?,
            )?;
            let expected = *values.get(key).context("sensor missing from SQLite")?;
            ensure!(
                match (actual, expected) {
                    (Some(a), Some(b)) => (a - b).abs() <= 1e-6 * a.abs().max(b.abs()),
                    (None, None) => true,
                    _ => false,
                },
                "sample {}, {key}: {actual:?} != {expected:?}",
                i + 1
            );
        }
    }
    let elapsed = number(end, "elapsed_ms")?;
    ensure!(elapsed > 0);
    println!(
        "PASS 60 snapshots, {count} values/statuses, {} frames",
        frames.len()
    );
    println!("Touch releases: {}", number(end, "releases")?);
    println!(
        "UI CPU: {:.2}% of one core",
        1000. * number(end, "ticks")? as f64 / elapsed as f64
    );
    println!(
        "Peak RSS: {:.2} MiB",
        number(end, "peak_kib")? as f64 / 1024.
    );
    for field in ["render_us", "total_us"] {
        let mut times = frames
            .iter()
            .map(|f| number(f, field).map(|v| v as f64 / 1000.))
            .collect::<Result<Vec<_>>>()?;
        times.sort_by(f64::total_cmp);
        println!(
            "{} ms: median {:.2}, p95 {:.2}, max {:.2}",
            field.trim_end_matches("_us"),
            quantile(&times, 0.5),
            quantile(&times, 0.95),
            times.last().unwrap()
        );
    }
    Ok(())
}
#[test]
fn inclusive_percentiles() {
    assert_eq!(quantile(&[0., 10.], 0.95), 9.5);
}
