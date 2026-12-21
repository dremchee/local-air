//! Evdev events, their monotonic timestamps and the touch settling interval.
use crate::{
    fs, io,
    touch::{self, Pointer},
    Result, KEYS,
};
use air_display::app::App;
use evdev::raw_stream::RawDevice;
use std::time::{Duration, Instant};

const SETTLE: Duration = Duration::from_millis(90);

/// Open the touchscreen and check that it is the CGS1 one.
pub(super) fn touchscreen() -> Result<RawDevice> {
    use evdev::AbsoluteAxisCode as Axis;
    use std::os::unix::fs::OpenOptionsExt;
    let f = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/input/event0")?;
    let raw = RawDevice::from_fd(f.into())?;
    let axes = raw.get_absinfo()?.collect::<Vec<_>>();
    for axis in [Axis::ABS_MT_POSITION_X, Axis::ABS_MT_POSITION_Y] {
        if !axes
            .iter()
            .any(|(a, i)| *a == axis && i.minimum() == 0 && i.maximum() == 720)
        {
            return Err("unexpected touch coordinates".into());
        }
    }
    if raw.name() != Some("fts_ts") || !axes.iter().any(|(a, _)| *a == Axis::ABS_MT_SLOT) {
        return Err("unexpected touch device".into());
    }
    Ok(raw)
}

pub(super) struct TouchInput {
    pub raw: RawDevice,
    touch: touch::Touch,
    pub releases: u64,
    last_input: Duration,
    last_interaction: Option<Instant>,
}

pub(super) struct TouchPoll {
    pub redraw: bool,
    pub new_touch: bool,
    pub idle: bool,
}

impl TouchInput {
    pub fn open() -> Result<Self> {
        Ok(Self {
            raw: touchscreen()?,
            touch: touch::Touch::default(),
            releases: 0,
            last_input: Duration::ZERO,
            last_interaction: None,
        })
    }

    pub fn poll(
        &mut self,
        app: &mut App,
        held: bool,
        start: Instant,
        full: bool,
    ) -> Result<TouchPoll> {
        let mut redraw = false;
        let mut new_touch = false;
        match self.raw.fetch_events() {
            Ok(events) => {
                for e in events {
                    if held {
                        continue;
                    }
                    if let Some(event) = self.touch.frame(e.event_type().0, e.code(), e.value()) {
                        new_touch |= matches!(event.primary, Some(Pointer::Down(_)));
                        // An entire flick can arrive in one read. Keep kernel inter-event
                        // intervals while scheduling animations on the monotonic timeline.
                        let timing = e.timestamp().elapsed().unwrap_or_default();
                        let age = if timing <= Duration::from_millis(500) {
                            timing
                        } else {
                            Duration::ZERO
                        };
                        self.last_input = self.last_input.max(start.elapsed().saturating_sub(age));
                        redraw |= app.touch_at(event, self.last_input);
                        if matches!(event.primary, Some(Pointer::Up(_))) {
                            self.releases += 1;
                            if !full {
                                println!(
                                    "touch={} selected={} page={:?}",
                                    self.releases,
                                    KEYS[app.navigation.selected],
                                    app.navigation.page
                                );
                            }
                        }
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
            Err(e) => return Err(e.into()),
        }
        // A sample may arrive during a swipe. Keep polling and publishing
        // health, but coalesce raster updates until the page has settled.
        if !held && (app.touching() || app.navigation.motion.animating() || new_touch) {
            self.last_interaction = Some(Instant::now());
        }
        let idle = self.last_interaction.is_none_or(|t| t.elapsed() >= SETTLE);
        Ok(TouchPoll {
            redraw,
            new_touch,
            idle,
        })
    }

    pub fn settle_deadline(&self, pending: bool, touching: bool) -> Option<Instant> {
        self.last_interaction
            .filter(|_| pending && !touching)
            .map(|t| t + SETTLE)
    }
}
