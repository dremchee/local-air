//! Short glances at significant changes, independent of the wall clock.
use super::{pulse, ramp, screen, Duration};
use crate::app::forecast::data::Sky;
use air_offsets::{CO2, HUMIDITY, PM25, TEMPERATURE, TVOC};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Change {
    Weather,
    Room(usize),
}

#[derive(Default)]
pub(super) struct Activity {
    room: [Option<f64>; 5],
    weather: Option<(Sky, i16)>,
    event: Option<(Duration, Change)>,
    pub(super) presence: Option<Duration>,
    drowsy: f32,
    pub(super) clock_mix: f32,
}

impl Activity {
    pub(super) fn observe(
        &mut self,
        now: Duration,
        values: [Option<f64>; 5],
        weather: Option<(Sky, i16)>,
    ) {
        let mut change = None;
        // Compare with the last noticeable reading so gradual changes count.
        // Consume simultaneous changes together, including during cooldown.
        for (i, threshold) in [
            (CO2, 300.),
            (PM25, 15.),
            (TVOC, 150.),
            (TEMPERATURE, 2.),
            (HUMIDITY, 8.),
        ] {
            if let (Some(before), Some(after)) = (self.room[i], values[i]) {
                if (before - after).abs() < threshold {
                    continue;
                }
                change.get_or_insert(Change::Room(i));
            }
            self.room[i] = values[i];
        }
        if let Some((sky, temp)) = weather {
            match self.weather {
                Some((old, degrees)) if sky == old && degrees.abs_diff(temp) < 3 => {}
                previous => {
                    if previous.is_some() {
                        change.get_or_insert(Change::Weather);
                    }
                    self.weather = weather;
                }
            }
        }
        if let Some(change) = change {
            if self
                .event
                .is_none_or(|(at, _)| now.saturating_sub(at) >= Duration::from_secs(20))
            {
                self.event = Some((now, change));
            }
        }
    }

    pub(super) fn advance(
        &mut self,
        start: Duration,
        last: Duration,
        now: Duration,
        options: &screen::options::Options,
        greeting: Option<Duration>,
    ) {
        let Some(seconds) = options.sleep.seconds() else {
            self.drowsy = 0.;
            self.clock_mix = 0.;
            return;
        };
        let bedtime = self.presence.unwrap_or(start) + Duration::from_secs(seconds - 2);
        let delta = if now >= bedtime {
            now.saturating_sub(last.max(bedtime)).as_secs_f32() / 2.
        } else {
            -now.saturating_sub(last).as_secs_f32() / 0.32
        };
        self.drowsy = (self.drowsy + delta).clamp(0., 1.);

        let Some(delay) = options
            .full_clock_delay
            .seconds()
            .filter(|_| options.can_show_full_clock())
        else {
            self.clock_mix = 0.;
            return;
        };
        // Count quiet time from the end of the last reaction or from sleep onset.
        let mut resting = bedtime + Duration::from_secs(2);
        if let Some((at, _)) = self.event {
            resting = resting.max(at + Duration::from_secs(6));
        }
        if let Some(at) = greeting {
            resting = resting.max(at + Duration::from_secs(2));
        }
        let ready = resting + Duration::from_secs(delay);
        let step = if now >= ready {
            now.saturating_sub(last.max(ready)).as_secs_f32()
        } else {
            -now.saturating_sub(last).as_secs_f32() / 0.32
        };
        self.clock_mix = (self.clock_mix + step).clamp(0., 1.);
    }

    pub(super) fn sleep(&self) -> f32 {
        ramp(self.drowsy)
    }

    pub(super) fn header(&self, start: Duration, now: Duration) -> f32 {
        let intro = ramp(7. - now.saturating_sub(start).as_secs_f32());
        self.presence.map_or(intro, |at| {
            intro.max(pulse(
                now.saturating_sub(at).as_secs_f32(),
                0.,
                7.,
                0.35,
                1.,
            ))
        })
    }

    pub(super) fn glance(&self, now: Duration) -> Option<(Change, f32)> {
        let (at, change) = self.event?;
        let age = now.saturating_sub(at).as_secs_f32();
        (age < 6.).then(|| (change, pulse(age, 0., 6., 0.5, 1.2)))
    }
}
