//! Physical measurements, either observed via SnowApp or acquired during a guarded handoff.
mod battery;
mod calibration;
mod co2;
mod hardware;
pub use battery::battery_preflight;
mod clock;
mod direct;
mod feed;
mod particles;
mod profile;
pub use feed::Feed;
pub use particles::{appliance_pm25_off, pm25_cleanup};
mod station;
pub use direct::record;
pub use direct::station;
pub use station::{setup, standalone_ready, summary, window};
mod probe;
mod trace;
mod voc;
pub use probe::{probe_co2, probe_handoff};

use crate::sensors::{trh, tvoc};
use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;
use std::{
    error::Error,
    fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use trace::{Input, Trace};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn check_ownership(parent: Option<[&str; 4]>) -> Result<()> {
    let owner = parent
        .map(|[w, t, a, s]| probe::handoff(w, t, a, s))
        .transpose()?;
    co2::available(hardware::Board::device().configured()?, owner)
}

/// The supervisor waits for the selected CO₂ driver during a cold start.
pub(crate) fn co2_ready() -> Result<bool> {
    hardware::Board::device().co2_ready()
}

fn text(path: &str) -> io::Result<String> {
    Ok(fs::read_to_string(path)?.trim().to_owned())
}

fn workers() -> Result<[u32; 3]> {
    let mut tasks = [0; 3];
    let names = ["CO2Runner", "TRHRunner", "TVOCRunner"];
    let mut found = false;
    for entry in fs::read_dir("/proc")? {
        let path = entry?.path();
        if fs::read_link(path.join("exe")).ok().as_deref() != Some(Path::new("/data/bin/SnowApp")) {
            continue;
        }
        if found {
            return Err("multiple SnowApp processes".into());
        }
        found = true;
        for task in fs::read_dir(path.join("task"))? {
            let task = task?;
            let Ok(name) = fs::read_to_string(task.path().join("comm")) else {
                continue;
            };
            if let Some(index) = names.iter().position(|&n| n == name.trim()) {
                let status = fs::read_to_string(task.path().join("status"))?;
                if tasks[index] != 0
                    || !status.lines().any(|s| {
                        s.split_once(':')
                            .is_some_and(|(k, v)| k == "TracerPid" && v.trim() == "0")
                    })
                {
                    return Err("sensor worker busy or ambiguous".into());
                }
                tasks[index] = task.file_name().to_string_lossy().parse()?;
            }
        }
    }
    if tasks.contains(&0) {
        return Err("CGS1 SnowApp sensor workers not found".into());
    }
    Ok(tasks)
}

fn heat(data: &str, now: u64) -> Result<(u64, trh::Heat)> {
    let get = |name: &str| {
        data.lines()
            .filter_map(|s| s.split_once('='))
            .find_map(|(k, v)| (k == name).then_some(v))
            .ok_or("missing heat field")
    };
    let field = |key| -> Result<f64> {
        let v = get(key)?.parse::<f64>()?;
        if !(-10.0..=10.0).contains(&v) {
            return Err("invalid heat field".into());
        }
        Ok(v)
    };
    let saved = get("POWEROFF_TIME")?.parse::<u64>()?;
    if now.checked_sub(saved).is_none_or(|age| age > 600) {
        return Err("stale heat seed".into());
    }
    Ok((
        saved,
        trh::Heat {
            basic: field("FIX_BASICPART")?,
            wifi: field("FIX_WIFIPART")?,
            brightness: field("FIX_BRIGHTNESSPART")?,
            cpu_load: field("FIX_CPULOADPART")?,
            battery: field("FIX_BATTERYPART")?,
            charging: field("FIX_CHARGINGPART")?,
            warm_start: field("FIX_WARMSTARTPART")?,
            warm_target: field("FIX_WARMSTARTTARGETTEMP")?,
        },
    ))
}

fn device() -> Result<trh::DeviceState> {
    device_from(Path::new("/sys"))
}

/// TRHRunner's I/O: one SHT3x sample with the device state it was taken in.
fn climate(bus: &Path, sys: &Path) -> io::Result<(trh::Sample, trh::DeviceState)> {
    let sample = trh::read(bus)?;
    let state = device_from(sys).map_err(|e| io::Error::other(e.to_string()))?;
    Ok((sample, state))
}

fn device_from(sys: &Path) -> Result<trh::DeviceState> {
    let read = |key| fs::read_to_string(sys.join(key)).map(|s| s.trim().to_owned());
    let level: u16 = read("class/backlight/rk28_bl/actual_brightness")?.parse()?;
    // ScreenAPI leaves the backlight at 5 when blanked. TRHRunner passes
    // zero then, and brightness + 10 (capped by TempFixPart) while lit.
    let screen_on = level > 5;
    let brightness = if screen_on {
        level.saturating_add(10).min(1000)
    } else {
        0
    };
    let status = read("class/power_supply/battery/status")?;
    Ok(trh::DeviceState {
        wifi: read("class/net/wlan0/operstate").is_ok_and(|v| v == "up"),
        screen_on,
        brightness,
        // SystemRunner logs measured CPU load, but emits zero to TRHRunner.
        cpu_load: 0,
        charging: matches!(status.as_str(), "Full" | "Charging"),
        // tempFix.log's m_CurrentMA tracks the battery voltage in mV here.
        current_ma: read("class/power_supply/battery/voltage_now")?.parse::<i32>()? / 1000,
    })
}

#[derive(Serialize)]
struct Point {
    sensor: &'static str,
    raw: f32,
    value: f32,
    unit: &'static str,
    ready: bool,
}

fn create(path: &Path) -> Result<Connection> {
    // A new file per run. No existing database may be opened or migrated.
    if path
        .file_name()
        .is_none_or(|n| n.eq_ignore_ascii_case("Snow.db"))
        || path.starts_with("/data")
        || path.to_string_lossy().starts_with("file:")
        || path == Path::new(":memory:")
    {
        return Err("choose a new observation file outside /data".into());
    }
    let file = crate::history::database::resolve_parent(path)?;
    if file.starts_with("/data") {
        return Err("observation file must be outside /data".into());
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&file)?;
    let db = Connection::open_with_flags(
        &file,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch(
        "PRAGMA application_id=0x4C4F4253;
        PRAGMA user_version=1;
        CREATE TABLE observations (
            at_ms INTEGER NOT NULL, sensor TEXT NOT NULL, raw REAL NOT NULL,
            value REAL NOT NULL, unit TEXT NOT NULL, ready INTEGER NOT NULL,
            PRIMARY KEY(sensor,at_ms)
        ) STRICT, WITHOUT ROWID;",
    )?;
    Ok(db)
}

fn insert(tx: &rusqlite::Transaction<'_>, at_ms: u64, points: &[Point]) -> Result<()> {
    for p in points {
        tx.execute(
            "INSERT INTO observations VALUES(?,?,?,?,?,?)",
            params![at_ms, p.sensor, p.raw, p.value, p.unit, p.ready],
        )?;
    }
    Ok(())
}

fn save(db: &mut Connection, at_ms: u64, points: &[Point]) -> Result<()> {
    let tx = db.transaction()?;
    insert(&tx, at_ms, points)?;
    tx.commit()?;
    #[derive(Serialize)]
    struct Event<'a> {
        simulated: bool,
        source: &'static str,
        at_ms: u64,
        readings: &'a [Point],
    }
    let mut out = io::stdout().lock();
    serde_json::to_writer(
        &mut out,
        &Event {
            simulated: false,
            source: "snowapp_read",
            at_ms,
            readings: points,
        },
    )?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}

// Own only the tracer we spawned. On timeout or any error, ask strace to
// detach, then reap it even if the database or output stream failed.
struct Session(Child);
impl Drop for Session {
    fn drop(&mut self) {
        if self.0.try_wait().is_ok_and(|exit| exit.is_none()) {
            let _ = Command::new("/bin/kill")
                .args(["-INT", &self.0.id().to_string()])
                .status();
            for _ in 0..40 {
                if self.0.try_wait().is_ok_and(|exit| exit.is_some()) {
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

pub fn observe(duration: Duration, path: PathBuf) -> Result<()> {
    if !(5..=300).contains(&duration.as_secs()) {
        return Err("observation duration must be 5..300 seconds".into());
    }
    let tids = workers()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let mut filter = trh::Filter::new(heat(&text("/data/etc/temp_fix.ini")?, now)?.1);
    device()?;
    let mut db = create(&path)?;
    let mut trace = Trace::new(tids);
    let mut command = Command::new("/usr/bin/strace");
    command.args(["-ttt", "-xx", "-y", "-s", "96", "-e", "trace=read"]);
    for tid in tids {
        command.arg("-p").arg(tid.to_string());
    }
    let mut session = Session(
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let pipe = session.0.stderr.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(32);
    let reader = thread::spawn(move || {
        for line in BufReader::new(pipe)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if let Some(event) = trace.line(&line) {
                if tx.send(event).is_err() {
                    break;
                }
            }
        }
    });
    let end = Instant::now() + duration;
    let mut counts = [0u32; 3];
    let mut errors = 0;
    let mut last_climate = 0;
    let mut consecutive = 0;
    while Instant::now() < end {
        let (at, input) = match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(event) => event,
            Err(mpsc::RecvTimeoutError::Timeout) => break,
            Err(_) => return Err("sensor trace stopped early".into()),
        };
        match input {
            Input::Co2(r) => {
                save(
                    &mut db,
                    at,
                    &[Point {
                        sensor: air_sensors::Sensor::Co2.key(),
                        raw: r.raw_ppm.into(),
                        value: r.ppm,
                        unit: "ppm",
                        ready: true,
                    }],
                )?;
                counts[0] += 1;
            }
            Input::Climate(s) => {
                let (Ok(raw), Ok(state)) = (trh::decode(&s), device()) else {
                    errors += 1;
                    continue;
                };
                let r = filter.update(raw, state);
                counts[1] += 1;
                if at.checked_sub(last_climate).is_none_or(|gap| gap > 3000) {
                    consecutive = 0;
                }
                last_climate = at;
                consecutive += 1;
                let ready = consecutive >= 20;
                save(
                    &mut db,
                    at,
                    &[
                        Point {
                            sensor: air_sensors::Sensor::Temperature.key(),
                            raw: raw.milli_celsius as f32 / 1000.0,
                            value: r.celsius,
                            unit: "°C",
                            ready,
                        },
                        Point {
                            sensor: air_sensors::Sensor::Humidity.key(),
                            raw: raw.milli_percent as f32 / 1000.0,
                            value: r.relative_percent,
                            unit: "%",
                            ready,
                        },
                    ],
                )?;
            }
            Input::Voc(s) => {
                let Ok(r) = tvoc::Correction::default().decode(&s) else {
                    errors += 1;
                    continue;
                };
                save(
                    &mut db,
                    at,
                    &[Point {
                        sensor: air_sensors::Sensor::Tvoc.key(),
                        raw: r.raw_ppb,
                        value: r.ppb,
                        unit: "ppb",
                        ready: true,
                    }],
                )?;
                counts[2] += 1;
            }
            Input::BadFrame => errors += 1,
        }
    }
    drop(session);
    drop(rx);
    reader.join().map_err(|_| "sensor reader failed")?;
    air_journal::report!(
        "observed co2={} climate={} tvoc={} invalid={errors}",
        counts[0],
        counts[1],
        counts[2]
    );
    if counts.contains(&0) {
        return Err("incomplete sensor coverage".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_level_is_translated_once_for_the_heat_engine() {
        crate::supervisor::shutdown::fixture("heat-lcd", |_, sys| {
            let bat = sys.join("class/power_supply/battery");
            let lcd = sys.join("class/backlight/rk28_bl");
            fs::create_dir_all(&bat).unwrap();
            fs::create_dir_all(&lcd).unwrap();
            fs::write(bat.join("status"), "Full\n").unwrap();
            fs::write(bat.join("voltage_now"), "4190000\n").unwrap();
            let raw = trh::decode("24755,28985").unwrap();
            for (driver, expected) in [
                (0, 0),
                (5, 0),
                (20, 30),
                (106, 116),
                (990, 1000),
                (1000, 1000),
            ] {
                fs::write(lcd.join("actual_brightness"), driver.to_string()).unwrap();
                let state = device_from(sys).unwrap();
                assert_eq!(
                    (state.screen_on, state.brightness),
                    (expected != 0, expected)
                );
                assert_eq!(
                    (state.cpu_load, state.wifi, state.charging, state.current_ma),
                    (0, false, true, 4190)
                );
                let mut filter = trh::Filter::default();
                filter.update(raw, state);
                let first = 1.1 * f64::from(expected) / 1000. / 10. / 20.;
                assert!((filter.heat().brightness - first).abs() < 1e-12);
            }
            fs::write(lcd.join("actual_brightness"), "bad").unwrap();
            assert!(device_from(sys).is_err());
        });
    }

    #[test]
    fn heat_requires_a_recent_complete_and_finite_seed() {
        let seed = "POWEROFF_TIME=1000\nFIX_BASICPART=1.1\nFIX_WIFIPART=0\nFIX_BRIGHTNESSPART=0\nFIX_CPULOADPART=0\nFIX_BATTERYPART=0\nFIX_CHARGINGPART=0\nFIX_WARMSTARTPART=0\nFIX_WARMSTARTTARGETTEMP=0";
        let (saved, estimate) = heat(seed, 1600).unwrap();
        assert_eq!(saved, 1000);
        assert_eq!(estimate.basic, 1.1);
        assert!(heat(seed, 999).is_err());
        assert!(heat(seed, 1601).is_err());
        assert!(heat(&seed.replace("1.1", "NaN"), 1000).is_err());
        assert!(heat(seed.lines().next().unwrap(), 1000).is_err());
    }

    #[test]
    fn observation_files_are_isolated_and_never_reused() {
        let dir = std::env::temp_dir().join(format!("local-air-live-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for name in ["Snow.db", "snow.DB"] {
            assert!(create(&dir.join(name)).is_err());
        }
        assert!(create(Path::new("file:test?mode=memory")).is_err());
        assert!(create(Path::new(":memory:")).is_err());
        let path = dir.join("samples.sqlite3");
        let db = create(&path).unwrap();
        let id: i32 = db
            .query_row("PRAGMA application_id", [], |row| row.get(0))
            .unwrap();
        assert_eq!(id, 0x4C4F4253);
        drop(db);
        let before = fs::read(&path).unwrap();
        assert!(create(&path).is_err());
        assert_eq!(before, fs::read(&path).unwrap());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
