//! Display profile, migration and persistence shared by LCD and web settings.
use crate::Result;
use air_offsets::profile;
pub use air_offsets::profile::{NEVER, OFF_DELAYS, SAVER_DELAYS};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::MetadataExt;
use std::{fs, io::Write, path::Path};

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
    #[serde(flatten)]
    pub pm25: profile::pm25::Settings,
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
    /// Hidden home readings in KEYS order. Acquisition and history are independent.
    #[serde(default)]
    pub hidden_cards: [bool; crate::KEYS.len()],
    pub automatic: bool,
    pub manual: u16,
    // Keep a valid clock in the v1 field. Old collectors otherwise discard
    // all sensor offsets when a newer panel saves an unknown saver ID.
    pub saver: u8,
    #[serde(default)]
    pub eyes: bool,
    #[serde(
        default,
        skip_serializing_if = "crate::screen::options::Options::is_default"
    )]
    pub saver_options: crate::screen::options::Options,
    /// The screensaver of the add-on stands in for the one above, which shows
    /// again while the add-on is missing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub addon_saver: bool,
    /// Which add-on that is, see [`super::addon::salt`].
    #[serde(default, skip_serializing_if = "is_zero")]
    pub addon_saver_id: u64,
    pub saver_min: u32,
    pub adapter_min: u32,
    pub battery_min: u32,
    pub night: bool,
    pub from: u16,
    pub to: u16,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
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
            pm25: profile::pm25::Settings {
                enabled: true,
                ..Default::default()
            },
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
            hidden_cards: [false; crate::KEYS.len()],
            automatic: true,
            manual: 20,
            saver: 1,
            eyes: false,
            saver_options: Default::default(),
            addon_saver: false,
            addon_saver_id: 0,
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
        self.addon_saver = false;
    }

    pub fn select_addon_saver(&mut self, id: u64) {
        // The eyes are drawn above every other screensaver.
        self.eyes = false;
        self.addon_saver = true;
        self.addon_saver_id = id;
    }

    /// Number a confirmed fresh-air calibration for the station.
    pub(crate) fn request_co2_calibration(&mut self) {
        self.co2_calibrate = true;
        self.co2_calibration_run = self.co2_calibration_run.wrapping_add(1);
    }

    /// Withdraw a calibration the station has not started to write.
    pub(crate) fn withdraw_co2_calibration(&mut self) {
        self.co2_calibrate = false;
    }

    /// Continue above the run `applied` by the station after lost preferences.
    pub(crate) fn request_tvoc_reset(&mut self, applied: u64) {
        self.tvoc_reset_run = self.tvoc_reset_run.max(applied) + 1;
    }

    /// Runs are protocol counters, not settings. Reusing an old one can
    /// suppress a future request or show readings from the previous run.
    pub(crate) fn carry_runs(&mut self, old: &Self) {
        self.pm25.run = old.pm25.run;
        self.co2_calibration_run = old.co2_calibration_run;
        self.tvoc_reset_run = old.tvoc_reset_run;
    }

    /// Shift the displayed clock to the `chosen` time while the station reads
    /// `raw`. An automatic clock never keeps a shift.
    pub(crate) fn correct_clock(&mut self, chosen: Option<(i64, i64)>) {
        if self.clock.automatic {
            self.correction = 0;
        } else if let Some((chosen, raw)) = chosen {
            self.correction = chosen - raw;
        }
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
        display.valid()
            && self
                .saver_options
                .reading
                .is_none_or(|i| i < crate::SENSORS.len())
            && self.clock.valid()
            && self.units.valid()
            && self.hidden_cards.get(self.card) == Some(&false)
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
        let (tmp, mut file) = air_files::temporary(&target)?;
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
        self.night && profile::in_night_window(self.from, self.to, minute)
    }
}

#[cfg(test)]
mod tests;
