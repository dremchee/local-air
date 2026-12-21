//! Keep this allowlist independent of the file profile. In particular, no
//! web access, location, time correction, calibration or reset commands.
use crate::{
    locale::Locale,
    screen::{Effect, Preferences},
    units::VocUnit,
};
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

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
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
            pm25_enabled: p.pm25_enabled,
            offsets: p.offsets.0.map(|a| (a.milli, a.percent)),
        }
    }
}

impl Settings {
    pub(super) fn check(&self) -> Result<(), u16> {
        self.patch(Preferences::default())
            .valid()
            .then_some(())
            .ok_or(422)
    }

    /// Derive the run ID from the local switch. Reapplying an already saved
    /// profile cannot start a second PM2.5 run.
    pub(super) fn restored(&self, current: Preferences) -> Preferences {
        let mut next = self.patch(current);
        if next.pm25_enabled && !current.pm25_enabled {
            next.pm25_run = current.pm25_run.wrapping_add(1);
        }
        next
    }

    fn patch(&self, mut p: Preferences) -> Preferences {
        p.automatic = self.automatic;
        p.manual = self.manual;
        p.percent = self.percent;
        p.select_saver(self.saver);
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
        p.pm25_enabled = self.pm25_enabled;
        p.offsets.0 = self
            .offsets
            .map(|(milli, percent)| air_offsets::Adjustment { milli, percent });
        p
    }
}
