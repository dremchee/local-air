//! Exercise the real renderer over loopback with deterministic local fixtures.
use crate::{provider::Source, relay::Relay, run, Place, ZONES};
use anyhow::{ensure, Result};
use forecast_model::{AIR, HOUR, WEATHER};
use serde_json::{json, Value};
use std::{
    fs,
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

pub fn grid(p: &Place, air: bool, t: i64) -> Value {
    let first = t / 86400 * 86400 - 86400;
    let times = (0..408).map(|i| first + i * HOUR).collect::<Vec<_>>();
    let mut units = json!({"time":"unixtime"});
    let mut rows = json!({"time":times});
    for &(key, unit) in if air { AIR } else { WEATHER } {
        units[key] = json!(unit);
        rows[key] = Value::Array(
            times
                .iter()
                .map(|&t| {
                    let day = p.key != "America/Godthab" && (6..18).contains(&p.local(t).hour());
                    match key {
                        "is_day" => json!(u8::from(day)),
                        "weather_code" => json!(0),
                        "temperature_2m" => json!(if day { 5.7 } else { -2.7 }),
                        "uv_index" => json!(1.1),
                        _ => json!(50),
                    }
                })
                .collect(),
        );
    }
    json!({"utc_offset_seconds":0,"hourly_units":units,"hourly":rows})
}
pub fn geocode(url: &str) -> Result<Value> {
    ensure!(url.ends_with("/get?id=2988507"));
    Ok(
        json!({"id":2988507,"name":"Paris","timezone":"Europe/Paris","latitude":48.85,"longitude":2.35,"country_code":"FR"}),
    )
}
fn render(panel: &Path, dir: &Path, key: &str) -> Result<()> {
    let p = match key {
        "Рязань" => Place::catalogue(
            "Europe/Moscow",
            Some((54.62696, 39.70415)),
            Some(key.into()),
        )?,
        "Paris" => Place::catalogue("Europe/Moscow", None, None)?,
        _ => Place::catalogue(key, None, None)
            .or_else(|_| Place::catalogue(key, Some((0., 0.)), None))?,
    };
    let choice = if key == "Paris" {
        "geo:2988507:Europe/Paris:Paris"
    } else {
        &p.key
    }
    .to_string();
    let relay = Relay::new(p, Source::Fixture);
    let out = dir.join(key.replace('/', "-"));
    let addr = out.with_extension("addr");
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    fs::write(&addr, format!("{}\n", socket.local_addr()?))?;
    socket.set_nonblocking(true)?;
    let halt = AtomicBool::new(false);
    thread::scope(|scope| -> Result<()> {
        let worker = scope.spawn(|| -> Result<()> {
            while !halt.load(Ordering::Acquire) {
                match socket.accept() {
                    Ok((stream, _)) => relay.client(stream)?,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            Ok(())
        });
        let result = run(
            Command::new(panel)
                .args(["--outdoor-preview", &choice])
                .arg(addr)
                .arg(&out),
            35,
        );
        halt.store(true, Ordering::Release);
        worker.join().unwrap()?;
        result?;
        Ok(())
    })?;
    ensure!(
        fs::read_dir(&out)?
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|x| x == "png"))
            .count()
            == 10
    );
    for name in [
        "home",
        "summary",
        "weather",
        "weather-days",
        "aqi",
        "aqi-days",
        "aqi-about",
        "saver-0",
        "saver-1",
        "saver-2",
    ] {
        let image = fs::read(out.join(format!("{name}.png")))?;
        ensure!(
            image.starts_with(b"\x89PNG\r\n\x1a\n")
                && image.get(16..24) == Some(&[0, 0, 2, 208, 0, 0, 2, 208]),
            "invalid preview for {key}"
        );
    }
    Ok(())
}
pub fn check(args: &[String]) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (panel, dir) = match args {
        [panel] => (panel, tmp.path()),
        [panel, flag, path] if flag == "--out" => {
            fs::create_dir(path)?;
            (panel, Path::new(path))
        }
        _ => anyhow::bail!(crate::USAGE),
    };
    let binary = fs::canonicalize(panel)?;
    let panel = binary.as_path();
    let cases = ZONES.lines().chain(["Рязань", "Paris"]).collect::<Vec<_>>();
    thread::scope(|s| -> Result<()> {
        let handles = cases
            .chunks(cases.len().div_ceil(4))
            .map(|group| {
                s.spawn(move || -> Result<()> {
                    for key in group {
                        render(panel, dir, key)?;
                    }
                    Ok(())
                })
            })
            .collect::<Vec<_>>();
        for h in handles {
            h.join().unwrap()?;
        }
        Ok(())
    })?;
    println!(
        "PASS {} cities, {} panel frames over loopback",
        cases.len(),
        cases.len() * 10
    );
    Ok(())
}
