//! Host-only regression against the local 4.1.8_0287 backup. Never contacts the device.
use air_service::history::{archive::Archive, day, month, Range, Window};
use serde_json::json;
use std::{fs, path::Path, process::Command};

fn query(db: &Path, sql: &str) -> String {
    let result = Command::new("sqlite3")
        .args(["-batch", "-init", "/dev/null", "-readonly"])
        .arg(db)
        .arg(sql)
        .output()
        .expect("sqlite3");
    assert!(
        result.status.success(),
        "sqlite3 failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn history(db: &Path, channel: &str) {
    let key = if channel == "co2" { "co2e" } else { channel };
    let data = query(
        db,
        &format!("SELECT timeStamp,value FROM table_{key}_data ORDER BY timeStamp"),
    );
    let daily = query(db, &format!("SELECT CAST(julianday(date) AS INTEGER),minValue,maxValue FROM table_{channel}_daily ORDER BY date"));
    let mut samples = Vec::new();
    for row in data.lines() {
        let (t, x) = row.split_once('|').unwrap();
        samples.push((t.parse::<u64>().unwrap(), x.parse::<f32>().unwrap()));
    }
    let mut ranges = Vec::new();
    for row in daily.lines() {
        let mut fields = row.split('|');
        let date = fields.next().unwrap().parse::<i32>().unwrap();
        let min = fields.next().unwrap().parse::<f32>().unwrap();
        let max = fields.next().unwrap().parse::<f32>().unwrap();
        assert!(min <= max);
        ranges.push((date, Range { min, max }));
    }
    // PM was disabled at the time of this particular backup.
    if channel == "pm25" {
        assert!(samples.is_empty() && ranges.is_empty());
        println!("pm25: empty");
        return;
    }
    assert_eq!(samples.len(), 96);
    let end = samples.last().unwrap().0;
    let slots = day(end, samples.iter().copied());
    for (i, (t, x)) in samples.iter().enumerate() {
        assert_eq!(end - t, (95 - i) as u64 * 900);
        assert_eq!(slots[i], Some(*x));
    }
    assert_eq!(ranges.len(), 30);
    let today = ranges.last().unwrap().0;
    let days = month(
        today,
        ranges
            .iter()
            .flat_map(|&(date, r)| [(date, r.min), (date, r.max)]),
    );
    // 30 stored dates span 31 calendar days in the factory copy.
    for (index, slot) in days.iter().enumerate() {
        let date = today - 29 + index as i32;
        assert_eq!(*slot, ranges.iter().find(|r| r.0 == date).map(|r| r.1));
    }
    assert_eq!(days.iter().flatten().count(), 29);
    println!("{channel}: 96 quarters, 30 daily rows, 29 dates in window");
}

fn derived_indices(db: &Path, export: Option<&Path>) {
    use air_service::sensors::indices::{pmv, poa};
    // A PMV pair must come from the same observation. Daily extrema of
    // temperature and humidity may have occurred at different times.
    let rows = query(
        db,
        "SELECT t.timeStamp,t.value,h.value,c.value,p.value,a.value,v.value
        FROM table_temp_data t JOIN table_humi_data h USING(timeStamp)
        JOIN table_co2e_data c USING(timeStamp) JOIN table_pmv_data p USING(timeStamp)
        JOIN table_poa_data a USING(timeStamp) JOIN table_tvoc_data v USING(timeStamp) ORDER BY t.timeStamp",
    );
    let mut samples = Vec::new();
    for row in rows.lines() {
        let (at, numbers) = row.split_once('|').unwrap();
        let at = at.parse::<u64>().unwrap();
        let [t, h, co2, comfort, air, voc] = values(numbers);
        samples.push((at, [co2, t, h, voc], [comfort, air]));
        assert_eq!(pmv(t, h).map(f32::from), Some(comfort), "PMV at {at}");
        assert_eq!(poa(co2).map(f32::from), Some(air), "POA at {at}");
    }
    assert_eq!(samples.len(), 96);
    assert!(samples.windows(2).all(|pair| pair[0].0 + 900 == pair[1].0));
    replay_archive(&samples, export);
    // POA decreases with CO2. Compare opposite ends of each day's range.
    let rows = query(
        db,
        "SELECT c.date,c.minValue,c.maxValue,p.minValue,p.maxValue
        FROM table_co2_daily c JOIN table_poa_daily p USING(date)",
    );
    let mut dates = std::collections::BTreeSet::new();
    for row in rows.lines() {
        let (date, numbers) = row.split_once('|').unwrap();
        assert!(dates.insert(date));
        let [lo, hi, min_air, max_air] = values(numbers);
        assert_eq!(poa(hi).map(f32::from), Some(min_air), "POA min on {date}");
        assert_eq!(poa(lo).map(f32::from), Some(max_air), "POA max on {date}");
    }
    assert_eq!(dates.len(), 30);
    println!("PMV and POA: 96 synchronized quarters each, 30 POA daily ranges");

    fn values<const N: usize>(row: &str) -> [f32; N] {
        row.split('|')
            .map(|x| x.parse().unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    }
}

// Replay recorded sensor columns only. Check both the physical series and
// the recomputed indices through the read-only path used by /v1/history.
type Recorded = (u64, [f32; 4], [f32; 2]);

fn replay_archive(samples: &[Recorded], export: Option<&Path>) {
    use std::os::unix::fs::DirBuilderExt;
    let create = |path: &Path| fs::DirBuilder::new().mode(0o700).create(path).unwrap();
    let dir = std::env::temp_dir().join(format!("cgs1-reference-{}", std::process::id()));
    create(&dir);
    let path = dir.join("replay.sqlite3");
    let mut archive = Archive::open(&path).unwrap();
    for &(at, values, _) in samples {
        assert!(archive.accept(at * 1000, values.map(Some)).unwrap());
    }
    drop(archive);
    let reader = Archive::read_only(&path).unwrap();
    let last = samples.last().unwrap().0;
    let daily = reader.history(last * 1000, Window::Day).unwrap();
    let display = reader
        .display_history_with_offset(last * 1000, Window::Day, None)
        .unwrap();
    let monthly = reader.history(last * 1000, Window::Month).unwrap();
    drop(reader);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();

    // This fixture has no user corrections. Reopening the SQLite file and
    // selecting the display path must preserve values, gaps and UTC slots.
    for history in [&daily, &display] {
        assert_eq!(history["start_ms"], samples[0].0 * 1000);
        assert_eq!(history["step_ms"], 900_000);
        assert_eq!(history["end_ms"], last * 1000);
        for (i, key) in ["co2", "temperature", "humidity", "tvoc", "pm25"]
            .into_iter()
            .enumerate()
        {
            let series = history["sensors"][key].as_array().unwrap();
            assert_eq!(series.len(), samples.len());
            for (slot, (at, values, _)) in samples.iter().enumerate() {
                let time = history["start_ms"].as_u64().unwrap()
                    + slot as u64 * history["step_ms"].as_u64().unwrap();
                assert_eq!(time, at * 1000);
                let value = &series[slot];
                if let Some(expected) = values.get(i) {
                    assert_eq!(value.as_f64().unwrap() as f32, *expected, "{key} at {at}");
                } else {
                    assert!(value.is_null(), "unexpected PM2.5 at {at}");
                }
            }
        }
    }
    println!("Archive replay: 96 UTC slots, 384 sensor values and 96 PM2.5 gaps match in raw and display history");
    let local_day = |s: u64| ((s + 10800) / 86400) as i32;
    for (i, key) in ["pmv", "poa"].into_iter().enumerate() {
        let series = &daily["indices"][key];
        for (slot, (at, _, expected)) in samples.iter().enumerate() {
            assert_eq!(
                series[slot].as_i64(),
                Some(expected[i] as i64),
                "{key} at {at}"
            );
        }
        let days = month(
            local_day(last),
            samples
                .iter()
                .map(|(at, _, expected)| (local_day(*at), expected[i])),
        );
        for (slot, range) in days.into_iter().enumerate() {
            let actual = &monthly["indices"][key][slot];
            match range {
                Some(r) => {
                    assert_eq!(actual["min"].as_i64(), Some(r.min as i64));
                    assert_eq!(actual["max"].as_i64(), Some(r.max as i64));
                }
                None => assert!(actual.is_null()),
            }
        }
    }
    println!("Archive replay: 96/96 for PMV and POA, daily ranges for recorded quarters match");
    if let Some(dir) = export {
        // Minimal display input. No settings, network identifiers or device tokens.
        create(dir);
        let mut sensors = json!({});
        for (name, column) in daily["sensors"].as_object().unwrap() {
            let value = &column[95];
            let status = if value.is_null() {
                "disabled"
            } else {
                "collecting"
            };
            sensors[name] = json!({"status":status,"value":value});
        }
        let state = json!({"version":1,"simulated":false,"source":"reference","now_ms":last*1000,
            "sensors":sensors,"indices":{"pmv":daily["indices"]["pmv"][95],"poa":daily["indices"]["poa"][95]}});
        for (name, data) in [("state", &state), ("24h", &daily), ("30d", &monthly)] {
            let file = fs::File::create_new(dir.join(format!("{name}.json"))).unwrap();
            serde_json::to_writer(file, data).unwrap();
        }
    }
}

fn inventory(root: &Path) {
    let matrix = fs::read_to_string("docs/MATRIX.md").unwrap();
    let qml = root.join("QML");
    let sources: Vec<_> = matrix
        .lines()
        .filter(|line| line.starts_with("| "))
        .filter_map(|line| line.split('|').nth(2))
        .flat_map(|cell| cell.split('`').skip(1).step_by(2))
        .collect();
    for path in &sources {
        assert!(qml.join(path).exists(), "Missing QML source: {path}");
    }
    let mut dirs = vec![qml.clone()];
    let mut count = 0;
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|x| x == "qml") {
                let rel = path.strip_prefix(&qml).unwrap();
                assert!(
                    sources.iter().any(|s| rel.starts_with(s)),
                    "Unmapped QML: {rel:?}"
                );
                count += 1;
            }
        }
    }
    assert_eq!(count, 188);
    println!("{count} QML files mapped to docs/MATRIX.md");
}

fn main() {
    let root = Path::new("../backups/2026-12-14_00-47-49");
    let db = root.join("Snow.db");
    assert_eq!(query(&db, "PRAGMA quick_check;").trim(), "ok");
    for channel in ["co2", "pm25", "tvoc", "temp", "humi", "pmv", "poa"] {
        history(&db, channel);
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let export = match args.as_slice() {
        [] => None,
        [flag, path] if flag == "--export" => Some(Path::new(path)),
        _ => panic!("expected [--export NEW_DIRECTORY]"),
    };
    derived_indices(&db, export);
    inventory(root);
}
