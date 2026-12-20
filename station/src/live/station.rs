//! CGS1 board startup. Fixed sysfs nodes, no PM reset, calibration or network.
use super::{
    clock::{Boot, Clock},
    co2::{self, Co2},
    direct::{now_ms, BUS},
    probe, text, Result,
};
use crate::{
    history::{
        archive::{Archive, CHANNELS},
        Window,
    },
    lifecycle::{tvoc_start, TvocStart},
    sensors::trh,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
    thread,
    time::Duration,
};

const DIR: &str = device_paths::ROOT;
const FILE: &str = device_paths::HISTORY;
pub(super) const VOC: &str = "3-0058";
pub(super) const SENSOR: &str = "/sys/devices/pwm-sensor.27/enable";
const CO2: &str = "/sys/devices/pwm-co2.29/enable";
fn profile(kind: Co2) -> &'static str {
    match kind {
        Co2::S8 => "CGS1-S8-SHT3x-SGPC10",
        Co2::Scd30 => "CGS1-SCD30-SHT3x-SGPC10",
    }
}

fn persistent() -> Result<Archive> {
    if !fs::read_to_string("/proc/mounts")?
        .lines()
        .any(|l| l.starts_with("/dev/rknand_data /data ext4 rw,"))
    {
        return Err("CGS1 data partition not mounted".into());
    }
    for dir in [
        DIR,
        device_paths::DATA,
        device_paths::CONFIG,
        device_paths::UPDATES,
    ] {
        if !Path::new(dir).try_exists()? {
            fs::DirBuilder::new().mode(0o700).create(dir)?;
        }
        let m = fs::symlink_metadata(dir)?;
        if !m.is_dir() || m.uid() != 0 || m.mode() & 0o077 != 0 {
            return Err("expected private station directory".into());
        }
    }
    Archive::open(Path::new(FILE))
}

pub(super) fn if_installed() -> Result<Option<Archive>> {
    if Path::new(FILE).try_exists()? {
        Ok(Some(persistent()?))
    } else {
        Ok(None)
    }
}

