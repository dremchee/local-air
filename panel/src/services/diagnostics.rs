//! The web response never forwards a raw heartbeat or a /proc file.
use crate::system::Supply;
use serde_json::{json, Value};
use std::{fs, path::Path};

pub(super) fn text(path: &str) -> String {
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

pub(crate) fn powered() -> bool {
    enough(battery(), false)
}

/// The startup scripts come from the USB installation, not from an update.
/// Without their consent an update would wait for a cable after the approval.
pub(crate) fn updates_on_battery() -> bool {
    text(super::ota::CONTROL).trim() == "battery"
}

pub(crate) fn can_update() -> bool {
    enough(battery(), updates_on_battery())
}

fn enough((percent, supply): (Option<u8>, Option<Supply>), on_battery: bool) -> bool {
    percent.is_some_and(|p| p >= 50) && supply.is_some_and(|s| on_battery || s.external())
}

#[test]
fn an_update_needs_half_a_charge_and_a_cable_only_for_old_startup_scripts() {
    use Supply::{Battery, Charging, Full};
    for (percent, supply, cable, battery) in [
        (Some(50), Some(Charging), true, true),
        (Some(100), Some(Full), true, true),
        (Some(50), Some(Battery), false, true),
        (Some(49), Some(Battery), false, false),
        (Some(49), Some(Charging), false, false),
        (Some(80), None, false, false),
        (None, Some(Charging), false, false),
    ] {
        assert_eq!(enough((percent, supply), false), cable);
        assert_eq!(enough((percent, supply), true), battery);
    }
}

pub(crate) fn space(dir: &Path) -> Option<(u64, u64)> {
    let stat = rustix::fs::statvfs(dir).ok()?;
    Some((
        stat.f_bavail.saturating_mul(stat.f_frsize) / 1024,
        stat.f_favail,
    ))
}

pub(crate) fn report(dir: &Path) -> Value {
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

/// What the overview shows of the debug log. Only a program on the device
/// has a journal directory; previews show the switch unavailable.
#[derive(Default)]
pub(crate) struct Journal {
    pub(crate) on: bool,
    pub(crate) size: u64,
    checked: Option<std::time::Instant>,
}

impl Journal {
    pub(crate) fn refresh(&mut self) {
        if let Some(dir) = air_journal::dir() {
            self.on = air_journal::enabled(dir);
            self.size = air_journal::size(dir);
        }
        self.checked = Some(std::time::Instant::now());
    }

    /// The size grows while the log is on.
    pub(crate) fn poll(&mut self, now: std::time::Instant) {
        if self
            .checked
            .is_none_or(|t| now.duration_since(t) >= std::time::Duration::from_secs(2))
        {
            self.refresh();
        }
    }

    pub(crate) fn toggle(&mut self) -> bool {
        let Some(dir) = air_journal::dir() else {
            return false;
        };
        let _ = air_journal::set_enabled(dir, !self.on);
        self.refresh();
        true
    }

    pub(crate) fn clear(&mut self) -> bool {
        let Some(dir) = air_journal::dir() else {
            return false;
        };
        let _ = air_journal::clear(dir);
        self.refresh();
        true
    }
}

/// Read only the allowlisted product information needed by the display.
pub(crate) fn product_info() -> (String, &'static str) {
    let co2 = fs::read_to_string("/data/etc/setting.ini")
        .ok()
        .and_then(|ini| device_paths::vendor::Co2::from_settings(&ini))
        .map_or("—", device_paths::vendor::Co2::name);
    let system = fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .and_then(|release| kernel_version(&release).map(|version| format!("Linux {version}")))
        .unwrap_or_else(|| "Linux".to_owned());
    (system, co2)
}

fn kernel_version(release: &str) -> Option<&str> {
    let version = release.trim().split(['-', '+']).next()?;
    let mut fields = version.split('.');
    ((2..=3).contains(&fields.clone().count())
        && fields.all(|s| (1..=4).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())))
    .then_some(version)
}

#[cfg(test)]
mod product_tests {
    use super::*;

    #[test]
    fn only_a_short_numeric_release_reaches_the_screen() {
        assert_eq!(
            kernel_version("3.10.104-board-test+local\n"),
            Some("3.10.104")
        );
        assert_eq!(kernel_version("6.8+custom"), Some("6.8"));
        for malformed in [
            "",
            "3",
            "3..1",
            "3.10.12345",
            "3.10.1.2",
            "3.10.1 host",
            "Linux 3.10.104",
            "3.10\nsecret",
        ] {
            assert_eq!(kernel_version(malformed), None);
        }
    }
}
