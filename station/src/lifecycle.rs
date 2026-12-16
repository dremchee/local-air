//! Offline CGS1 lifecycle decisions. No device, calibration or system writes.
use crate::history::{valid, State};
use std::time::Duration;

const PREPARE: Duration = Duration::from_secs(30);

/// One channel of S8, PM2.5 or SHT3x. Pass elapsed time from one monotonic
/// origin. Age is independent of status: failures never refresh the last sample.
pub struct Monitor {
    state: State,
    started: Duration,
    last_event: Duration,
    last_success: Option<Duration>,
    failures: u8,
}

impl Monitor {
    pub fn new(now: Duration) -> Self {
        Self {
            state: State::Preparing,
            started: now,
            last_event: now,
            last_success: None,
            failures: 0,
        }
    }

    pub fn disable(&mut self) {
        self.state = State::Disabled;
        self.last_success = None;
        self.failures = 0;
    }

    pub fn enable(&mut self, now: Duration) {
        if self.state == State::Disabled && now >= self.last_event {
            *self = Self::new(now);
        }
    }

    pub fn last_success(&self) -> Option<Duration> {
        self.last_success
    }

    /// Use for display and logging. A transient failure retains the old
    /// timestamp, so the caller's age limit can expire before six failures.
    pub fn current(&self, now: Duration, max_age: Duration) -> Option<f32> {
        self.state
            .current(now.checked_sub(self.last_success?)?, max_age)
    }

    pub fn poll(&mut self, now: Duration) -> State {
        self.last_event = self.last_event.max(now);
        if self.state == State::Preparing && now.saturating_sub(self.started) >= PREPARE {
            self.state = State::Abnormal;
        }
        self.state
    }

    /// Call once per acquisition attempt, not once per fragment of a UART frame.
    pub fn sample(&mut self, now: Duration, value: Option<f32>) -> State {
        if self.state == State::Disabled || now < self.last_event {
            return self.state;
        }
        self.poll(now);
        if let Some(x) = value.filter(|&x| valid(x)) {
            self.failures = 0;
            self.last_success = Some(now);
            self.state = State::Collecting(x);
        } else {
            self.failures = self.failures.saturating_add(1);
            if self.failures > 5 && self.state != State::Preparing {
                self.state = State::Abnormal;
            }
        }
        self.state
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum TvocStart {
    Initialize,
    Prepare(Duration),
}

impl TvocStart {
    pub(crate) fn delay(&self) -> Duration {
        match self {
            Self::Initialize => Duration::from_secs(14_400),
            Self::Prepare(delay) => *delay,
        }
    }
}

/// Age since the more recent of shutdown and baseline save. Pass None for
/// untrusted time. Initialization is a status, never a command to reset hardware.
pub fn tvoc_start(age: Option<Duration>, accepted: bool, saved_min: Duration) -> TvocStart {
    let Some(age) = age.filter(|_| accepted) else {
        return TvocStart::Initialize;
    };
    let seconds = match age.as_secs() {
        0..=3600 => 30,
        3601..=43200 => 90,
        43201..=172800 => 360,
        172801..=604799 => 720,
        _ => return TvocStart::Initialize,
    };
    TvocStart::Prepare(Duration::from_secs(seconds).max(saved_min))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Active,
    Saver,
    Off,
}

impl Display {
    pub fn short_press(self) -> Self {
        match self {
            Self::Active | Self::Saver => Self::Off,
            Self::Off => Self::Active,
        }
    }

    pub fn touch(self) -> Self {
        match self {
            Self::Saver => Self::Active,
            other => other,
        }
    }
}

/// Decision for an initially active screen since the last interaction.
/// None represents Never (99999). Recompute on a power or schedule change.
pub struct ScreenTimers {
    pub on_battery: Option<Duration>,
    pub on_adapter: Option<Duration>,
    pub saver: Option<Duration>,
}

impl ScreenTimers {
    pub fn idle(&self, elapsed: Duration, charging: bool, night: bool) -> Display {
        let off = if charging {
            self.on_adapter
        } else {
            self.on_battery
        };
        if off.is_some_and(|limit| elapsed >= limit)
            || (night && elapsed >= Duration::from_secs(60))
        {
            Display::Off
        } else if self.saver.is_some_and(|limit| elapsed >= limit) {
            Display::Saver
        } else {
            Display::Active
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Gesture {
    Short,
    /// Request the confirmation dialog only.
    Long,
}

#[derive(Default)]
pub struct Button {
    pressed_at: Option<Duration>,
    reported: bool,
}

impl Button {
    /// Supply the current key level on edges and at the 1.5 s timer deadline.
    pub fn update(&mut self, now: Duration, down: bool) -> Option<Gesture> {
        let Some(start) = self.pressed_at else {
            if down {
                self.pressed_at = Some(now);
                self.reported = false;
            }
            return None;
        };
        let elapsed = now.checked_sub(start)?;
        if !down {
            self.pressed_at = None;
        }
        if self.reported {
            None
        } else if elapsed >= Duration::from_millis(1500) {
            self.reported = true;
            Some(Gesture::Long)
        } else if !down {
            Some(Gesture::Short)
        } else {
            None
        }
    }
}
