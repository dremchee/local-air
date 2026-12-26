//! Linux counters from the CGS1. Never read a command line or environment.
use std::{collections::BTreeMap, fs};

#[derive(Default)]
pub struct Snapshot {
    pub(super) ticks: [Option<Ticks>; 5],
    pub(super) memory: Option<Capacity>,
    pub(super) disk: Option<Capacity>,
    pub(super) tasks: BTreeMap<u32, Task>,
}

#[derive(Clone, Copy)]
pub(crate) struct Capacity {
    pub free: u64,
    pub total: u64,
    pub available: bool,
}

impl Capacity {
    fn new(free: u64, total: u64, available: bool) -> Option<Self> {
        (total > 0 && free <= total).then_some(Self {
            free,
            total,
            available,
        })
    }

    fn memory(text: &str) -> Option<Self> {
        let kb = |name| {
            text.lines().find_map(|line| {
                line.strip_prefix(name)?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
        };
        let available = kb("MemAvailable:");
        Self::new(
            available.or_else(|| kb("MemFree:"))?,
            kb("MemTotal:")?,
            available.is_some(),
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct Ticks {
    pub total: u64,
    idle: u64,
}

impl Ticks {
    fn parse(line: &str) -> Option<Self> {
        // guest and guest_nice are already included in user and nice.
        let mut fields = line.split_whitespace().skip(1);
        let mut n = [0u64; 8];
        for field in &mut n {
            *field = fields.next()?.parse().ok()?;
        }
        Some(Self {
            total: n.into_iter().try_fold(0u64, u64::checked_add)?,
            idle: n[3] + n[4],
        })
    }

    pub fn load(self, prev: Self) -> Option<u8> {
        let total = self.total.checked_sub(prev.total)?;
        let busy = total.checked_sub(self.idle.checked_sub(prev.idle)?)?;
        (total > 0).then(|| (busy as f64 * 100. / total as f64).round() as u8)
    }
}

pub(super) struct Task {
    pub name: String,
    pub start: u64,
    pub ticks: u64,
    pub rss: u64,
}

impl Snapshot {
    fn parse(cpu: &str, memory: &str) -> Self {
        let mut result = Self {
            memory: Capacity::memory(memory),
            ..Self::default()
        };
        for line in cpu.lines().take_while(|line| line.starts_with("cpu")) {
            let index = match line.split_whitespace().next() {
                Some("cpu") => 0,
                Some("cpu0") => 1,
                Some("cpu1") => 2,
                Some("cpu2") => 3,
                Some("cpu3") => 4,
                _ => continue,
            };
            result.ticks[index] = Ticks::parse(line);
        }
        result
    }

    fn task(&mut self, line: &str) -> Option<()> {
        // comm can contain spaces and closing parentheses. The remaining
        // fields start with state (#3). CGS1 uses 4 KiB pages.
        let (pid, rest) = line.split_once(" (")?;
        let (name, rest) = rest.rsplit_once(')')?;
        let mut fields = rest.split_whitespace();
        let user: u64 = fields.nth(11)?.parse().ok()?;
        let ticks = user.checked_add(fields.next()?.parse().ok()?)?;
        let start = fields.nth(6)?.parse().ok()?;
        let rss = fields.nth(1)?.parse::<u64>().ok()?.checked_mul(4)?;
        let name = name.chars().filter(|c| !c.is_control()).take(16).collect();
        self.tasks.insert(
            pid.parse().ok()?,
            Task {
                name,
                start,
                ticks,
                rss,
            },
        );
        Some(())
    }

    pub(crate) fn device(processes: bool) -> Option<Self> {
        let mut result = Self::parse(
            &crate::services::diagnostics::text("/proc/stat"),
            &crate::services::diagnostics::text("/proc/meminfo"),
        );
        if let Ok(stat) = rustix::fs::statvfs("/data") {
            let kb = |n: u64| n.saturating_mul(stat.f_frsize) / 1024;
            result.disk = Capacity::new(kb(stat.f_bavail), kb(stat.f_blocks), false);
        }
        if processes {
            if let Ok(entries) = fs::read_dir("/proc") {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().parse::<u32>().is_ok() {
                        if let Ok(data) = fs::read(entry.path().join("stat")) {
                            result.task(&String::from_utf8_lossy(&data));
                        }
                    }
                }
            }
        }
        Some(result)
    }

    /// The desktop sends this read-only query only to the connected monitor.
    pub fn usb(processes: bool, read: impl FnOnce(&str) -> Option<Vec<u8>>) -> Option<Self> {
        let mut command =
            String::from("cat /proc/stat; echo @@; cat /proc/meminfo; echo @@; df /data; echo @@");
        if processes {
            command.push_str("; cat /proc/[0-9]*/stat 2>/dev/null; true");
        }
        let bytes = read(&command)?;
        let response = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        let mut parts = response.splitn(4, "@@\n");
        let mut result = Self::parse(parts.next()?, parts.next()?);
        result.disk = parts.next()?.lines().last().and_then(|line| {
            let mut fields = line.split_whitespace();
            let total = fields.nth(1)?.parse().ok()?;
            Capacity::new(fields.nth(1)?.parse().ok()?, total, false)
        });
        for line in parts.next()?.lines() {
            result.task(line);
        }
        Some(result)
    }
}