fn board(kind: Co2) -> Result<()> {
    co2::check(kind, &co2::driver())?;
    for (sensor, name) in [("3-0044", "sht3x_sensor"), (VOC, "voc_sgpc10")] {
        if fs::read_to_string(Path::new(BUS).join(sensor).join("name"))?.trim() != name {
            return Err("unexpected I2C device".into());
        }
    }
    for node in [Some(SENSOR), (kind == Co2::S8).then_some(CO2)]
        .into_iter()
        .flatten()
    {
        if !fs::symlink_metadata(node)?.is_file() {
            return Err("missing sensor power control".into());
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Baseline {
    saved_s: u64,
    value: String,
}

fn valid_value(value: &str) -> bool {
    value.len() == 8
        && value.bytes().all(|b| b.is_ascii_hexdigit())
        && !matches!(u32::from_str_radix(value, 16), Err(_) | Ok(0 | u32::MAX))
}

impl Baseline {
    fn valid(&self, now: u64) -> bool {
        valid_value(&self.value)
            && now
                .checked_sub(self.saved_s)
                .is_some_and(|age| age < 604800)
    }
}

/// One-time, local migration. Only a validated TVOC baseline and thermal
/// estimate are copied, never account or network settings.
pub fn setup() -> Result<()> {
    let ini = fs::read_to_string("/data/etc/setting.ini")?;
    board(Co2::from_settings(&ini).ok_or("unsupported CO2 profile")?)?;
    let db = persistent()?;
    provision(&db, &ini, now_ms()? / 1000, || {
        text("/data/etc/temp_fix.ini").ok()
    })?;
    summary()
}

// Commit the profile last. A retry can fill in missing seeds, but must
// never reimport factory values into a station that has already run.
fn provision(
    db: &Archive,
    ini: &str,
    now: u64,
    heat_file: impl FnOnce() -> Option<String>,
) -> Result<()> {
    let expected = profile(Co2::from_settings(ini).ok_or("unsupported CO2 profile")?);
    match db.get("profile")?.as_deref() {
        Some(found) if found == expected => return Ok(()),
        Some(_) => return Err("unexpected station profile".into()),
        None if db.has_history() => return Err("history without station profile".into()),
        None => {}
    }
    if db.get("baseline")?.is_none() {
        let field = |key: &str| {
            ini.lines()
                .skip_while(|s| *s != "[tvoc]")
                .skip(1)
                .take_while(|s| !s.starts_with('['))
                .find_map(|l| l.strip_prefix(key))
        };
        let b = Baseline {
            saved_s: field("restore_timestamp=")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            value: field("baseline=").unwrap_or_default().to_owned(),
        };
        if b.valid(now) {
            db.put("baseline", &serde_json::to_string(&b)?)?;
        }
    }
    if db.get("heat")?.is_none() {
        if let Some(h) = heat_file().and_then(|s| super::heat(&s, now).ok()) {
            db.put("heat", &serde_json::to_string(&h)?)?;
        }
    }
    db.put("profile", expected)
}

pub fn window(which: Window) -> Result<()> {
    let db = Archive::read_only(Path::new(FILE))?;
    let now = now_ms()?;
    if !db.boot_clock_valid(now) {
        return Err("clock unavailable".into());
    }
    println!("{}", db.history(now, which)?);
    Ok(())
}

pub fn summary() -> Result<()> {
    let db = Archive::read_only(Path::new(FILE))?;
    let cx = db.connection();
    let integrity: String = cx.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    if integrity != "ok" {
        return Err("invalid local history".into());
    }
    let count: i64 = cx.query_row("SELECT count(*) FROM quarters", [], |r| r.get(0))?;
    let mut stmt = cx.prepare(
        "SELECT observed_ms,is_quarter,co2,temperature,humidity,tvoc
        FROM readings ORDER BY observed_ms DESC LIMIT 4",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let mut item =
                serde_json::json!({"at_ms":r.get::<_,u64>(0)?,"quarter":r.get::<_,bool>(1)?});
            for (i, name) in CHANNELS.iter().enumerate() {
                item[*name] =
                    serde_json::to_value(r.get::<_, Option<f32>>(i + 2)?).unwrap_or_default();
            }
            Ok(item)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    println!(
        "{}",
        serde_json::json!({"integrity":integrity,"history":FILE,"quarters":count,"latest":rows,"baseline_saved":db.get("baseline")?.is_some()})
    );
    Ok(())
}

pub(super) fn command(path: &Path, value: &str) -> Result<()> {
    let mut fd = fs::OpenOptions::new().write(true).open(path)?;
    fd.write_all(format!("{value}\n").as_bytes())?;
    Ok(())
}

fn driver_baseline(bus: &Path) -> Result<String> {
    let raw = fs::read_to_string(bus.join(VOC).join("iaq_baseline"))?;
    let value = raw.trim();
    Ok(value
        .strip_prefix("0x")
        .unwrap_or(value)
        .to_ascii_lowercase())
}

pub(super) fn acquire_baseline(bus: &Path) -> Result<String> {
    let value = driver_baseline(bus)?;
    if !valid_value(&value) {
        return Err("invalid driver baseline".into());
    }
    Ok(value)
}

pub(super) fn save_baseline(db: &Archive, value: String, at_ms: u64) -> Result<()> {
    if !db.clock_valid(at_ms) {
        return Err("untrusted baseline timestamp".into());
    }
    let b = Baseline {
        saved_s: at_ms / 1000,
        value,
    };
    db.put("baseline", &serde_json::to_string(&b)?)
}

const HEAT_LIFETIME: u64 = 1800;

#[derive(Default)]
pub(super) struct HeatSeed(Option<(u64, trh::Heat)>);

impl HeatSeed {
    /// Consume the seed only on the first successful SHT3x read. Recheck
    /// the age there: board initialization and failed reads may take time.
    pub(super) fn take_filter(
        &mut self,
        now_ms: Option<u64>,
        sample: trh::Sample,
        device: trh::DeviceState,
    ) -> Option<(trh::Filter, u64)> {
        let (saved_s, heat) = self.0.take()?;
        let elapsed = (now_ms? / 1000).checked_sub(saved_s)?;
        if elapsed >= HEAT_LIFETIME {
            return None;
        }
        let mut filter = trh::Filter::new(heat);
        filter.prime(elapsed, sample, device);
        Some((filter, elapsed))
    }
}

pub(super) fn restored_heat(saved: Option<&str>, now: u64) -> HeatSeed {
    HeatSeed(
        saved
            .and_then(|s| serde_json::from_str::<(u64, trh::Heat)>(s).ok())
            .filter(|(t, h)| {
                now.checked_sub(*t).is_some_and(|age| age < HEAT_LIFETIME)
                    && [
                        h.basic,
                        h.wifi,
                        h.brightness,
                        h.cpu_load,
                        h.battery,
                        h.charging,
                        h.warm_start,
                        h.warm_target,
                    ]
                    .iter()
                    .all(|v| (-10.0..=10.0).contains(v))
            }),
    )
}

pub(super) fn startup(
    db: &Archive,
    owner: Option<probe::Handoff>,
    mode: Boot,
    stopped: impl Fn() -> std::io::Result<bool>,
) -> Result<Option<(HeatSeed, TvocStart, Clock, Co2)>> {
    let kind = co2::configured()?;
    if db.get("profile")?.as_deref() != Some(profile(kind)) {
        return Err("station not provisioned".into());
    }
    // A cold boot can precede I2C probing and RTC sync. Never touch another
    // owner's UART while waiting, and fail closed on a board mismatch.
    let mut remaining = if owner.is_some() { 0 } else { 30 };
    let clock = loop {
        if stopped()? {
            return Ok(None);
        }
        if board(kind).is_ok() && (kind == Co2::Scd30 || Path::new("/dev/ttyS0").exists()) {
            if let Some(clock) = Clock::start(db, now_ms().ok(), &mode) {
                break clock;
            }
        }
        if remaining == 0 {
            return Err("CGS1 hardware or RTC not ready".into());
        }
        remaining -= 1;
        thread::sleep(Duration::from_secs(1));
    };
    let seed = startup_seed(db, clock.confirmed_seconds())?;
    co2::available(kind, owner)?;
    let warm = initialize(
        Path::new(SENSOR),
        kind,
        Path::new(CO2),
        Path::new(BUS),
        seed.baseline,
    )?;
    if stopped()? {
        return Ok(None);
    }
    Ok(Some((seed.heat, warm, clock, kind)))
}

#[derive(Default)]
struct StartupSeed {
    heat: HeatSeed,
    baseline: Option<(Baseline, Duration)>,
}

fn startup_seed(db: &Archive, now: Option<u64>) -> Result<StartupSeed> {
    let Some(now) = now else {
        return Ok(StartupSeed::default());
    };
    let heat = restored_heat(db.get("heat")?.as_deref(), now);
    let baseline = db
        .get("baseline")?
        .and_then(|s| serde_json::from_str::<Baseline>(&s).ok())
        .filter(|b| b.valid(now));
    Ok(StartupSeed {
        heat,
        baseline: baseline.map(|b| {
            let age = Duration::from_secs(now - b.saved_s);
            (b, age)
        }),
    })
}

fn initialize(
    sensor: &Path,
    kind: Co2,
    co2_power: &Path,
    bus: &Path,
    baseline: Option<(Baseline, Duration)>,
) -> Result<TvocStart> {
    command(sensor, "1")?;
    thread::sleep(Duration::from_millis(100));
    match kind {
        Co2::S8 => command(co2_power, "1")?,
        Co2::Scd30 => co2::Scd30::start(&bus.join("3-0061"))?,
    }
    thread::sleep(Duration::from_millis(100));
    command(&bus.join(VOC).join("iaq_init"), "1")?;
    thread::sleep(Duration::from_millis(100));
    if let Some((b, age)) = baseline {
        let accepted = command(&bus.join(VOC).join("iaq_baseline"), &b.value).is_ok()
            && driver_baseline(bus).is_ok_and(|s| s.eq_ignore_ascii_case(&b.value));
        return Ok(tvoc_start(Some(age), accepted, Duration::from_secs(720)));
    }
    Ok(TvocStart::Initialize)
}

pub fn standalone_ready() -> Result<()> {
    let kind = co2::configured()?;
    co2::available(kind, None)?;
    board(kind)?;
    let db = if_installed()?.ok_or("run --setup-station first")?;
    if db.get("profile")?.as_deref() != Some(profile(kind)) {
        return Err("station not provisioned".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
