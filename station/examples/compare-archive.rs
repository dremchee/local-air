//! Replay quarter-hour history from a consistent local copy of Snow.db.
//! Never import vendor data into production history.
use air_service::archive::{Archive, Values, CHANNELS};
use rusqlite::{Connection, OpenFlags};
use std::{collections::BTreeMap, env, error::Error, fs};

fn main() -> Result<(), Box<dyn Error>> {
    let source = Connection::open_with_flags(
        env::args_os().nth(1).ok_or("pass a copy of Snow.db")?,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let dir = env::temp_dir().join(format!("air-compare-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("replay.sqlite3");
    let mut samples: BTreeMap<u64, Values> = BTreeMap::new();
    for (i, name) in ["co2e", "temp", "humi", "tvoc"].iter().enumerate() {
        let mut q = source.prepare(&format!(
            "SELECT timeStamp,value FROM table_{name}_data ORDER BY timeStamp"
        ))?;
        let mut rows = q.query([])?;
        while let Some(row) = rows.next()? {
            let t = row.get::<_, u64>(0)? * 1000;
            let delay = t % 900000;
            if delay > 0 {
                println!("{} original_ms={t} delay_ms={delay}", CHANNELS[i]);
            }
            assert!(delay <= 1000);
            let t = t - delay;
            assert!(samples.entry(t).or_default()[i]
                .replace(row.get(1)?)
                .is_none());
        }
    }
    let mut history = Archive::open(&path)?;
    for (&at, &values) in &samples {
        history.accept(at, values)?;
    }
    drop(history);
    let history = Archive::open(&path)?;
    let db = history.connection();
    let (&last, _) = samples.last_key_value().ok_or("empty history")?;
    let mut total = 0;
    for (&at, &values) in &samples {
        let saved: Values = db.query_row(
            "SELECT co2,temperature,humidity,tvoc FROM quarters WHERE slot_ms=?",
            [at],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
        )?;
        assert_eq!(saved, values);
        total += values.iter().flatten().count();
    }
    println!(
        "slots={} values={total} gaps_in_latest_96={}",
        samples.len(),
        (0..96)
            .filter(|i| !samples.contains_key(&(last - i * 900000)))
            .count()
    );
    let day: String =
        source.query_row("SELECT date(?/1000,'unixepoch','+3 hours')", [last], |r| {
            r.get(0)
        })?;
    for (i, name) in ["co2", "temp", "humi", "tvoc"].iter().enumerate() {
        let (lo, hi, n): (f32, f32, u32) = db.query_row(
            "SELECT low,high,samples FROM daily WHERE day=? AND sensor=?",
            (&day, CHANNELS[i]),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let reference: (f32, f32) = source.query_row(
            &format!("SELECT minValue,maxValue FROM table_{name}_daily WHERE date=?"),
            [&day],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let gaps = (0..96)
            .filter(|j| {
                samples
                    .get(&(last - j * 900000))
                    .is_none_or(|v| v[i].is_none())
            })
            .count();
        println!(
            "{day} {name} gaps={gaps} n={n} Rust=[{lo},{hi}] Snow={reference:?} equal={}",
            (lo, hi) == reference
        );
    }
    drop(history);
    fs::remove_file(path)?;
    fs::remove_dir(dir)?;
    Ok(())
}
