//! One supervised, time-limited battery interval. This never changes the
//! charging policy, system suspend settings, or the user's PM preference.
use super::Result;
use rustix::fs::{open, Mode, OFlags};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
    time::Duration,
};

const LIMIT: Duration = Duration::from_secs(600);
const RESERVE: u8 = 30;
const PROFILE: &str = device_paths::DISPLAY;

fn absent(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    }
}

fn regular(path: &Path, max: u64) -> Result<Vec<u8>> {
    let file = File::from(open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )?);
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > max {
        return Err("invalid battery trial file".into());
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() {
        return Err("battery trial file changed".into());
    }
    Ok(bytes)
}

fn profile(path: &Path) -> Result<()> {
    // The full UI profile belongs to air-display. Only these two fields
    // authorize a trial; a missing file is the original PM-off default.
    #[derive(serde::Deserialize)]
    struct Display {
        version: u8,
        #[serde(default)]
        pm25_enabled: bool,
    }
    if !fs::symlink_metadata(path.parent().ok_or("missing profile directory")?)?.is_dir() {
        return Err("unexpected profile directory".into());
    }
    if absent(path)? {
        return Ok(());
    }
    let bytes = regular(path, 16_384)?;
    if bytes.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{') {
        return Err("invalid display profile".into());
    }
    let prefs: Display = serde_json::from_slice(&bytes)?;
    if prefs.version != 1 || prefs.pm25_enabled {
        return Err("battery trial requires display profile v1 with PM2.5 off".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    external: bool,
    capacity: u8,
}

fn sample(sys: &Path) -> Result<Sample> {
    let battery = sys.join("class/power_supply/battery");
    let field = |key| fs::read_to_string(battery.join(key));
    let external = match field("status")?.trim() {
        "Charging" | "Full" => true,
        "Discharging" => false,
        _ => return Err("unknown battery status".into()),
    };
    let capacity = field("capacity")?.trim().parse::<u8>()?;
    if field("health")?.trim() != "Good" || field("present")?.trim() != "1" {
        return Err("battery missing or not healthy".into());
    }
    if fs::read_to_string(sys.join("power/autosleep"))?.trim() != "off" {
        return Err("battery trial requires autosleep off".into());
    }
    if !(RESERVE..=100).contains(&capacity) || (!external && capacity == RESERVE) {
        return Err(format!("invalid or low battery capacity: {capacity}").into());
    }
    Ok(Sample { external, capacity })
}

fn preflight(sys: &Path, display: &Path) -> Result<()> {
    profile(display)?;
    let s = sample(sys)?;
    if !s.external || s.capacity <= RESERVE {
        return Err("start battery trial on external power above 30%".into());
    }
    println!(
        "battery preflight=ok capacity={} limit_s={}",
        s.capacity,
        LIMIT.as_secs()
    );
    Ok(())
}

/// Read-only check before suspending the factory launcher, repeated by the worker.
pub fn battery_preflight() -> Result<()> {
    preflight(Path::new("/sys"), Path::new(PROFILE))
}

fn guard(dir: &Path, dev: bool, pm_guard: bool) -> Result<()> {
    if !dev
        || pm_guard
        || !absent(&dir.join("pm25.ready"))?
        || !absent(&dir.join("pm25.dirty"))?
        || !absent(&dir.join("pm25.failed"))?
        || !fs::symlink_metadata(dir.join("armed"))?.is_file()
        || regular(&dir.join("battery.ready"), 4)? != b"600\n"
    {
        return Err("battery trial requires an armed dev handoff without PM2.5".into());
    }
    Ok(())
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Waiting,
    Discharging(Duration),
    Returned,
}

#[derive(Default)]
pub(super) struct Trial {
    phase: Phase,
    next_save: Duration,
    cycles: u32,
    valid: [u32; 4],
    save: bool,
}

impl Trial {
    pub(super) fn configure(dev: bool) -> Result<Option<Self>> {
        let Some(flag) = std::env::var_os("LOCAL_AIR_BATTERY_TRIAL") else {
            return Ok(None);
        };
        if flag != "1" {
            return Err("invalid battery trial flag".into());
        }
        guard(
            Path::new("."),
            dev,
            std::env::var_os("LOCAL_AIR_PM25_GUARD").is_some(),
        )?;
        battery_preflight()?;
        Ok(Some(Self::default()))
    }

    pub(super) fn name(&self) -> &'static str {
        match self.phase {
            Phase::Waiting => "waiting",
            Phase::Discharging(_) => "discharging",
            Phase::Returned => "returned",
        }
    }

    pub(super) fn deadline(&self) -> Option<Duration> {
        match self.phase {
            Phase::Discharging(start) => Some(start + LIMIT),
            _ => None,
        }
    }

    /// True asks for a clean stop. All errors also require a checkpoint.
    pub(super) fn poll(&mut self, now: Duration) -> Result<bool> {
        if self.phase == Phase::Returned {
            external_only()?;
            return Ok(false);
        }
        guard(Path::new("."), true, false)?;
        profile(Path::new(PROFILE))?;
        self.advance(now, sample(Path::new("/sys"))?)
    }

    fn advance(&mut self, now: Duration, s: Sample) -> Result<bool> {
        match (self.phase, s.external) {
            (Phase::Waiting, true) => (),
            (Phase::Waiting, false) => {
                self.phase = Phase::Discharging(now);
                self.next_save = now;
            }
            (Phase::Discharging(start), external) => {
                let elapsed = now.checked_sub(start).ok_or("backward battery timer")?;
                if external {
                    self.phase = Phase::Returned;
                    self.save = true;
                } else if elapsed >= LIMIT {
                    println!(
                        "battery deadline elapsed_s={} capacity={} cycles={} valid={:?}",
                        elapsed.as_secs(),
                        s.capacity,
                        self.cycles,
                        self.valid
                    );
                    return Ok(true);
                }
            }
            (Phase::Returned, false) => return Err("battery trial already consumed".into()),
            (Phase::Returned, true) => (),
        }
        if matches!(self.phase, Phase::Discharging(_)) && now >= self.next_save {
            self.save = true;
            self.next_save = now + Duration::from_secs(60);
        }
        if self.save {
            println!(
                "battery phase={} station_s={} capacity={} cycles={} valid={:?}",
                self.name(),
                now.as_secs(),
                s.capacity,
                self.cycles,
                self.valid
            );
        }
        Ok(false)
    }

    pub(super) fn cycle(
        &mut self,
        values: crate::history::archive::Values,
        failures: [u8; 3],
    ) -> Result<bool> {
        if matches!(self.phase, Phase::Discharging(_)) {
            self.cycles += 1;
            for (counter, value) in self.valid.iter_mut().zip(values) {
                *counter += u32::from(value.is_some());
            }
        }
        if self.phase != Phase::Returned && failures.into_iter().any(|n| n >= 6) {
            return Err("battery trial stopped after six consecutive sensor failures".into());
        }
        Ok(std::mem::take(&mut self.save))
    }
}

pub(super) fn external_only() -> Result<()> {
    match super::text("/sys/class/power_supply/battery/status")?.as_str() {
        "Full" | "Charging" => Ok(()),
        _ => Err("external power lost".into()),
    }
}

#[cfg(test)]
mod tests;
