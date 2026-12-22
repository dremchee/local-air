//! PM2.5 settings in display.json and the schedule applied by the station.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Night {
    Paused,
    Quarterly,
    /// Unknown names read as continuous measuring.
    #[default]
    #[serde(other)]
    Continuous,
}

pub const MINUTES: [u16; 3] = [15, 30, 60];
/// Run around the history boundary to allow the fan to settle.
pub const LEAD_MS: u64 = 75_000;
pub const TAIL_MS: u64 = 15_000;

pub fn minutes(saved: u16) -> u16 {
    MINUTES
        .into_iter()
        .find(|&m| m == saved)
        .unwrap_or(MINUTES[0])
}

fn quarter() -> u16 {
    MINUTES[0]
}
fn night_from() -> u16 {
    1380
}
fn night_to() -> u16 {
    420
}

/// The fields stay at the top level of the version 1 display profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(rename = "pm25_enabled", default)]
    pub enabled: bool,
    /// Incremented only on a user start, including fast off/on between polls.
    #[serde(rename = "pm25_run", default)]
    pub run: u64,
    #[serde(rename = "pm25_night", default)]
    pub night: Night,
    #[serde(rename = "pm25_night_minutes", default = "quarter")]
    pub night_minutes: u16,
    #[serde(rename = "pm25_night_last", default)]
    pub night_last: Night,
    #[serde(rename = "pm25_own_night", default)]
    pub own_night: bool,
    #[serde(rename = "pm25_from", default = "night_from")]
    pub from: u16,
    #[serde(rename = "pm25_to", default = "night_to")]
    pub to: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            run: 0,
            night: Night::Continuous,
            night_minutes: quarter(),
            night_last: Night::Continuous,
            own_night: false,
            from: night_from(),
            to: night_to(),
        }
    }
}

impl Settings {
    /// Hardware readiness may hide a switch, but only a new opt-in starts a run.
    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled && !self.enabled {
            self.run = self.run.wrapping_add(1);
        }
        self.enabled = enabled;
    }

    pub fn measuring_at_night(self) -> bool {
        self.night != Night::Paused
    }

    /// The interval shown and restored by the switch, never Paused.
    pub fn interval(self) -> Night {
        match (self.night, self.night_last) {
            (Night::Paused, Night::Paused) => Night::Continuous,
            (Night::Paused, last) => last,
            (night, _) => night,
        }
    }

    pub fn toggle_night(&mut self) {
        if self.measuring_at_night() {
            self.night_last = self.night;
            self.night = Night::Paused;
        } else {
            self.night = self.interval();
        }
    }

    pub fn choose_interval(&mut self, night: Night, interval: u16) {
        if night == Night::Quarterly {
            self.night_minutes = minutes(interval);
        }
        self.night = night;
        self.night_last = night;
    }

    pub fn window(self, screen: (u16, u16)) -> (u16, u16) {
        if self.own_night {
            (self.from, self.to)
        } else {
            screen
        }
    }
}

/// One saved opt-in with its effective schedule, in local minutes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub run: u64,
    night: Night,
    from: u16,
    to: u16,
    offset_min: i16,
    period_ms: u64,
}

impl Request {
    /// Without a trusted date the window cannot be placed, so the sensor runs.
    pub fn active(self, utc_ms: Option<u64>) -> bool {
        let Some(ms) = utc_ms else {
            return true;
        };
        if self.night == Night::Continuous {
            return true;
        }
        let local = (ms / 60_000) as i64 + i64::from(self.offset_min);
        let minute = local.rem_euclid(1440) as u16;
        if !super::in_night_window(self.from, self.to, minute) {
            return true;
        }
        // Local time keeps hourly runs on the hour in every zone.
        let local_ms = ms as i64 + i64::from(self.offset_min) * 60_000;
        let into = local_ms.rem_euclid(self.period_ms as i64) as u64;
        self.night == Night::Quarterly && (into >= self.period_ms - LEAD_MS || into < TAIL_MS)
    }
}

/// Read the PM2.5 opt-in from a committed v1 profile. A missing opt-in is off.
pub fn request(snapshot: Option<&[u8]>) -> Option<Request> {
    #[derive(Deserialize)]
    struct Zone {
        #[serde(default)]
        offset_min: i16,
    }
    #[derive(Deserialize)]
    struct Profile {
        version: u8,
        #[serde(flatten)]
        pm25: Settings,
        #[serde(default)]
        from: u16,
        #[serde(default)]
        to: u16,
        clock: Option<Zone>,
    }
    let p: Profile = serde_json::from_slice(snapshot?).ok()?;
    let s = p.pm25;
    let (from, to) = s.window((p.from, p.to));
    (p.version == 1 && s.enabled).then_some(Request {
        run: s.run,
        night: s.night,
        from,
        to,
        offset_min: p.clock.map_or(0, |c| c.offset_min),
        period_ms: u64::from(minutes(s.night_minutes)) * 60_000,
    })
}
