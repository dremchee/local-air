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
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn fixture(name: &str, check: impl FnOnce(&Path)) {
        let root = std::env::temp_dir().join(format!("air-battery-{}-{name}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let bat = root.join("class/power_supply/battery");
        fs::create_dir_all(&bat).unwrap();
        fs::create_dir(root.join("power")).unwrap();
        fs::write(root.join("power/autosleep"), "off\n").unwrap();
        for (key, value) in [
            ("status", "Charging"),
            ("health", "Good"),
            ("present", "1"),
            ("capacity", "95"),
        ] {
            fs::write(bat.join(key), format!("{value}\n")).unwrap();
        }
        check(&root);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn preflight_checks_battery_and_fails_closed_on_missing_state() {
        fixture("status", |root| {
            let display = root.join("display.json");
            let bat = root.join("class/power_supply/battery");
            preflight(root, &display).unwrap();
            for (key, bad) in [
                ("capacity", "30"),
                ("capacity", "0"),
                ("capacity", "101"),
                ("capacity", "-1"),
                ("capacity", "abc"),
                ("health", "Overheat"),
                ("status", "Unknown"),
                ("status", "Not charging"),
                ("status", "Discharging"),
                ("present", "0"),
            ] {
                let p = bat.join(key);
                let old = fs::read(&p).unwrap();
                fs::write(&p, bad).unwrap();
                assert!(preflight(root, &display).is_err(), "{key}={bad}");
                fs::write(p, old).unwrap();
            }
            fs::write(bat.join("status"), "Full").unwrap();
            fs::write(bat.join("capacity"), "31").unwrap();
            preflight(root, &display).unwrap();
            fs::write(bat.join("status"), "Discharging").unwrap();
            assert!(!sample(root).unwrap().external);
            fs::write(bat.join("capacity"), "30").unwrap();
            assert!(sample(root).is_err());
            fs::write(bat.join("capacity"), "70").unwrap();
            fs::write(root.join("power/autosleep"), "mem").unwrap();
            assert!(sample(root).is_err());
            fs::write(root.join("power/autosleep"), "off").unwrap();
            fs::remove_file(bat.join("health")).unwrap();
            assert!(sample(root).is_err());
        });
    }

    #[test]
    fn display_profile_rejects_enabled_corrupt_or_redirected_preferences() {
        fixture("profile", |root| {
            let path = root.join("display.json");
            preflight(root, &path).unwrap();
            for good in [
                r#"{"version":1}"#,
                r#"{"version":1,"pm25_enabled":false,"percent":true}"#,
            ] {
                fs::write(&path, good).unwrap();
                preflight(root, &path).unwrap();
            }
            for bad in [
                "",
                "[1,false]",
                "{",
                "{}",
                r#"{"version":2}"#,
                r#"{"version":1,"pm25_enabled":true}"#,
                r#"{"version":1,"pm25_enabled":null}"#,
                r#"{"version":1,"pm25_enabled":"false"}"#,
                r#"{"version":1,"pm25_enabled":false,"pm25_enabled":true}"#,
            ] {
                fs::write(&path, bad).unwrap();
                assert!(preflight(root, &path).is_err(), "{bad}");
            }
            fs::remove_file(&path).unwrap();
            let target = root.join("target");
            symlink(&target, &path).unwrap();
            assert!(preflight(root, &path).is_err());
            fs::write(target, r#"{"version":1}"#).unwrap();
            assert!(preflight(root, &path).is_err());
        });
    }

    #[test]
    fn dev_only_exact_ticket_and_no_pm_lease() {
        fixture("guard", |root| {
            let ticket = root.join("battery.ready");
            fs::write(root.join("armed"), "").unwrap();
            assert!(guard(root, true, false).is_err());
            for bad in ["", "600", "0600", "601\n"] {
                fs::write(&ticket, bad).unwrap();
                assert!(guard(root, true, false).is_err());
            }
            fs::write(&ticket, "600\n").unwrap();
            guard(root, true, false).unwrap();
            assert!(guard(root, false, false).is_err());
            assert!(guard(root, true, true).is_err());
            for marker in ["pm25.ready", "pm25.dirty", "pm25.failed"] {
                fs::write(root.join(marker), "").unwrap();
                assert!(guard(root, true, false).is_err());
                fs::remove_file(root.join(marker)).unwrap();
            }
            fs::remove_file(root.join("armed")).unwrap();
            assert!(guard(root, true, false).is_err());
        });
    }

    const WALL: Sample = Sample {
        external: true,
        capacity: 95,
    };
    const BATTERY: Sample = Sample {
        external: false,
        capacity: 93,
    };
    const VALID: crate::history::archive::Values = [Some(600.), Some(21.), Some(30.), None];

    #[test]
    fn one_interval_from_first_discharge_not_from_worker_start() {
        let mut t = Trial::default();
        let sec = Duration::from_secs;
        assert!(!t.advance(sec(1200), WALL).unwrap());
        assert_eq!(t.deadline(), None);
        assert!(!t.advance(sec(1500), BATTERY).unwrap());
        assert!(t.cycle(VALID, [0; 3]).unwrap());
        assert_eq!(t.deadline(), Some(sec(2100)));
        assert!(!t.advance(sec(1559), BATTERY).unwrap());
        assert!(!t.cycle(VALID, [0; 3]).unwrap());
        assert!(!t.advance(sec(1560), BATTERY).unwrap());
        assert!(t.cycle(VALID, [0; 3]).unwrap());
        assert!(!t.advance(sec(2099), BATTERY).unwrap());
        assert!(t.advance(sec(2100), BATTERY).unwrap());
        assert_eq!(t.valid, [3, 3, 3, 0]);
    }

    #[test]
    fn reconnection_checkpoints_then_reverts_to_external_only() {
        let mut t = Trial::default();
        let sec = Duration::from_secs;
        t.advance(sec(0), BATTERY).unwrap();
        t.cycle(VALID, [0; 3]).unwrap();
        assert!(!t.advance(sec(22), WALL).unwrap());
        assert!(t.cycle(VALID, [0; 3]).unwrap());
        assert_eq!(t.deadline(), None);
        assert!(!t.advance(sec(2500), WALL).unwrap());
        assert!(!t.cycle(VALID, [0; 3]).unwrap());
        assert_eq!(t.cycles, 1);
        assert!(t.advance(sec(2501), BATTERY).is_err());
    }

    #[test]
    fn aborts_on_failed_sensor_or_invalid_timer() {
        let mut t = Trial::default();
        t.advance(Duration::from_secs(3), BATTERY).unwrap();
        assert!(t.advance(Duration::from_secs(2), BATTERY).is_err());
        for failures in [[6, 0, 0], [0, 6, 0], [0, 0, 6]] {
            assert!(t.cycle([None; 4], failures).is_err());
        }
    }
}
