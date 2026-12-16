//! Local display policy. Sensor collection always runs, even in Off mode.
pub mod auto_light;
mod view;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path, time::Duration};

use air_offsets::profile;
pub use air_offsets::profile::{NEVER, OFF_DELAYS, SAVERS, SAVER_DELAYS};
use std::os::unix::fs::MetadataExt;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Preferences {
    version: u8,
    // Existing v1 profiles predate the first-run guide.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) setup_pending: bool,
    #[serde(default)]
    pub percent: bool,
    /// Persist only the operator's opt-in. TLS and sessions belong to one listener.
    #[serde(default)]
    pub web_enabled: bool,
    #[serde(default)]
    pub(crate) tvoc_warning_dismissed: bool,
    #[serde(default)]
    pub offsets: crate::offset::Offsets,
    #[serde(default)]
    pub pm25_enabled: bool,
    /// Incremented only on a user start, including a fast off/on between UART polls.
    #[serde(default)]
    pub pm25_run: u64,
    #[serde(default)]
    pub units: crate::units::Units,
    #[serde(default)]
    pub clock: crate::datetime::Clock,
    #[serde(default)]
    pub location: crate::location::Selection,
    #[serde(default)]
    pub locale: crate::locale::Locale,
    #[serde(default)]
    pub correction: i64,
    pub automatic: bool,
    pub manual: u16,
    pub saver: u8,
    pub saver_min: u32,
    pub adapter_min: u32,
    pub battery_min: u32,
    pub night: bool,
    pub from: u16,
    pub to: u16,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: 1,
            setup_pending: false,
            percent: false,
            web_enabled: false,
            tvoc_warning_dismissed: false,
            offsets: Default::default(),
            pm25_enabled: false,
            pm25_run: 0,
            units: Default::default(),
            clock: Default::default(),
            location: Default::default(),
            locale: Default::default(),
            correction: 0,
            automatic: true,
            manual: 20,
            saver: 1,
            saver_min: 5,
            adapter_min: NEVER,
            battery_min: 5,
            night: true,
            from: 1380,
            to: 420,
        }
    }
}
impl Preferences {
    pub fn valid(&self) -> bool {
        let display = profile::Display {
            version: self.version,
            automatic: self.automatic,
            manual: self.manual,
            saver: self.saver,
            saver_min: self.saver_min,
            adapter_min: self.adapter_min,
            battery_min: self.battery_min,
            night: self.night,
            from: self.from,
            to: self.to,
            correction: self.correction,
            offsets: self.offsets,
        };
        display.valid() && self.clock.valid() && self.units.valid()
    }
    // Import only display keys when no private profile exists. Never rewrite setting.ini.
    pub fn from_vendor(ini: &str) -> Self {
        let mut p = Self {
            clock: crate::datetime::Clock::from_vendor(ini),
            units: crate::units::Units::from_vendor(ini),
            offsets: crate::offset::from_vendor(ini),
            ..Self::default()
        };
        let mut sensors = false;
        for line in ini.lines().map(str::trim) {
            if line.starts_with('[') {
                sensors = line == "[sensors]";
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let mut next = p;
            macro_rules! parse {
                ($field:ident) => {
                    next.$field = v.trim().parse().unwrap_or(p.$field)
                };
            }
            match k.trim() {
                "tvoc_warning_enabled" if sensors => match v.trim() {
                    "0" | "false" => next.tvoc_warning_dismissed = true,
                    "1" | "true" => next.tvoc_warning_dismissed = false,
                    _ => continue,
                },
                "is_show_battery_precentage" => parse!(percent),
                "auto_brightness" => parse!(automatic),
                "brightness_value" => parse!(manual),
                "screen_saver" => parse!(saver),
                "screen_saver_interval" => parse!(saver_min),
                "screen_off_charging_interval" => parse!(adapter_min),
                "screen_off_discharge_interval" => parse!(battery_min),
                "night_enabled" => parse!(night),
                "night_start_minutes" => parse!(from),
                "night_end_minutes" => parse!(to),
                _ => continue,
            }
            if next.valid() {
                p = next;
            }
        }
        p
    }
    pub fn load(dir: &Path, ini: &str) -> Result<Self> {
        Self::decode(Self::snapshot(dir, false)?.as_deref(), ini, false)
    }

    fn snapshot(dir: &Path, station: bool) -> std::io::Result<Option<Vec<u8>>> {
        let path = dir.join("display.json");
        let result = if station {
            profile::read(&path, fs::symlink_metadata(dir)?.uid())
        } else {
            fs::read(path)
        };
        match result {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn load_station(dir: &Path, ini: &str) -> Result<Self> {
        Self::decode(Self::snapshot(dir, true)?.as_deref(), ini, true)
    }

    /// Keep a damaged profile read-only. Only reuse corrections the history
    /// writer can decode from this same snapshot, never stale vendor offsets.
    pub fn station_start(dir: &Path, ini: &str) -> (Self, bool) {
        let snapshot = Self::snapshot(dir, true);
        if let Ok(data) = &snapshot {
            if let Ok(p) = Self::decode(data.as_deref(), ini, true) {
                return (p, true);
            }
        }
        let mut p = Self::from_vendor(ini);
        p.offsets = profile::offsets(snapshot.ok().flatten().as_deref());
        (p, false)
    }

    fn decode(snapshot: Option<&[u8]>, ini: &str, station: bool) -> Result<Self> {
        let Some(bytes) = snapshot else {
            return Ok(Self {
                setup_pending: station,
                ..Self::from_vendor(ini)
            });
        };
        let fields: serde_json::Value = serde_json::from_slice(bytes)?;
        let mut p: Self = serde_json::from_slice(bytes)?;
        let vendor = Self::from_vendor(ini);
        if fields.get("units").is_none() {
            p.units = vendor.units;
        }
        if fields.get("clock").is_none() {
            p.clock = vendor.clock;
        }
        if fields.get("tvoc_warning_dismissed").is_none() {
            p.tvoc_warning_dismissed = vendor.tvoc_warning_dismissed;
        }
        if fields.get("percent").is_none() {
            p.percent = vendor.percent;
        }
        if !p.valid() {
            return Err("invalid display preferences".into());
        }
        Ok(p)
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        if !self.valid() {
            return Err("invalid display preferences".into());
        }
        let target = dir.join("display.json");
        let (tmp, mut file) = crate::app::profile::temporary(&target)?;
        let mut commit = || -> Result<()> {
            file.write_all(&serde_json::to_vec(self)?)?;
            file.sync_all()?;
            fs::rename(&tmp, &target)?;
            fs::File::open(dir)?.sync_all()?;
            Ok(())
        };
        let result = commit();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
    pub fn at_night(&self, minute: u16) -> bool {
        self.night
            && if self.from <= self.to {
                (self.from..self.to).contains(&minute)
            } else {
                minute >= self.from || minute < self.to
            }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Active,
    Saver,
    Off,
}

#[derive(Default)]
pub struct Screen {
    pub prefs: Preferences,
    pub mode: Mode,
    pub level: u16,
    pub seconds: u32,
    pub unix: i64,
    pub clock_unavailable: bool,
    pub save_error: bool,
    last_input: Duration,
    last_touch: Duration,
    resume_saver: bool,
    night_since: Option<Duration>,
    auto_target: Option<u16>,
    last_step: Duration,
    power_down: Option<Duration>,
    adapter: Option<bool>,
}
const HOLD: Duration = Duration::from_millis(1500);
const LIGHT_STEP: Duration = Duration::from_millis(30);

impl Screen {
    /// Validate the source timestamp, before any user-selected display shift.
    /// The local calendar can cross either boundary when the zone changes.
    pub(crate) fn source_utc(&self) -> Option<i64> {
        if self.clock_unavailable {
            return None;
        }
        self.unix
            .checked_sub(self.prefs.correction)
            .filter(|s| (1_577_836_800..4_102_444_800).contains(s))
    }

    pub fn new(prefs: Preferences, level: u16) -> Self {
        Self {
            prefs,
            level: level.clamp(20, 1000),
            ..Default::default()
        }
    }
    pub fn brightness(&self) -> u16 {
        if self.mode == Mode::Off {
            5
        } else if self.prefs.automatic {
            self.level.clamp(20, 1000)
        } else {
            self.prefs.manual
        }
    }
    pub fn ambient(&mut self, lux: u32) {
        let target = auto_light::target(lux);
        self.auto_target = (self.level.abs_diff(target) >= 10).then_some(target);
    }
    // ScreenRunner grants grace at night entry only after startup or a
    // touchscreen event. Power changes restart normal idle timers separately.
    pub fn touch(&mut self, now: Duration) {
        self.last_touch = now;
        self.activity(now);
    }
    pub fn activity(&mut self, now: Duration) {
        self.last_input = now;
        if self.night_since.is_some() {
            self.night_since = Some(now);
        }
    }
    pub fn wake(&mut self, now: Duration) {
        self.activity(now);
        self.resume_saver = false;
        self.mode = Mode::Active;
    }
    pub fn held(&mut self, now: Duration) -> bool {
        if self
            .power_down
            .is_some_and(|t| now.saturating_sub(t) >= HOLD)
        {
            self.power_down = None;
            true
        } else {
            false
        }
    }
    pub fn power_key(&mut self, down: bool, now: Duration) -> bool {
        if down {
            self.power_down.get_or_insert(now);
            return false;
        }
        if !self
            .power_down
            .take()
            .is_some_and(|t| now.saturating_sub(t) < HOLD)
        {
            return false;
        }
        self.activity(now);
        self.resume_saver = false;
        self.mode = if self.mode == Mode::Off {
            Mode::Active
        } else {
            Mode::Off
        };
        true
    }
    // Called after tick(). Keep monotonic interaction timers separate from
    // wall time. The display correction and time zone use whole seconds.
    pub fn next_deadline(&self, now: Duration, utc: Duration) -> Duration {
        let second = Duration::from_secs(1);
        let minute = second * 60;
        let analog = self.mode == Mode::Saver && self.prefs.saver == 0;
        let seconds = if analog { 1 } else { 60 - self.seconds % 60 };
        let mut due = if self.clock_unavailable {
            now + minute
        } else {
            now + (second * seconds - Duration::from_nanos(utc.subsec_nanos().into()))
        };
        if let Some(down) = self.power_down {
            due = due.min(down + HOLD);
        }
        if self.mode != Mode::Off {
            if self.prefs.automatic && self.auto_target.is_some() {
                due = due.min(self.last_step + LIGHT_STEP);
            }
            if let Some(since) = self.night_since {
                due = due.min(since + minute);
            }
            let off = self.off_minutes();
            let idle = if self.mode == Mode::Active {
                off.min(self.prefs.saver_min)
            } else {
                off
            };
            if idle != NEVER {
                due = due.min(self.last_input + minute * idle);
            }
        }
        due
    }

    fn off_minutes(&self) -> u32 {
        if self.adapter == Some(true) {
            self.prefs.adapter_min
        } else {
            self.prefs.battery_min
        }
    }

    pub fn tick(&mut self, now: Duration, seconds: u32, adapter: bool) -> bool {
        self.tick_with_supply(now, seconds, Some(adapter))
    }

    pub fn tick_with_supply(&mut self, now: Duration, seconds: u32, adapter: Option<bool>) -> bool {
        let old = (self.mode, self.level, self.seconds);
        self.seconds = seconds % 86400;
        // A missing date must neither simulate midnight at boot nor wake
        // a sleeping panel by ending a previously observed night.
        let night = if self.clock_unavailable {
            self.prefs.night && self.night_since.is_some()
        } else {
            self.prefs.at_night((self.seconds / 60) as u16)
        };
        let supply_changed = self.adapter.zip(adapter).is_some_and(|(a, b)| a != b);
        self.adapter = adapter.or(self.adapter);
        if supply_changed {
            self.wake(now);
        } else if self.night_since.is_some() && !night && self.mode == Mode::Off {
            // Resume the page that was under the blank screen. Start a new
            // idle interval so an expired battery timeout cannot blank it again.
            let saver = self.resume_saver;
            self.wake(now);
            if saver {
                self.mode = Mode::Saver;
            }
        }
        let idle = now.saturating_sub(self.last_input);
        let minute = Duration::from_secs(60);
        if !night {
            self.night_since = None;
        } else if self.night_since.is_none() {
            self.night_since = Some(if now.saturating_sub(self.last_touch) >= minute {
                self.last_touch
            } else {
                now
            });
        }
        let off = self.off_minutes();
        if (off != NEVER && idle >= minute * off)
            || self
                .night_since
                .is_some_and(|t| now.saturating_sub(t) >= minute)
        {
            if self.mode != Mode::Off {
                self.resume_saver = self.mode == Mode::Saver;
                self.mode = Mode::Off;
            }
        } else if self.mode == Mode::Active
            && self.prefs.saver_min != NEVER
            && idle >= minute * self.prefs.saver_min
        {
            self.mode = Mode::Saver;
        }
        if !self.prefs.automatic {
            self.level = self.prefs.manual;
            self.auto_target = None;
        } else if self.mode != Mode::Off && now.saturating_sub(self.last_step) >= LIGHT_STEP {
            if let Some(target) = self.auto_target {
                self.level = auto_light::step(self.level, target);
                self.last_step = now;
                if self.level == target {
                    self.auto_target = None;
                }
            }
        }
        self.mode != old.0
            || (self.mode == Mode::Saver && self.prefs.saver == 0 && self.seconds != old.2)
            || (self.mode != Mode::Off && self.seconds / 60 != old.2 / 60)
            || self.level != old.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration as D;
    fn sec(n: u64) -> D {
        D::from_secs(n)
    }
    #[test]
    fn station_rejects_non_private_profile_even_with_valid_json() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("station-private-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("display.json");
        Preferences::default().save(&dir).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        let result = Preferences::load_station(&dir, "");
        fs::remove_dir_all(&dir).unwrap();
        assert!(result.is_err());
    }

    #[test]
    fn cold_start_keeps_display_and_archive_offsets_together_without_overwriting_bad_data() {
        use air_offsets::CO2;
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("station-start-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("display.json");
        let ini = "[sensors]\nvalue_offset_7=37";
        let start = || Preferences::station_start(&dir, ini);
        let (first, writable) = start();
        assert!(first.setup_pending && writable);
        assert_eq!(first.offsets.0[CO2].milli, 37_000);

        let mut saved = Preferences::default();
        saved.offsets.0[CO2].milli = 100_000;
        saved.save(&dir).unwrap();
        assert_eq!(start(), (saved, true));
        let full = serde_json::to_value(saved).unwrap();
        let check = |data: &[u8], milli| {
            fs::write(&file, data).unwrap();
            let (prefs, writable) = start();
            assert!(!writable && !prefs.setup_pending);
            assert_eq!(prefs.offsets.0[CO2].milli, milli);
            assert_eq!(prefs.offsets, profile::offsets(Some(data)));
            assert_eq!(fs::read(&file).unwrap(), data);
        };
        for key in [
            "version",
            "automatic",
            "manual",
            "saver",
            "saver_min",
            "adapter_min",
            "battery_min",
            "night",
            "from",
            "to",
        ] {
            let mut damaged = full.clone();
            damaged.as_object_mut().unwrap().remove(key);
            check(damaged.to_string().as_bytes(), 0);
        }
        for (key, bad) in [
            ("manual", 19),
            ("saver", 3),
            ("saver_min", 8),
            ("adapter_min", 0),
            ("battery_min", 1),
            ("from", 1440),
            ("to", 1441),
        ] {
            let mut damaged = full.clone();
            damaged[key] = bad.into();
            check(damaged.to_string().as_bytes(), 0);
        }
        check(b"{", 0);
        let mut unknown = full;
        unknown["locale"] = "future".into();
        check(unknown.to_string().as_bytes(), 100_000);

        saved.save(&dir).unwrap();
        let alias = dir.join("alias");
        fs::hard_link(&file, &alias).unwrap();
        let inaccessible = || {
            let (prefs, writable) = start();
            assert!(!writable && !prefs.setup_pending);
            assert_eq!(prefs.offsets, Default::default());
        };
        inaccessible();
        fs::remove_file(&file).unwrap();
        symlink(&alias, &file).unwrap();
        inaccessible();
        fs::remove_file(&alias).unwrap();
        inaccessible();
        fs::remove_file(&file).unwrap();
        assert!(std::process::Command::new("mkfifo")
            .args(["-m", "600"])
            .arg(&file)
            .status()
            .unwrap()
            .success());
        inaccessible();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tvoc_percentage_survives_reload_and_a_v1_reader_sees_a_neutral_offset() {
        let mut prefs = Preferences::default();
        prefs.offsets.0[1] = air_offsets::Adjustment {
            milli: -12_500,
            percent: true,
        };
        prefs.offsets.0[2].milli = 20_000;
        let mut json = serde_json::to_value(prefs).unwrap();
        let old: [air_offsets::Adjustment; 5] =
            serde_json::from_value(json["offsets"].clone()).unwrap();
        assert_eq!(old[1], air_offsets::Adjustment::default());
        assert_eq!(old[2], prefs.offsets.0[2]);
        let current: Preferences = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(current, prefs);
        json["offsets"][1]["milli"] = serde_json::json!(500);
        assert!(serde_json::from_value::<Preferences>(json).is_err());
    }

    #[test]
    fn idle_deadline_tracks_wall_clock_precision_and_power_even_while_off() {
        let mut screen = Screen::new(Preferences::default(), 300);
        let now = sec(6);
        let fraction = D::from_millis(750);
        screen.tick(now, 43211, true);
        assert_eq!(
            screen.next_deadline(now, fraction),
            now + D::from_millis(48250)
        );
        screen.mode = Mode::Saver;
        assert_eq!(
            screen.next_deadline(now, fraction),
            now + D::from_millis(48250)
        );
        screen.prefs.saver = 0;
        assert_eq!(
            screen.next_deadline(now, fraction),
            now + D::from_millis(250)
        );
        screen.mode = Mode::Off;
        screen.power_key(true, now);
        assert_eq!(
            screen.next_deadline(now, fraction),
            now + D::from_millis(1500)
        );
        assert!(screen.held(now + D::from_millis(1500)));
        assert!(screen.next_deadline(now, fraction) > now + sec(2));
    }

    #[test]
    fn idle_deadline_stops_at_saver_night_and_brightness_boundaries() {
        let mut screen = Screen::new(
            Preferences {
                saver_min: 1,
                ..Default::default()
            },
            32,
        );
        screen.tick(sec(59), 43200, true);
        assert_eq!(screen.next_deadline(sec(59), D::ZERO), sec(60));
        screen.tick(sec(60), 43201, true);
        assert_eq!(screen.mode, Mode::Saver);
        assert_eq!(screen.next_deadline(sec(60), D::ZERO), sec(119));
        screen.ambient(0);
        screen.tick(sec(61), 43202, true);
        assert_eq!(
            screen.next_deadline(sec(61), D::ZERO),
            sec(61) + D::from_millis(30)
        );
        for n in 1..=4 {
            screen.tick(sec(61) + D::from_millis(n * 30), 43202, true);
        }
        assert_eq!(screen.brightness(), 20);
        assert_eq!(screen.next_deadline(sec(61), D::ZERO), sec(119));
        screen.tick(sec(62), 23 * 3600 + 2, true);
        assert_eq!(screen.mode, Mode::Off);
        screen.wake(sec(63));
        screen.tick(sec(122), 23 * 3600 + 62, true);
        assert_eq!(screen.next_deadline(sec(122), D::ZERO), sec(123));
    }

    #[test]
    fn own_file_round_trip_and_invalid_data() {
        let root = std::env::temp_dir().join(format!("air-display-profile-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let vendor="auto_brightness=false\nbrightness_value=341\nnight_start_minutes=1300\nscreen_saver_interval=1\nscreen_off_charging_interval=7\n";
        let mut p = Preferences::load(&root, vendor).unwrap();
        assert!(!p.automatic);
        assert_eq!(
            (p.manual, p.from, p.saver_min, p.adapter_min),
            (341, 1300, 1, NEVER)
        );
        p.save(&root).unwrap();
        p.manual = 801;
        p.to = 150;
        for locale in crate::locale::Locale::ALL {
            p.locale = locale;
            p.save(&root).unwrap();
            assert_eq!(Preferences::load(&root, "").unwrap(), p);
        }
        p.manual = 0;
        assert!(p.save(&root).is_err());
        assert_eq!(Preferences::load(&root, "").unwrap().manual, 801);
        fs::write(root.join("display.json"), "{").unwrap();
        assert!(Preferences::load(&root, "").is_err());
        fs::remove_file(root.join("display.json")).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn location_uses_an_optional_stable_key_in_the_private_profile() {
        use crate::location::Selection;
        let root =
            std::env::temp_dir().join(format!("air-display-location-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let vendor = "[datetime]
timezone_auto=Asia/Tokyo
[location]
city=Europe/Paris
";
        let mut prefs = Preferences::load(&root, vendor).unwrap();
        let clock = prefs.clock;
        assert_eq!(prefs.location.key(), None);
        prefs.location = Selection::from_key("Pacific/Majuro");
        prefs.save(&root).unwrap();
        let path = root.join("display.json");
        let mut data: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(data["location"], "Pacific/Majuro");
        assert_eq!(Preferences::load(&root, vendor).unwrap(), prefs);

        prefs.location = Selection::default();
        for location in [
            Some(serde_json::Value::Null),
            Some("Future/Unknown".into()),
            None,
        ] {
            let fields = data.as_object_mut().unwrap();
            if let Some(value) = location {
                fields.insert("location".into(), value);
            } else {
                fields.remove("location");
            }
            fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
            assert_eq!(Preferences::load(&root, vendor).unwrap(), prefs);
        }
        prefs.save(&root).unwrap();
        let restored = Preferences::load(&root, vendor).unwrap();
        assert_eq!(restored.location.key(), None);
        assert_eq!(restored.clock, clock);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn auto_off_and_saver_at_exact_minute_boundaries() {
        for adapter in [true, false] {
            for minutes in OFF_DELAYS {
                let mut s = Screen::new(
                    Preferences {
                        adapter_min: if adapter { minutes } else { 5 },
                        battery_min: if adapter { 5 } else { minutes },
                        saver_min: NEVER,
                        ..Default::default()
                    },
                    610,
                );
                let t = sec(u64::from(minutes) * 60);
                s.tick(t - sec(1), 42000, adapter);
                assert_eq!(s.mode, Mode::Active);
                s.tick(t, 42000, adapter);
                assert_eq!(
                    s.mode,
                    if minutes == NEVER {
                        Mode::Active
                    } else {
                        Mode::Off
                    }
                );
                s.tick(t + sec(1), 42000, !adapter);
                assert_eq!(s.mode, Mode::Active);
            }
        }
        for minutes in SAVER_DELAYS {
            let mut s = Screen::new(
                Preferences {
                    saver_min: minutes,
                    ..Default::default()
                },
                320,
            );
            s.tick(sec(u64::from(minutes) * 60), 42000, true);
            assert_eq!(
                s.mode,
                if minutes == NEVER {
                    Mode::Active
                } else {
                    Mode::Saver
                }
            );
        }
    }
    #[test]
    fn night_follows_real_local_minutes_when_a_clock_hour_skips_or_repeats() {
        use time::{Date, Month};
        let mut s = Screen::new(Preferences::default(), 308);
        s.prefs.clock =
            crate::datetime::Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
        s.prefs.from = 23 * 60;
        s.prefs.to = 150;
        let utc = |month, day| {
            Date::from_calendar_date(2026, month, day)
                .unwrap()
                .with_hms(1, 0, 0)
                .unwrap()
                .assume_utc()
                .unix_timestamp()
        };
        let spring = utc(Month::March, 29);
        let autumn = utc(Month::October, 25);
        let mut tick = |t, unix| {
            s.tick(sec(t), s.prefs.clock.seconds_since_midnight(unix), true);
            s.mode
        };
        assert_eq!(tick(90, spring - 1), Mode::Off);
        assert_eq!(tick(91, spring), Mode::Active);
        assert_eq!(tick(120, autumn - 1), Mode::Active);
        // The autumn repeat starts a new night with no recent touch.
        assert_eq!(tick(121, autumn), Mode::Off);
        assert_eq!(tick(181, autumn + 60), Mode::Off);
        assert_eq!(tick(1921, autumn + 1800), Mode::Active);
    }

    #[test]
    fn changing_zone_at_midnight_rechecks_night_without_resetting_battery_idle() {
        use crate::datetime::Clock;
        use time::{Date, Month};
        let mut s = Screen::new(Preferences::default(), 308);
        let midnight = Date::from_calendar_date(2026, Month::December, 16)
            .unwrap()
            .with_hms(23, 0, 0)
            .unwrap()
            .assume_utc()
            .unix_timestamp();
        let amsterdam = Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
        let tokyo = Clock::from_vendor("[datetime]\ntimezone=Asia/Tokyo");
        let mut tick = |t, clock: Clock| {
            s.prefs.clock = clock;
            let wall = clock.seconds_since_midnight(midnight + t as i64 - 60);
            s.tick(sec(t), wall, false);
            (s.mode, s.seconds)
        };
        assert_eq!(tick(0, amsterdam), (Mode::Active, 23 * 3600 + 59 * 60));
        assert_eq!(tick(60, amsterdam), (Mode::Off, 0));
        assert_eq!(tick(61, tokyo), (Mode::Active, 8 * 3600 + 1));
        // A zone update is not a touch. Returning to night restores sleep.
        assert_eq!(tick(62, amsterdam), (Mode::Off, 2));
        s.wake(sec(63));
        s.tick(sec(122), 62, false);
        assert_eq!(s.mode, Mode::Active);
        s.tick(sec(123), 63, false);
        assert_eq!(s.mode, Mode::Off);
    }

    #[test]
    fn only_a_recent_touch_or_startup_grants_grace_at_night_entry() {
        for touch in [false, true] {
            let mut s = Screen::new(Preferences::default(), 308);
            let start = 23 * 3600;
            s.tick(sec(0), start - 105, true);
            s.tick(sec(100), start - 5, false);
            if touch {
                s.touch(sec(100));
            }
            s.tick(sec(105), start, false);
            assert_eq!(s.mode, if touch { Mode::Active } else { Mode::Off });
            s.tick(sec(164), start + 59, false);
            assert_eq!(s.mode, if touch { Mode::Active } else { Mode::Off });
            s.tick(sec(165), start + 60, false);
            assert_eq!(s.mode, Mode::Off);
        }
    }

    #[test]
    fn changing_supply_dismisses_the_saver_and_wakes_for_one_minute_at_night() {
        for adapter in [true, false] {
            let mut s = Screen::new(Preferences::default(), 308);
            s.prefs.saver_min = 1;
            s.tick(sec(60), 21 * 3600, adapter);
            assert_eq!(s.mode, Mode::Saver);
            s.tick(sec(61), 21 * 3600 + 1, !adapter);
            assert_eq!(s.mode, Mode::Active);
            s.tick(sec(150), 86399, !adapter);
            assert_eq!(s.mode, Mode::Off);
            s.tick(sec(151), 0, adapter);
            assert_eq!(s.mode, Mode::Active);
            s.tick(sec(210), 59, adapter);
            assert_eq!(s.mode, Mode::Active);
            s.tick(sec(211), 60, adapter);
            assert_eq!(s.mode, Mode::Off);
        }
    }

    #[test]
    fn dawn_restores_the_saver_unless_power_or_button_dismissed_it() {
        for adapter in [true, false] {
            let mut s = Screen::new(Preferences::default(), 308);
            s.prefs.saver_min = 1;
            s.tick(sec(60), 22 * 3600, adapter);
            assert_eq!(s.mode, Mode::Saver);
            s.tick(sec(120), 23 * 3600, adapter);
            assert_eq!(s.mode, Mode::Off);
            s.tick(sec(121), 7 * 3600, adapter);
            assert_eq!(s.mode, Mode::Saver);
            s.power_key(true, sec(122));
            assert!(s.power_key(false, sec(122) + D::from_millis(200)));
            assert_eq!(s.mode, Mode::Off);
            s.power_key(true, sec(123));
            assert!(s.power_key(false, sec(123) + D::from_millis(200)));
            assert_eq!(s.mode, Mode::Active);
        }
    }

    #[test]
    fn missing_clock_is_not_sunrise() {
        for adapter in [true, false] {
            let mut s = Screen::new(Preferences::default(), 308);
            s.tick(sec(60), 86399, adapter);
            assert_eq!(s.mode, Mode::Off);
            s.clock_unavailable = true;
            s.tick(sec(61), 0, adapter);
            assert_eq!(s.mode, Mode::Off);
            s.wake(sec(62));
            s.tick(sec(121), 0, adapter);
            assert_eq!(s.mode, Mode::Active);
            assert_eq!(s.next_deadline(sec(121), D::ZERO), sec(122));
            s.tick(sec(122), 0, adapter);
            assert_eq!(s.mode, Mode::Off);
            s.clock_unavailable = false;
            s.tick(sec(123), 7 * 3600 - 1, adapter);
            assert_eq!(s.mode, Mode::Off);
            s.tick(sec(124), 7 * 3600, adapter);
            assert_eq!(s.mode, Mode::Active);
        }
    }

    #[test]
    fn night_spans_midnight_and_exits_on_time() {
        let mut s = Screen::new(Preferences::default(), 308);
        s.tick(sec(90), 22 * 3600, true);
        s.tick(sec(91), 23 * 3600, true);
        assert_eq!(s.brightness(), 5);
        s.wake(sec(98));
        s.tick(sec(157), 120, true);
        assert_eq!(s.mode, Mode::Active);
        s.tick(sec(158), 121, true);
        assert_eq!(s.mode, Mode::Off);
        s.tick(sec(159), 7 * 3600, true);
        assert_eq!(s.brightness(), 308);
        s.prefs.from = 60;
        s.prefs.to = 120;
        assert!(!s.prefs.at_night(59));
        assert!(s.prefs.at_night(60));
        assert!(!s.prefs.at_night(120));
    }
    #[test]
    fn redraw_depends_on_clock_precision_and_skips_missed_ticks() {
        let mut s = Screen::new(Preferences::default(), 20);
        s.tick(sec(0), 43200, true);
        assert!(!s.tick(sec(1), 43201, true));
        assert!(s.tick(sec(123), 43323, true));
        assert_eq!(s.seconds, 43323);
        s.mode = Mode::Saver;
        assert!(!s.tick(sec(124), 43324, true));
        s.prefs.saver = 0;
        assert!(s.tick(sec(125), 43325, true));
        s.mode = Mode::Off;
        assert!(!s.tick(sec(126), 43400, true));
    }
    #[test]
    fn smoothing_deadband_and_short_press() {
        let mut s = Screen::new(Preferences::default(), 26);
        s.ambient(0);
        s.tick(sec(1), 42000, true);
        assert_eq!(s.level, 26);
        s.ambient(500);
        s.tick(sec(2), 42000, true);
        assert_eq!(s.level, 29);
        s.tick(sec(2) + D::from_millis(29), 42000, true);
        assert_eq!(s.level, 29);
        assert!(!s.power_key(true, sec(3)));
        assert!(s.power_key(false, sec(4)));
        assert_eq!(s.brightness(), 5);
        s.power_key(true, sec(6));
        assert!(!s.power_key(false, sec(8)));
        assert_eq!(s.mode, Mode::Off);
        s.power_key(true, sec(10));
        assert!(s.power_key(false, sec(11)));
        assert_eq!(s.brightness(), 29);
    }
}
