//! CGS1 board startup. Fixed sysfs nodes, no PM reset, calibration or network.
use super::{
    clock::{Boot, Clock},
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
const SENSOR: &str = "/sys/devices/pwm-sensor.27/enable";
const CO2: &str = "/sys/devices/pwm-co2.29/enable";
const PROFILE: &str = "CGS1-S8-SHT3x-SGPC10";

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

fn board() -> Result<()> {
    for (sensor, name) in [("3-0044", "sht3x_sensor"), (VOC, "voc_sgpc10")] {
        if fs::read_to_string(Path::new(BUS).join(sensor).join("name"))?.trim() != name {
            return Err("unexpected I2C device".into());
        }
    }
    for node in [SENSOR, CO2] {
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
    board()?;
    let ini = fs::read_to_string("/data/etc/setting.ini")?;
    if !ini.lines().any(|l| l == "co2_type=2") || !ini.lines().any(|l| l == "pm25_enabled=false") {
        return Err("expected S8 with PM2.5 disabled".into());
    }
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
    match db.get("profile")?.as_deref() {
        Some(PROFILE) => return Ok(()),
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
    db.put("profile", PROFILE)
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
) -> Result<Option<(HeatSeed, TvocStart, Clock)>> {
    if db.get("profile")?.as_deref() != Some(PROFILE) {
        return Err("station not provisioned".into());
    }
    // A cold boot can precede I2C probing and RTC sync. Never touch another
    // owner's UART while waiting, and fail closed on a board mismatch.
    let mut remaining = if owner.is_some() { 0 } else { 30 };
    let clock = loop {
        if stopped()? {
            return Ok(None);
        }
        if board().is_ok() && Path::new("/dev/ttyS0").exists() {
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
    probe::available(owner)?;
    let warm = initialize(
        Path::new(SENSOR),
        Path::new(CO2),
        Path::new(BUS),
        seed.baseline,
    )?;
    if stopped()? {
        return Ok(None);
    }
    Ok(Some((seed.heat, warm, clock)))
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
    co2: &Path,
    bus: &Path,
    baseline: Option<(Baseline, Duration)>,
) -> Result<TvocStart> {
    command(sensor, "1")?;
    thread::sleep(Duration::from_millis(100));
    command(co2, "1")?;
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
    probe::available(None)?;
    board()?;
    let db = if_installed()?.ok_or("run --setup-station first")?;
    if db.get("profile")?.as_deref() != Some(PROFILE) {
        return Err("station not provisioned".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: u64 = 1_797_336_000;

    #[test]
    fn setup_resumes_before_profile_commit_and_leaves_running_station_untouched() {
        crate::supervisor::shutdown::fixture("setup-resume", |_, dir| {
            let path = dir.join("history.sqlite3");
            let ini = format!("[tvoc]\nrestore_timestamp={NOW}\nbaseline=ab62ff09");
            fs::write(&path, []).unwrap();
            // Power loss after file creation, then again after importing one seed.
            let db = Archive::open(&path).unwrap();
            db.put("heat", "previous seed").unwrap();
            drop(db);
            let mut db = Archive::open(&path).unwrap();
            assert_eq!(db.get("profile").unwrap(), None);
            provision(&db, &ini, NOW, || panic!("seed already imported")).unwrap();
            assert_eq!(db.get("profile").unwrap().as_deref(), Some(PROFILE));
            assert_eq!(db.get("heat").unwrap().as_deref(), Some("previous seed"));
            let value = db.get("baseline").unwrap().unwrap();
            assert_eq!(
                serde_json::from_str::<Baseline>(&value).unwrap().value,
                "ab62ff09"
            );
            db.accept(NOW * 1000, [Some(630.), None, None, None])
                .unwrap();
            db.checkpoint().unwrap();
            // A missing seed on a provisioned station must stay missing.
            db.connection()
                .execute("DELETE FROM state WHERE key='baseline'", [])
                .unwrap();
            drop(db);
            let bytes = fs::read(&path).unwrap();
            let db = Archive::open(&path).unwrap();
            provision(&db, &ini, NOW, || panic!("already provisioned")).unwrap();
            assert!(db.has_history());
            drop(db);
            assert_eq!(fs::read(&path).unwrap(), bytes);
        });
    }

    #[test]
    fn setup_rejects_another_profile_or_unclaimed_measurements() {
        crate::supervisor::shutdown::fixture("setup-conflict", |_, dir| {
            let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            db.accept(NOW * 1000, [Some(650.), None, None, None])
                .unwrap();
            db.checkpoint().unwrap();
            assert!(provision(&db, "", NOW, || None).is_err());
            assert_eq!(db.get("profile").unwrap(), None);
            db.put("profile", "another board").unwrap();
            assert!(provision(&db, "", NOW, || None).is_err());
            assert_eq!(db.get("profile").unwrap().as_deref(), Some("another board"));
        });
    }

    fn baseline(value: &str, age: u64) -> Baseline {
        Baseline {
            saved_s: NOW - age,
            value: value.to_owned(),
        }
    }

    #[test]
    fn heat_restoration_checks_sample_age_and_range() {
        let saved = |basic| {
            serde_json::to_string(&(
                NOW,
                trh::Heat {
                    basic,
                    ..Default::default()
                },
            ))
            .unwrap()
        };
        let data = saved(1.25);
        assert_eq!(
            restored_heat(Some(&data), NOW + 1799).0.unwrap().1.basic,
            1.25
        );
        assert!(restored_heat(Some(&data), NOW + 1800).0.is_none());
        assert!(restored_heat(Some(&data), NOW - 1).0.is_none());
        assert!(restored_heat(Some(&saved(99999.)), NOW).0.is_none());
        assert!(restored_heat(Some("bad data"), NOW).0.is_none());
    }

    #[test]
    fn first_sample_rechecks_age_and_primes_the_filter_once_per_elapsed_second() {
        let heat = trh::Heat {
            basic: 0.9,
            brightness: 0.42,
            cpu_load: 0.07,
            ..Default::default()
        };
        let saved = serde_json::to_string(&(NOW, heat)).unwrap();
        let raw = trh::decode("24755,28985").unwrap();
        let panel = trh::DeviceState {
            screen_on: false,
            brightness: 0,
            cpu_load: 0,
            charging: false,
            current_ma: 4190,
            wifi: false,
        };
        for time in [None, Some((NOW - 1) * 1000), Some((NOW + 1800) * 1000)] {
            let mut seed = restored_heat(Some(&saved), NOW);
            assert!(seed.take_filter(time, raw, panel).is_none());
            assert!(seed.take_filter(Some(NOW * 1000), raw, panel).is_none());
        }
        for seconds in [0, 1, 19, 20, 61, 1799] {
            let mut seed = restored_heat(Some(&saved), NOW);
            let ms = Some((NOW + seconds) * 1000 + 999);
            let (mut resumed, age) = seed.take_filter(ms, raw, panel).unwrap();
            assert_eq!(age, seconds);
            assert!(seed.take_filter(ms, raw, panel).is_none());
            let mut reference = trh::Filter::new(heat);
            for _ in 0..seconds {
                reference.update(raw, panel);
            }
            if seconds > 0 {
                assert!(resumed.heat().brightness < heat.brightness);
                assert!(resumed.heat().cpu_load < heat.cpu_load);
            }
            // A change in the next sample exposes an incorrect moving window
            // even if the final heat components alone appear identical.
            for sample in [raw, trh::decode("27755,32000").unwrap()] {
                assert_eq!(
                    resumed.update(sample, panel),
                    reference.update(sample, panel)
                );
            }
        }
    }

    #[test]
    fn stale_future_and_corrupt_baselines_are_rejected() {
        assert!(baseline("ab62ff09", 604799).valid(NOW));
        assert!(!baseline("ab62ff09", 604800).valid(NOW));
        assert!(!baseline("ab62ff09", 0).valid(NOW - 1));
        for text in [
            "00000000",
            "FFFFFFFF",
            "ab62ff0",
            "0x11223344",
            "1234Z678",
            "abcd\n123",
        ] {
            assert!(!baseline(text, 10).valid(NOW));
        }
    }

    #[test]
    fn only_autonomous_boot_can_start_without_a_date_and_skips_both_seeds() {
        crate::supervisor::shutdown::fixture("rtc-start", |_, dir| {
            let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            let at = NOW * 1000;
            db.accept(at, [Some(630.), None, None, None]).unwrap();
            db.put(
                "baseline",
                &serde_json::to_string(&baseline("ab62ff09", 10)).unwrap(),
            )
            .unwrap();
            db.put(
                "heat",
                &serde_json::to_string(&(
                    NOW,
                    trh::Heat {
                        basic: 1.25,
                        ..Default::default()
                    },
                ))
                .unwrap(),
            )
            .unwrap();
            let mode = Boot::Appliance { rtc_failed: false };
            for wall in [None, Some(0), Some(at - 1), Some(u64::MAX)] {
                assert!(Clock::start(&db, wall, &Boot::Strict).is_none());
                let clock = Clock::start(&db, wall, &mode).unwrap();
                assert_eq!(clock.confirmed_seconds(), None);
            }
            let mut clock =
                Clock::start(&db, Some(at), &Boot::Appliance { rtc_failed: true }).unwrap();
            for tick in [2000, 4000, 6000] {
                assert_eq!(clock.sample(&db, tick, Some(at + tick)).ms, 0);
            }
            let seed = startup_seed(&db, clock.confirmed_seconds()).unwrap();
            assert!(seed.baseline.is_none());
            assert!(seed.heat.0.is_none());
            let corrected = at + 60000;
            assert_eq!(clock.sample(&db, 8000, Some(corrected)).ms, 0);
            assert!(clock.sample(&db, 10000, Some(corrected + 2000)).trusted);
            for mode in [mode, Boot::Strict] {
                let ordinary = Clock::start(&db, Some(at), &mode).unwrap();
                let seed = startup_seed(&db, ordinary.confirmed_seconds()).unwrap();
                assert_eq!(seed.heat.0.unwrap().1.basic, 1.25);
                assert_eq!(seed.baseline.unwrap().1, Duration::from_secs(10));
            }
        });
    }

    #[test]
    fn startup_uses_only_selected_nodes_and_checks_readback() {
        let dir = std::env::temp_dir().join(format!("init-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let bus = dir.join(VOC);
        fs::create_dir(&bus).unwrap();
        let shared = dir.join("shared");
        let co2 = dir.join("co2");
        let iaq = bus.join("iaq_init");
        let value = bus.join("iaq_baseline");
        for path in [&shared, &co2, &iaq, &value] {
            fs::write(path, "").unwrap();
        }
        assert_eq!(
            initialize(&shared, &co2, &dir, None).unwrap(),
            TvocStart::Initialize
        );
        assert!(fs::read(&value).unwrap().is_empty());
        for path in [&shared, &co2, &iaq] {
            assert_eq!(fs::read(path).unwrap(), b"1\n");
        }
        assert_eq!(
            initialize(
                &shared,
                &co2,
                &dir,
                Some((baseline("1234abcd", 10), Duration::from_secs(10)))
            )
            .unwrap(),
            TvocStart::Prepare(Duration::from_secs(720))
        );
        assert_eq!(fs::read(&value).unwrap(), b"1234abcd\n");
        // Simulate a driver returning more bytes than the expected value.
        fs::write(&value, "unexpected-response").unwrap();
        assert_eq!(
            initialize(
                &shared,
                &co2,
                &dir,
                Some((baseline("1234abcd", 10), Duration::from_secs(10)))
            )
            .unwrap(),
            TvocStart::Initialize
        );
        for path in [&shared, &co2, &iaq, &value] {
            fs::remove_file(path).unwrap();
        }
        assert!(initialize(&shared, &co2, &dir, None).is_err());
        fs::remove_dir(bus).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
