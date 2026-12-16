use super::*;
use history::{
    archive,
    feeds::{Feed, Window},
    Point, CHANNELS,
};
use std::collections::{BTreeMap, BTreeSet};

type Sample = [Option<f64>; 4];
type Cycles = BTreeMap<i64, Sample>;
type Key = (i64, i64, i64);
struct History {
    rows: BTreeMap<Key, Sample>,
    particles: BTreeMap<Key, Option<f64>>,
}
fn same(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-6 * x.abs().max(y.abs()),
        _ => a == b,
    }
}
fn cycles(log: &str) -> Result<Cycles> {
    let mut rows = Cycles::new();
    let mut valid = [0; 4];
    for line in log.lines().filter(|s| s.starts_with("cycle=")) {
        let m = pattern!(r"^cycle=(\d+) at=(\d+) values=\[(.*?)\] tvoc_raw=.*$")
            .captures(line)
            .context("invalid station cycle")?;
        ensure!(
            !line.contains("clock_trusted=false"),
            "untrusted station clock"
        );
        let at = m[2].parse()?;
        ensure!(
            m[1].parse::<usize>()? == rows.len() + 1
                && at > rows.keys().next_back().copied().unwrap_or(0),
            "station cycles or timestamps are out of sequence"
        );
        let fields = m[3].split(", ").collect::<Vec<_>>();
        ensure!(fields.len() == 4, "unexpected station reading width");
        let mut values = [None; 4];
        for (i, v) in fields.into_iter().enumerate() {
            if v == "None" {
                continue;
            }
            let n = v
                .strip_prefix("Some(")
                .and_then(|s| s.strip_suffix(')'))
                .unwrap_or(v)
                .parse::<f64>()?;
            ensure!(n.is_finite(), "non-finite reading");
            values[i] = Some(n);
            valid[i] += 1;
        }
        rows.insert(at, values);
    }
    ensure!(
        rows.len() >= 55
            && log.lines().next_back()
                == Some(format!("cycles={} valid={valid:?}", rows.len()).as_str()),
        "station summary does not match the recorded cycles"
    );
    ensure!(
        valid[..3].iter().all(|n| *n > 0) && valid[3] == 0,
        "unexpected sensor coverage"
    );
    Ok(rows)
}
fn check_panel(log: &str, count: usize) -> Result<()> {
    let mut last = 0;
    let mut n = 0;
    let mut end = false;
    for line in log.lines() {
        ensure!(!end, "unexpected data after panel shutdown");
        if line.starts_with("panel_heartbeat") {
            let m = pattern!(r"^panel_heartbeat ([1-9][0-9]*)$")
                .captures(line)
                .context("invalid panel heartbeat")?;
            let next = m[1].parse::<usize>()?;
            ensure!(next > last, "panel CO2 poll count did not increase");
            last = next;
            n += 1;
        }
        end = line == "end" || line.starts_with("end ");
    }
    ensure!(n >= 2, "missing panel heartbeats");
    ensure!(last <= count, "panel CO2 poll count exceeds station cycles");
    ensure!(end, "panel clean shutdown is missing");
    Ok(())
}
fn database(path: &Path) -> Result<History> {
    let db = archive::open(path)?;
    let key =
        |r: &rusqlite::Row| -> rusqlite::Result<Key> { Ok((r.get(0)?, r.get(1)?, r.get(2)?)) };
    let mut stmt = db.prepare("SELECT * FROM readings")?;
    ensure!(stmt.column_count() == 7, "unexpected readings schema");
    let rows = stmt
        .query_map([], |r| {
            Ok((key(r)?, [r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?]))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut particles = BTreeMap::new();
    if db.table_exists(None, "particles")? {
        let mut stmt = db.prepare("SELECT * FROM particles")?;
        ensure!(stmt.column_count() == 4, "unexpected particles schema");
        for row in stmt.query_map([], |r| Ok((key(r)?, r.get(3)?)))? {
            let (k, v) = row?;
            ensure!(particles.insert(k, v).is_none(), "duplicate PM row");
        }
    }
    Ok(History { rows, particles })
}
fn check_db(out: &Path, cycles: &Cycles, panel: bool) -> Result<()> {
    let before = database(&out.join("before.sqlite3"))?;
    let after = database(&out.join("after.sqlite3"))?;
    ensure!(
        after
            .particles
            .iter()
            .all(|(k, v)| before.particles.get(k) == Some(v)),
        "unexpected new PM2.5 rows"
    );
    for (key @ &(slot, q, at), values) in &before.rows {
        if after.rows.get(key) == Some(values) {
            continue;
        }
        ensure!(
            q == 0
                && after
                    .rows
                    .keys()
                    .any(|&(s, i, t)| s == slot && i == 0 && t > at),
            "history row disappeared without a newer checkpoint"
        );
    }
    let mut new = 0;
    let mut points = vec![];
    for (key @ &(slot, q, at), values) in &after.rows {
        ensure!(q == 0 || q == 1, "invalid quarter flag");
        if q == 1 {
            let [a, b, c, d] = *values;
            points.push(Point {
                slot,
                observed: at,
                values: [a, b, c, d, after.particles.get(key).copied().flatten()],
            });
        }
        if before.rows.get(key) == Some(values) {
            continue;
        }
        new += 1;
        ensure!(
            q == 0
                || slot
                    .checked_sub(at)
                    .is_some_and(|delta| (0..=6000).contains(&delta)),
            "quarter used an out-of-window sample"
        );
        ensure!(
            cycles
                .get(&at)
                .is_some_and(|c| c.iter().zip(values).all(|(&a, &b)| same(a, b))),
            "SQLite row does not match the station readings"
        );
    }
    ensure!(new > 0, "invalid history update");
    println!("preserved {} new {new}", after.rows.len() - new);
    if panel {
        for window in [Window::Hours, Window::Days] {
            let data = read_json(out.join(format!("history-{}.json", window.name())))?;
            Feed {
                window,
                display: false,
                indexed: false,
                data,
            }
            .compare(&points, &[], true)?;
        }
        println!("PASS 24h and 30d chart data, including gaps");
    }
    Ok(())
}
fn http(out: &Path, cycles: &Cycles, panel: bool) -> Result<usize> {
    let mut health = BTreeSet::new();
    let mut states = BTreeSet::new();
    for entry in fs::read_dir(out)? {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        if let Some(s) = name.strip_suffix("-health.json") {
            health.insert(s.to_string());
        }
        if let Some(s) = name.strip_suffix("-state.json") {
            states.insert(s.to_string());
        }
    }
    ensure!(
        !health.is_empty() && health == states,
        "missing paired HTTP snapshots"
    );
    let mut collecting = false;
    for prefix in &health {
        let h = read_json(out.join(format!("{prefix}-health.json")))?;
        ensure!(
            h["simulated"] == false
                && h.get("mqtt") == Some(&Value::Null)
                && h.get("mqtt_source").map_or(!panel, |v| v == "unavailable"),
            "MQTT was not disabled in {prefix}-health.json"
        );
        let state = read_json(out.join(format!("{prefix}-state.json")))?;
        ensure!(
            state["simulated"] == false && state["source"] == "direct",
            "expected direct station readings"
        );
        let sensors = &state["sensors"];
        let pm = &sensors["pm25"];
        ensure!(
            pm["status"] == "disabled"
                && pm["powered"] == false
                && pm["polls"] == 0
                && pm.get("value") == Some(&Value::Null)
                && pm.get("sampled_ms") == Some(&Value::Null),
            "PM2.5 was active in {prefix}-state.json"
        );
        collecting |= CHANNELS[..3]
            .iter()
            .all(|k| sensors[*k]["status"] == "collecting");
        for (i, &k) in CHANNELS[..4].iter().enumerate() {
            let reading = &sensors[k];
            let v = number(reading.get("value").context("missing reading")?)?;
            if v.is_some() {
                ensure!(
                    cycles
                        .get(&mark("sampled_ms", reading)?)
                        .is_some_and(|row| same(row[i], v)),
                    "{k} HTTP sample does not match the station log"
                )
            }
        }
    }
    ensure!(
        collecting,
        "HTTP never showed CO2, temperature and humidity collecting together"
    );
    Ok(health.len())
}

pub fn verify(out: &Path) -> Result<()> {
    let panel = has_panel(out)?;
    let read = |f: &str| fs::read_to_string(out.join(f));
    let cycles = cycles(&read("station.log")?)?;
    let guard = read("guard.log")?;
    let (id, at) = guard_result(&guard, read("previous")?.trim(), panel)?;
    if panel {
        check_panel(&read("panel.log")?, cycles.len())?
    }
    let launcher = sha(out.join("original"))?;
    let file = out.join("recovery.json");
    if panel || file.exists() {
        recovery(&read_json(file)?, id, at, &launcher, panel)?
    } else {
        let re = regex::Regex::new(&format!(
            r"(?m)^{id}\n(\d+(?:\.\d+)?) [^\n]+\n{launcher}  {START}\nstation= app=[1-9]\d* watchdog=[1-9]\d* node=.*$"
        ))?;
        ensure!(
            re.captures_iter(&read("timeline.txt")?)
                .any(|m| m[1].parse::<f64>().is_ok_and(|n| n >= at + 5.0)),
            "saved timeline does not show delayed SnowApp recovery"
        );
    }
    check_db(out, &cycles, panel)?;
    let count = http(out, &cycles, panel)?;
    println!(
        "PASS {} cycles, {count} HTTP snapshots, SQLite and rollback log",
        cycles.len()
    );
    Ok(())
}
