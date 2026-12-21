//! The web response never forwards a raw heartbeat or a /proc file.
use crate::system::Supply;
use serde_json::{json, Value};
use std::{fs, path::Path};

fn text(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn battery() -> (Option<u8>, Option<Supply>) {
    let percent = text("/sys/class/power_supply/battery/capacity")
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|p| *p <= 100);
    (
        percent,
        Supply::parse(&text("/sys/class/power_supply/battery/status")),
    )
}

pub(super) fn powered() -> bool {
    matches!(battery(),(Some(50..=100), Some(supply)) if supply.external())
}

pub(super) fn space(dir: &Path) -> Option<(u64, u64)> {
    let stat = rustix::fs::statvfs(dir).ok()?;
    Some((
        stat.f_bavail.saturating_mul(stat.f_frsize) / 1024,
        stat.f_favail,
    ))
}

pub(super) fn report(dir: &Path) -> Value {
    let device = dir == Path::new(device_paths::CONFIG);
    let heartbeat = if device {
        text("panel.health")
    } else {
        String::new()
    };
    let (renderer, held, cycles) = display_status(&heartbeat);
    let uptime = text("/proc/uptime")
        .split('.')
        .next()
        .and_then(|s| s.parse::<u64>().ok());
    // The stock CGS1 kernel has MemFree but no MemAvailable.
    let memory = text("/proc/meminfo").lines().find_map(|line| {
        line.strip_prefix("MemFree:")?
            .split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()
    });
    let (percent, supply) = battery();
    json!({"uptimeSeconds":device.then_some(uptime),"freeKiB":device.then(||space(dir).map(|v|v.0)),
       "memoryKiB":device.then_some(memory),"batteryPercent":device.then_some(percent),
       "charging":device.then_some(supply.map(Supply::external)),"renderer":renderer,
       "displayHeld":held,"cycles":cycles,
       "journalKiB":air_journal::dir().filter(|_|device).map(|d|air_journal::size(d).div_ceil(1024))})
}

fn display_status(heartbeat: &str) -> (&'static str, bool, Option<u64>) {
    let field = |name: &str| {
        heartbeat
            .split_ascii_whitespace()
            .find_map(|s| s.strip_prefix(name))
    };
    let renderer = match field("renderer=") {
        Some("mali") => "Mali",
        _ => "—",
    };
    let cycles = field("cycle=").and_then(|s| s.parse::<u64>().ok());
    (
        renderer,
        renderer == "Mali" && field("held=") == Some("1"),
        cycles,
    )
}

#[test]
fn display_fault_does_not_hide_fresh_sensor_cycles() {
    assert_eq!(
        display_status("cycle=41 renderer=mali held=0"),
        ("Mali", false, Some(41))
    );
    assert_eq!(
        display_status("cycle=42 renderer=mali held=1"),
        ("Mali", true, Some(42))
    );
    assert_eq!(
        display_status("renderer=unknown held=1"),
        ("—", false, None)
    );
}
