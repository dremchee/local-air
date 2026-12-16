//! Collect and cross-check boot evidence without modifying the device.
use super::*;
use device_paths::{BOOT, HISTORY};
mod evidence;
#[cfg(test)]
mod tests;
pub mod trial;
fn has_panel(out: &Path) -> Result<bool> {
    let manifest = fs::read_to_string(out.join("manifest"))?;
    let mut lines = manifest
        .lines()
        .filter(|s| s.split_whitespace().next_back() == Some("air-display"));
    let Some(line) = lines.next() else {
        return Ok(false);
    };
    ensure!(
        lines.next().is_none() && pattern!(r"^[0-9a-fA-F]{64}  air-display$").is_match(line),
        "invalid air-display entry in manifest"
    );
    Ok(true)
}
fn pull_history(out: &Path, name: &str, timeout: u64) -> Result<()> {
    let path = out.join(format!("{name}.sqlite3"));
    ensure!(!path.is_symlink(), "unexpected history symlink");
    adb_timeout(&["pull", HISTORY, text(&path)?], timeout)?;
    let remote = adb_timeout(&["shell", &format!("sha256sum {HISTORY}")], timeout)?;
    ensure!(
        remote.split_whitespace().next() == Some(&sha(path)?),
        "history changed during collection"
    );
    Ok(())
}
fn guard_result<'a>(guard: &'a str, old: &str, panel: bool) -> Result<(&'a str, f64)> {
    let mut restored =
        pattern!(r"(?m)^\d+(?:\.\d+)? restored=yes boot_id=([a-f0-9-]{36})\b").captures_iter(guard);
    let id = restored
        .next()
        .context("missing launcher restoration")?
        .get(1)
        .unwrap()
        .as_str();
    ensure!(
        restored.next().is_none() && id != old,
        "guard did not restore the launcher on a new boot"
    );
    ensure!(
        pattern!(r"(?m)^\d+(?:\.\d+)? before_station snowapp=absent watchdog=absent$")
            .is_match(guard),
        "SnowApp or its watchdog was active before the station"
    );
    let release = |re: &regex::Regex, name: &str| -> Result<f64> {
        let times: Vec<_> = re.captures_iter(guard).collect();
        ensure!(times.len() == 1, "{name} did not exit successfully");
        Ok(times[0][1].parse()?)
    };
    let mut at = release(
        pattern!(r"(?m)^(\d+(?:\.\d+)?) released=[1-9]\d* result=0 reason=exit$"),
        "station",
    )?;
    if panel {
        at = at.max(release(
            pattern!(
                r"(?m)^(\d+(?:\.\d+)?) panel_released=[1-9]\d* result=0(?: samples=[1-9]\d*)?$"
            ),
            "panel",
        )?)
    }
    Ok((id, at))
}
fn recovery(v: &Value, id: &str, at: f64, launcher: &str, panel: bool) -> Result<()> {
    ensure!(
        v["boot_id"] == id,
        "SnowApp recovery belongs to a different boot"
    );
    let uptime = v["uptime"]
        .as_f64()
        .or_else(|| v["uptime"].as_str()?.parse().ok())
        .context("invalid uptime")?;
    ensure!(
        uptime.is_finite() && uptime >= at + 5.0,
        "SnowApp recovery was captured too soon after release"
    );
    ensure!(
        v["launcher"] == launcher && v["disarmed"] == "yes",
        "original launcher is missing or the trial remains armed"
    );
    ensure!(
        v["station"] == "",
        "local-air is still running after rollback"
    );
    ensure!(
        !panel || v["panel"] == "",
        "air-display is still running after rollback"
    );
    ensure!(
        ["app", "watchdog"].iter().all(|key| v[*key]
            .as_str()
            .is_some_and(|s| pattern!(r"^[1-9][0-9]*$").is_match(s))),
        "SnowApp or its watchdog did not return"
    );
    ensure!(
        v["lock"] == v["app"] && v["uart"] == "yes" && v["touch"] == "yes",
        "SnowApp did not regain the UART and touchscreen"
    );
    ensure!(
        v["pm_disabled"] == "yes",
        "PM2.5 is enabled in the restored OEM settings"
    );
    Ok(())
}
fn shell(script: &str) -> Result<String> {
    adb_timeout(&["shell", script], 6)
}
fn fetch(endpoint: &str) -> Result<Value> {
    Ok(serde_json::from_str(&shell(&format!(
        "curl --noproxy '*' -m 2 -fsS http://127.0.0.1:18787/{endpoint}"
    ))?)?)
}
fn save(path: &Path, v: &Value) -> Result<()> {
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().context("missing output directory")?)?;
    writeln!(tmp, "{v}")?;
    tmp.persist(path)?;
    Ok(())
}

