//! Local display policy. Sensor collection always runs, even in Off mode.
pub mod auto_light;
mod fade;
pub mod options;
pub mod pages;
pub use crate::app::preferences::{
    Effect, Preferences, EFFECTS, EYES, NEVER, OFF_DELAYS, SAVERS, SAVER_DELAYS,
};
use std::time::Duration;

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
    fn ticks_seconds(&self) -> bool {
        self.mode == Mode::Saver
            && !self.prefs.addon_saver
            && (self.prefs.saver_kind() == 0
                || (self.prefs.saver_kind() == EYES
                    && self.prefs.saver_options.clock != options::Clock::Never))
    }

    pub fn next_deadline(&self, now: Duration, utc: Duration) -> Duration {
        let second = Duration::from_secs(1);
        let minute = second * 60;
        let seconds = if self.ticks_seconds() {
            1
        } else {
            60 - self.seconds % 60
        };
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
            || (self.ticks_seconds() && self.seconds != old.2)
            || (self.mode != Mode::Off && self.seconds / 60 != old.2 / 60)
            || self.level != old.1
    }
}

#[cfg(test)]
mod tests;
