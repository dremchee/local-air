//! The USB first boot: what the launcher left, and the confirmed job itself.
//! The LCD owns the confirmation in `app::installation`.
use super::{
    diagnostics,
    ota::{Slot, BUSY},
    package,
};
use crate::Result;
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const SCRIPT: &str = "/tmp/air-appliance/install.sh";
const READY: &str = "/tmp/air-appliance/ready";

/// The state of the installation at the start of a USB session.
pub(crate) enum Found {
    Trial,
    Installed,
    /// Confirmed before, but the dispatcher is not in place.
    Incomplete,
}

pub(crate) enum Outcome {
    Failed,
    Power,
    /// The supervisor took over the return to stock.
    Restoring,
    RestoreFailed,
    Done,
    Offline,
}

/// The first value tells whether the device still has the stock profile.
pub(crate) fn detect() -> Option<(bool, Found)> {
    use std::os::unix::fs::MetadataExt;
    // The boot launcher creates this private directory before the guard.
    let private = fs::symlink_metadata("/tmp/air-appliance")
        .is_ok_and(|m| m.is_dir() && m.uid() == 0 && m.mode() & 0o077 == 0);
    if !private
        || !fs::symlink_metadata(SCRIPT)
            .is_ok_and(|m| m.is_file() && m.uid() == 0 && m.mode() & 0o077 == 0)
        || fs::read_to_string("/tmp/air-appliance/session")
            .ok()
            .is_none_or(|s| std::env::current_dir().ok().as_deref() != Some(Path::new(s.trim())))
    {
        return None;
    }
    let stock = match fs::read_to_string("/tmp/air-appliance/install.profile")
        .ok()?
        .trim()
    {
        "stock" => true,
        "custom" => false,
        _ => return None,
    };
    // A display process can restart within the same USB boot. Never
    // offer installation again once it has been confirmed.
    let found = if !Path::new(device_paths::BIN).join("keep").exists() {
        Found::Trial
    } else if dispatcher_installed() {
        Found::Installed
    } else {
        Found::Incomplete
    };
    Some((stock, found))
}

/// The installed pair and the USB guard can both take a restart.
pub(crate) fn restart_ready() -> bool {
    dispatcher_installed() && Path::new(READY).is_file()
}

fn dispatcher_installed() -> bool {
    use std::os::unix::fs::MetadataExt;
    let ota = Path::new(device_paths::ROOT).join("ota");
    let Ok(start) = fs::symlink_metadata("/data/etc/init.d/start.sh") else {
        return false;
    };
    ota.join("public.key").is_file()
        && fs::symlink_metadata(ota.join("dispatcher"))
            .is_ok_and(|d| d.is_file() && d.dev() == start.dev() && d.ino() == start.ino())
}

fn shell() -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.env_clear()
        .env("PATH", "/sbin:/bin:/usr/sbin:/usr/bin")
        .stdin(Stdio::null());
    cmd
}

/// Install the running USB trial or restore the stock firmware.
pub(crate) fn run(restore: bool, get: fn(&str) -> Result<Value>) -> Outcome {
    let Some(_slot) = Slot::claim(&BUSY) else {
        return Outcome::Failed;
    };
    for _ in 0..100 {
        if Path::new(READY).is_file() {
            break;
        }
        if Path::new("return.request").exists() || Path::new("shutdown.request").exists() {
            return Outcome::Failed;
        }
        thread::sleep(Duration::from_secs(1));
    }
    if !diagnostics::powered() {
        return Outcome::Power;
    }
    if !Path::new(READY).is_file() {
        return Outcome::Failed;
    }
    if restore {
        let script = device_paths::render(include_str!(
            "../../../station/scripts/appliance/restore-stock.sh"
        ));
        if shell()
            .args(["-ec", &script, "restore-stock", "--end-trial"])
            .status()
            .is_ok_and(|s| s.success())
        {
            // The supervisor now owns the hand-off. Do not schedule another job.
            return Outcome::Restoring;
        }
        return Outcome::RestoreFailed;
    }
    // Execute the same verified bytes for both samples and activation. No
    // path lookup after verification, including during the observation delay.
    let Ok(script) = fs::read_to_string(SCRIPT) else {
        return Outcome::Failed;
    };
    if !fs::read_to_string("/tmp/air-appliance/install.sha256")
        .is_ok_and(|hash| hash.trim() == package::sha(script.as_bytes()))
        || verify(get, &script).is_err()
    {
        return Outcome::Failed;
    }
    let ok = shell()
        .args(["-ec", &script, "install.sh", "install"])
        .status()
        .is_ok_and(|s| s.success());
    if !Path::new(device_paths::BIN).join("keep").is_file() {
        Outcome::Failed
    } else if ok && dispatcher_installed() {
        Outcome::Done
    } else {
        Outcome::Offline
    }
}

fn sample(script: &str) -> Result<(String, u64, u64)> {
    let out = shell()
        .args(["-ec", script, "install.sh", "sample"])
        .output()?;
    if !out.status.success() {
        return Err("invalid session".into());
    }
    parse(std::str::from_utf8(&out.stdout)?)
}

fn parse(s: &str) -> Result<(String, u64, u64)> {
    let (pids, pair) = s.trim().split_once('\n').ok_or("missing heartbeat")?;
    let (cycle, displayed) = pair
        .strip_prefix("cycle=")
        .and_then(|v| v.split_once(" displayed="))
        .ok_or("invalid heartbeat")?;
    if pids.split(' ').count() != 3
        || !pids
            .split(' ')
            .all(|pid| pid.parse::<u32>().is_ok_and(|n| n > 0))
    {
        return Err("invalid processes".into());
    }
    Ok((pids.to_owned(), cycle.parse()?, displayed.parse()?))
}

fn verify(get: fn(&str) -> Result<Value>, script: &str) -> Result<()> {
    let (pids, cycle, shown) = sample(script)?;
    thread::sleep(Duration::from_secs(7));
    let (last, n, d) = sample(script)?;
    if pids != last || cycle == 0 || shown == 0 || n <= cycle || d <= shown || d < 20 {
        return Err("stalled session".into());
    }
    reports(get, n)?;
    let history = Command::new(device_paths::Programs::CURRENT.service_path())
        .arg("--device-history")
        .output()?;
    if !history.status.success()
        || serde_json::from_slice::<Value>(&history.stdout)?["integrity"] != "ok"
    {
        return Err("history integrity".into());
    }
    Ok(())
}

fn reports(get: impl Fn(&str) -> Result<Value>, cycle: u64) -> Result<()> {
    let health = get("health")?;
    let packet = get("v1/state")?;
    let state = air_sensors::state::StationState::decode(&packet)?;
    // Compare the history's exact channel keys with the collector's packet.
    let sensors = packet["sensors"].as_object().ok_or("no readings")?;
    let co2 = state.sensors.co2;
    if health["simulated"] != false
        || !state.direct()
        || state.clock_available == Some(false)
        || !health["polls"]
            .as_u64()
            .is_some_and(|p| p >= cycle && p - cycle <= 4)
        || co2.status != Some(air_sensors::state::Status::Collecting)
        || co2.value.is_none()
    {
        return Err("invalid readings".into());
    }
    for (window, count) in [("24h", 96), ("30d", 30)] {
        let data = get(&format!("v1/history/{window}"))?;
        if data["simulated"] != false
            || data["window"] != window
            || !sensors.keys().all(|k| {
                data["sensors"][k]
                    .as_array()
                    .is_some_and(|a| a.len() == count)
            })
        {
            return Err("invalid history".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