fn collect(out: &Path, panel: bool) -> Result<()> {
    let old = fs::read_to_string(out.join("previous"))?;
    let launcher = sha(out.join("original"))?;
    let script = commands::snapshot(
        BOOT,
        if panel {
            " panel=$(pidof air-display)"
        } else {
            ""
        },
    );
    let timeline = out.join("timeline.txt");
    ensure!(!timeline.is_symlink(), "unexpected timeline symlink");
    let mut log = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(timeline)?;
    let mut count = 0;
    let mut poll = || -> Result<bool> {
        let info = shell(&script)?;
        let lines = info.lines().collect::<Vec<_>>();
        if lines.len() < 4 || lines[0] == old.trim() {
            return Ok(false);
        }
        writeln!(log, "{info}")?;
        println!(
            "{} {} {}",
            lines[1].split_whitespace().next().unwrap_or_default(),
            lines[3],
            lines.last().unwrap()
        );
        if info.contains(" result=0 reason=exit") && info.contains(" released=") {
            let (id, at) = guard_result(&info, old.trim(), panel)?;
            let mut data = json!({});
            for line in shell(&commands::recover(BOOT))?.lines() {
                let (k, v) = line.split_once('=').context("invalid recovery snapshot")?;
                data[k] = json!(v)
            }
            recovery(&data, id, at, &launcher, panel)?;
            save(&out.join("recovery.json"), &data)?;
            return Ok(true);
        }
        if pattern!(r"^station=[1-9][0-9]* app= watchdog=").is_match(lines[3]) {
            let health = fetch("health")?;
            let state = fetch("v1/state")?;
            save(&out.join(format!("{count:02}-health.json")), &health)?;
            save(&out.join(format!("{count:02}-state.json")), &state)?;
            count += 1;
            if panel && count >= 2 {
                for w in ["24h", "30d"] {
                    let dest = out.join(format!("history-{w}.json"));
                    if !dest.exists() {
                        save(&dest, &fetch(&format!("v1/history/{w}"))?)?
                    }
                }
            }
        }
        Ok(false)
    };
    let deadline = Instant::now() + Duration::from_secs(245);
    let mut error = String::from("no reachable new boot");
    while Instant::now() < deadline {
        match poll() {
            Ok(true) => return Ok(()),
            Ok(false) => (),
            Err(e) => error = e.to_string(),
        }
        sleep(Duration::from_secs(5));
    }
    bail!("no verified SnowApp recovery before timeout ({error}), see timeline.txt")
}
pub fn check(mut args: Args) -> Result<()> {
    let saved = args.flag("--saved");
    let [path] = &args.0[..] else {
        bail!("{USAGE}")
    };
    ensure!(!path.starts_with('-'), "{USAGE}");
    let out = Path::new(path);
    if !saved {
        let panel = has_panel(out)?;
        collect(out, panel)?;
        for name in ["guard.log", "station.log", "panel.log"]
            .into_iter()
            .take(if panel { 3 } else { 2 })
        {
            let path = out.join(name);
            ensure!(!path.is_symlink(), "unexpected log symlink");
            adb_timeout(&["pull", &format!("{BOOT}/{name}"), text(&path)?], 6)?;
        }
        pull_history(out, "after", 6)?;
    }
    evidence::verify(out)?;
    if !saved {
        println!("PASS pre-SnowApp boot, live readings, SQLite, launcher, UART and touchscreen")
    }
    Ok(())
}
