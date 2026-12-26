//! What a monitor on USB says about itself: its system, the add-on on it and
//! the end of its journals. All of it is only read.
use crate::{log::Entry, package, usb};
use std::{
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const PERIOD: Duration = Duration::from_secs(5);
/// Lines of each journal.
const LINES: usize = 40;

#[derive(Default, Hash)]
pub struct Monitor {
    /// The first question to it is over.
    pub asked: bool,
    /// A name and a value for each fact.
    pub facts: Vec<(&'static str, String)>,
    /// The folder of each add-on on it, with its name and version.
    pub addons: Vec<(String, String)>,
    pub battery: Option<u8>,
    /// The state of the battery driver, as the panel reads it.
    pub supply: String,
    /// Its `display.json`: units, language, location and the rest.
    pub settings: String,
    pub log: Vec<Entry>,
}

impl Monitor {
    /// It is on USB and told about itself.
    pub fn answers(&self) -> bool {
        !self.facts.is_empty()
    }

    /// Why there is nothing to show.
    pub fn silence(&self) -> &'static str {
        match self.asked {
            true => "Searching for monitor…",
            false => "Connecting…",
        }
    }

    pub fn address(&self) -> Option<&str> {
        let mut facts = self.facts.iter();
        facts.find_map(|(name, value)| (*name == "Address").then_some(value.as_str()))
    }
}

#[derive(Default)]
pub struct Watch {
    next: Option<Instant>,
    job: Option<JoinHandle<Option<Monitor>>>,
    pub monitor: Monitor,
    /// The settings the display already has.
    applied: String,
}

impl Watch {
    /// Call often. True when something new arrived.
    pub fn poll(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if self.job.as_ref().is_some_and(|job| job.is_finished()) {
            let job = self.job.take().and_then(|job| job.join().ok());
            self.monitor = job.flatten().unwrap_or_default();
            self.monitor.asked = true;
            changed = true;
        }
        if self.job.is_none() && self.next.is_none_or(|next| now >= next) {
            self.next = Some(now + PERIOD);
            self.job = Some(thread::spawn(read));
        }
        changed
    }

    /// The settings of the monitor, when they changed there. What the user
    /// changes in the window stays until then.
    pub fn new_settings(&mut self) -> Option<&str> {
        let settings = &self.monitor.settings;
        if settings.is_empty() || *settings == self.applied {
            return None;
        }
        self.applied.clone_from(settings);
        Some(&self.applied)
    }

    /// Ask again at once, after a change on the monitor.
    pub fn refresh(&mut self) {
        self.next = None;
    }
}

fn read() -> Option<Monitor> {
    let root = device_paths::CONFIG;
    let addons = package::installed_dir();
    let addons = addons.to_string_lossy();
    let script = format!(
        "ifconfig wlan0; echo @@; cat /proc/uptime; echo @@; \
         cat /sys/class/power_supply/battery/capacity; \
         cat /sys/class/power_supply/battery/status; echo @@; \
         cat /proc/meminfo; echo @@; df /data; echo @@; \
         cat {root}/appliance/manifest; echo @@; \
         for d in {addons}/*; do if test -f $d/addon; \
         then echo \"+${{d##*/}}\"; cat $d/addon.json; echo; fi; done; echo @@; \
         cat {root}/display.json; echo @@; \
         tail -n {LINES} {root}/debug/panel.log; \
         tail -n {LINES} {root}/debug/station.log"
    );
    let text = String::from_utf8_lossy(&usb::shell(&script).ok()?).replace("\r\n", "\n");
    parse(&text)
}

fn parse(text: &str) -> Option<Monitor> {
    let parts: Vec<_> = text.split("@@\n").collect();
    let [network, uptime, battery, memory, space, files, addons, settings, log] = parts.as_slice()
    else {
        return None;
    };
    let mut facts = Vec::new();
    let mut fact = |name, value: Option<String>| {
        if let Some(value) = value {
            facts.push((name, value));
        }
    };
    let word = |text: &str, after: &str| {
        let rest = &text[text.find(after)? + after.len()..];
        rest.split_whitespace().next().map(str::to_owned)
    };
    fact("Address", word(network, "inet addr:"));
    let seconds = uptime.split_whitespace().next();
    let seconds = seconds.and_then(|s| s.parse::<f64>().ok());
    fact(
        "Running for",
        seconds.map(|s| {
            let minutes = s as u64 / 60;
            format!("{} h {} min", minutes / 60, minutes % 60)
        }),
    );
    let mut battery = battery.lines();
    let level = battery.next().and_then(|v| v.trim().parse::<u8>().ok());
    let supply = battery.next().unwrap_or_default().trim().to_owned();
    fact("Battery", level.map(|level| format!("{level} %")));
    fact("Power", Some(supply.clone()).filter(|s| !s.is_empty()));
    let free = word(memory, "MemAvailable:").or_else(|| {
        // The kernel of the CGS1 is too old to say what is available.
        word(memory, "MemFree:")
    });
    let free = free.and_then(|kb| kb.parse::<u64>().ok());
    fact("Free memory", free.map(|kb| format!("{} MB", kb / 1024)));
    let free = space
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().nth(3)?.parse::<u64>().ok());
    fact("Free storage", free.map(|kb| format!("{} MB", kb / 1024)));
    let build = files.lines().find_map(|line| {
        let hash = line.strip_suffix("air-display")?.trim();
        hash.get(..8).map(str::to_owned)
    });
    fact("Panel build", build);
    let addons = installed(addons);
    if addons.is_empty() {
        fact("Add-ons", Some("None".into()));
    }
    let mut lines: Vec<_> = log.lines().filter_map(entry).collect();
    lines.sort_by(|a, b| a.0.cmp(b.0));
    Some(Monitor {
        asked: true,
        facts,
        addons,
        battery: level,
        supply,
        settings: settings.trim().into(),
        log: lines.into_iter().map(|(_, entry)| entry).collect(),
    })
}

