//! Keep this allowlist independent of the file profile. In particular, no
//! web access, location, time correction, calibration or reset commands.
use crate::{
    app::preferences::{Effect, Preferences},
    locale::Locale,
    units::VocUnit,
};
use air_offsets::profile::pm25::{self, Night};
use serde::{Deserialize, Serialize};

// Stored profiles tolerate unknown effect names. A backup must be unambiguous.
fn effect<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Effect, D::Error> {
    match String::deserialize(d)?.as_str() {
        "slide" => Ok(Effect::Slide),
        "cover" => Ok(Effect::Cover),
        "parallax" => Ok(Effect::Parallax),
        _ => Err(serde::de::Error::custom("unknown transition")),
    }
}

fn night<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Night, D::Error> {
    match String::deserialize(d)?.as_str() {
        "paused" => Ok(Night::Paused),
        "quarterly" => Ok(Night::Quarterly),
        "continuous" => Ok(Night::Continuous),
        _ => Err(serde::de::Error::custom("unknown night mode")),
    }
}

/// When the PM2.5 fan runs at night.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    #[serde(deserialize_with = "night")]
    night: Night,
    /// The mode that switching the night on again brings back.
    #[serde(deserialize_with = "night")]
    last: Night,
    minutes: u16,
    own_hours: bool,
    from: u16,
    to: u16,
}

impl From<pm25::Settings> for Schedule {
    fn from(p: pm25::Settings) -> Self {
        Self {
            night: p.night,
            last: p.night_last,
            minutes: pm25::minutes(p.night_minutes),
            own_hours: p.own_night,
            from: p.from % 1440,
            to: p.to % 1440,
        }
    }
}

/// The screensaver of an add-on. The built-in one shows while it is missing.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AddonSaver {
    selected: bool,
    id: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    automatic: bool,
    manual: u16,
    percent: bool,
    saver: u8,
    saver_min: u32,
    adapter_min: u32,
    battery_min: u32,
    night: bool,
    from: u16,
    to: u16,
    locale: Locale,
    h24: bool,
    wrap: bool,
    #[serde(deserialize_with = "effect")]
    effect: Effect,
    china: bool,
    fahrenheit: bool,
    tvoc: VocUnit,
    pm25_enabled: bool,
    // Same native units and sensor order as air_offsets, without run counters.
    offsets: [(i32, bool); 5],
    // Absent up to 0.2.16. Such a file leaves these settings as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    addon_saver: Option<AddonSaver>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pm25_schedule: Option<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saver_options: Option<crate::screen::options::Options>,
}

impl From<Preferences> for Settings {
    fn from(p: Preferences) -> Self {
        Self {
            automatic: p.automatic,
            manual: p.manual,
            percent: p.percent,
            saver: p.saver_kind(),
            saver_min: p.saver_min,
            adapter_min: p.adapter_min,
            battery_min: p.battery_min,
            night: p.night,
            from: p.from,
            to: p.to,
            locale: p.locale,
            h24: p.clock.h24,
            wrap: p.wrap,
            effect: p.effect,
            china: p.units.china,
            fahrenheit: p.units.fahrenheit,
            tvoc: p.units.tvoc,
            pm25_enabled: p.pm25.enabled,
            offsets: p.offsets.0.map(|a| (a.milli, a.percent)),
            addon_saver: Some(AddonSaver {
                selected: p.addon_saver,
                id: if p.addon_saver { p.addon_saver_id } else { 0 },
            }),
            pm25_schedule: Some(p.pm25.into()),
            saver_options: Some(p.saver_options),
        }
    }
}

impl Settings {
    pub(crate) fn check(&self) -> Result<(), u16> {
        let schedule = self
            .pm25_schedule
            .as_ref()
            .is_none_or(|s| pm25::MINUTES.contains(&s.minutes) && s.from.max(s.to) < 1440);
        (schedule && self.restored(Preferences::default()).valid())
            .then_some(())
            .ok_or(422)
    }

    /// Derive the run ID from the local switch. Reapplying an already saved
    /// profile cannot start a second PM2.5 run.
    pub(crate) fn restored(&self, mut p: Preferences) -> Preferences {
        p.automatic = self.automatic;
        p.manual = self.manual;
        p.percent = self.percent;
        if self.addon_saver.is_some() || p.saver_kind() != self.saver {
            p.select_saver(self.saver);
        }
        if let Some(addon) = self.addon_saver.as_ref().filter(|a| a.selected) {
            p.select_addon_saver(addon.id);
        }
        if let Some(options) = self.saver_options {
            p.saver_options = options;
        }
        p.saver_min = self.saver_min;
        p.adapter_min = self.adapter_min;
        p.battery_min = self.battery_min;
        p.night = self.night;
        p.from = self.from;
        p.to = self.to;
        p.locale = self.locale;
        p.clock.h24 = self.h24;
        p.wrap = self.wrap;
        p.effect = self.effect;
        p.units.china = self.china;
        p.units.fahrenheit = self.fahrenheit;
        p.units.tvoc = self.tvoc;
        p.pm25.set_enabled(self.pm25_enabled);
        if let Some(s) = &self.pm25_schedule {
            p.pm25.night = s.night;
            p.pm25.night_last = s.last;
            p.pm25.night_minutes = s.minutes;
            p.pm25.own_night = s.own_hours;
            p.pm25.from = s.from;
            p.pm25.to = s.to;
        }
        p.offsets.0 = self
            .offsets
            .map(|(milli, percent)| air_offsets::Adjustment { milli, percent });
        p
    }
}
