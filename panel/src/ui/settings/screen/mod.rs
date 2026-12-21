//! Local display policy. Sensor collection always runs, even in Off mode.
pub mod auto_light;
mod fade;
pub mod pages;
mod view;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, path::Path, time::Duration};

use air_offsets::profile;
pub use air_offsets::profile::{NEVER, OFF_DELAYS, SAVER_DELAYS};
use std::os::unix::fs::MetadataExt;

/// How one page replaces another during a swipe or a page change.
#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// Both pages move together.
    #[default]
    Slide,
    /// The next page moves over one that shrinks and darkens in place.
    Cover,
    /// The next page moves over one that darkens and drifts at a third of
    /// the speed.
    Parallax,
}

pub const EYES: u8 = 3;
pub const SAVERS: [u8; 4] = [EYES, 0, 2, 1];

pub const EFFECTS: [Effect; 3] = [Effect::Slide, Effect::Cover, Effect::Parallax];

/// Unknown names, such as the removed fade, read as the slide.
impl<'de> Deserialize<'de> for Effect {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "cover" => Self::Cover,
            "parallax" => Self::Parallax,
            _ => Self::Slide,
        })
    }
}

fn night_from() -> u16 {
    1380
}

fn night_to() -> u16 {
    420
}

fn quarter() -> u16 {
    15
}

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
    /// What the PM2.5 fan does inside the night window `from`..`to`.
    #[serde(default)]
    pub pm25_night: crate::settings::pm25::Night,
    /// Interval of the periodic night runs: 15, 30 or 60 minutes.
    #[serde(default = "quarter")]
    pub pm25_night_minutes: u16,
    /// The night interval kept while night measuring is switched off.
    #[serde(default)]
    pub pm25_night_last: crate::settings::pm25::Night,
    /// Use `pm25_from`..`pm25_to` instead of the screen's night window.
    #[serde(default)]
    pub pm25_own_night: bool,
    #[serde(default = "night_from")]
    pub pm25_from: u16,
    #[serde(default = "night_to")]
    pub pm25_to: u16,
    /// A confirmed fresh-air calibration, numbered like `pm25_run`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub co2_calibrate: bool,
    #[serde(default)]
    pub co2_calibration_run: u64,
    /// The owner's ABC choice. None leaves the sensor's own setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub co2_abc: Option<bool>,
    /// The owner's latest TVOC reset. The station acts on a higher run.
    #[serde(default)]
    pub tvoc_reset_run: u64,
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
    /// Swiping past the last home page continues from the first one.
    #[serde(default)]
    pub wrap: bool,
    #[serde(default)]
    pub effect: Effect,
    /// Reading on the large home card, an index into KEYS. Kept so a
    /// restart shows the card the owner last picked.
    #[serde(default = "default_card")]
    pub card: usize,
    pub automatic: bool,
    pub manual: u16,
    // Keep a valid clock in the v1 field. Old collectors otherwise discard
    // all sensor offsets when a newer panel saves an unknown saver ID.
    pub saver: u8,
    #[serde(default)]
    pub eyes: bool,
    pub saver_min: u32,
    pub adapter_min: u32,
    pub battery_min: u32,
    pub night: bool,
    pub from: u16,
    pub to: u16,
}

/// CO₂, the large card before the choice was kept.
fn default_card() -> usize {
    2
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
            // The factory firmware measures PM2.5 from the first start.
            pm25_enabled: true,
            pm25_run: 0,
            pm25_night: Default::default(),
            pm25_night_minutes: 15,
            pm25_night_last: Default::default(),
            pm25_own_night: false,
            pm25_from: night_from(),
            pm25_to: night_to(),
            co2_calibrate: false,
            co2_calibration_run: 0,
            co2_abc: None,
            tvoc_reset_run: 0,
            units: Default::default(),
            clock: Default::default(),
            location: Default::default(),
            locale: Default::default(),
            correction: 0,
            wrap: false,
            effect: Effect::Slide,
            card: default_card(),
            automatic: true,
            manual: 20,
            saver: 1,
            eyes: false,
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
    pub fn saver_kind(&self) -> u8 {
        if self.eyes {
            EYES
        } else {
            self.saver
        }
    }

    pub fn select_saver(&mut self, kind: u8) {
        self.eyes = kind == EYES;
        self.saver = if self.eyes { 1 } else { kind };
    }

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
        display.valid() && self.clock.valid() && self.units.valid() && self.card < crate::KEYS.len()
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
    fade: Option<fade::Fade>,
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
        self.fade = None;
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
        self.fade = None;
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
        let analog = self.mode == Mode::Saver && self.prefs.saver_kind() == 0;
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
            self.activity(now);
            self.resume_saver = false;
            if saver {
                self.show_saver();
            } else {
                self.mode = Mode::Active;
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
                self.fade = None;
                self.mode = Mode::Off;
            }
        } else if self.mode == Mode::Active
            && self.prefs.saver_min != NEVER
            && idle >= minute * self.prefs.saver_min
        {
            self.show_saver();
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
            || (self.mode == Mode::Saver && self.prefs.saver_kind() == 0 && self.seconds != old.2)
            || (self.mode != Mode::Off && self.seconds / 60 != old.2 / 60)
            || self.level != old.1
    }
}

#[cfg(test)]
mod tests;