/// The add-ons of the listing: a line with `+` and the folder, then what the
/// manifest in it says.
fn installed(listing: &str) -> Vec<(String, String)> {
    let mut found: Vec<(&str, String)> = Vec::new();
    for line in listing.lines() {
        match line.strip_prefix('+') {
            Some(id) => found.push((id.trim(), String::new())),
            None => {
                if let Some((_, said)) = found.last_mut() {
                    said.push_str(line);
                }
            }
        }
    }
    found
        .into_iter()
        .filter(|(id, _)| package::is_folder(id))
        .map(|(id, said)| {
            let said: Option<serde_json::Value> = serde_json::from_str(&said).ok();
            let named = said.and_then(|d| {
                let name = d["name"].as_str()?;
                let version = d["version"].as_str()?;
                Some(format!("{name} {version}"))
            });
            (id.into(), named.unwrap_or_else(|| id.into()))
        })
        .collect()
}

/// A line of a journal: the time, the program, the module and the message.
fn entry(line: &str) -> Option<(&str, Entry)> {
    let (stamp, rest) = line.split_once(' ')?;
    let (area, message) = rest.split_once(": ")?;
    let time = stamp.get(11..19)?;
    Some((
        stamp,
        Entry {
            time: time.into(),
            area: area.into(),
            message: message.into(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_of_a_monitor_is_read() {
        let text = "  inet addr:192.168.1.5  Mask:x\n@@\n3720.5 1\n@@\n93\nCharging\n\
            @@\nMemTotal: 9 kB\nMemFree: 71680 kB\n@@\nhead\n\
            /dev/x 108674 38571 62464 38% /data\n@@\n\
            0432dd22603dc839  air-display\n@@\n+mine\n{\n \"name\": \"Mine\",\n \
            \"version\": \"0.1.0\"\n}\n+by-hand\n@@\n\
            {\"version\":1}\n@@\n\
            2026-12-22T16:52:30.093Z panel air_wifi: scan: 17 networks\n";
        let monitor = parse(text).unwrap();
        let facts: Vec<_> = monitor.facts.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(
            facts,
            [
                "192.168.1.5",
                "1 h 2 min",
                "93 %",
                "Charging",
                "70 MB",
                "61 MB",
                "0432dd22"
            ]
        );
        assert_eq!(
            monitor.addons,
            [
                ("mine".into(), "Mine 0.1.0".into()),
                ("by-hand".into(), "by-hand".into())
            ]
        );
        assert_eq!(monitor.log[0].area, "panel air_wifi");
        assert_eq!(monitor.log[0].message, "scan: 17 networks");
    }
}
