//! Coalesce ordinary samples during home gestures without extending their lifetime.
use crate::{Sensor, SENSORS};
use air_sensors::state::Sample;
pub use air_sensors::state::{StationState, Status};
use std::time::{Duration, Instant};

/// Channels updated by the station's own sensor runners.
const RUNNERS: [Sensor; 4] = [
    Sensor::Co2,
    Sensor::Temperature,
    Sensor::Humidity,
    Sensor::Tvoc,
];

pub struct Live {
    pub snapshot: StationState,
    pub pending: bool,
    // Keep the on-screen deadline even when a fresher poll is queued.
    pub deadline: Option<Instant>,
    expires: [Option<Instant>; SENSORS.len()],
    urgent: bool,
}

impl Live {
    pub fn new(snapshot: StationState, observed: Instant) -> Self {
        let mut live = Self {
            snapshot: StationState::default(),
            pending: true,
            deadline: None,
            expires: [None; SENSORS.len()],
            urgent: true,
        };
        live.receive(snapshot, observed, false);
        live
    }

    /// Use the collector's elapsed ages even without an RTC. A repeated
    /// HTTP response or held UART frame must never renew a sample's lifetime.
    pub fn receive(&mut self, mut next: StationState, observed: Instant, countdown: bool) -> bool {
        let old = &self.snapshot;
        // A new sample of any runner counts, so a delayed CO2 reading does
        // not hold back fresh climate or TVOC values.
        let mut changed = next.station_cycle() != old.station_cycle()
            || RUNNERS
                .iter()
                .any(|&sensor| next.sensors.get(sensor).polls != old.sensors.get(sensor).polls)
            || next.clock_available != old.clock_available
            || next.time_sync != old.time_sync
            || next.time_sync_error != old.time_sync_error
            || next.rtc_saved != old.rtc_saved
            || countdown;
        for (i, sensor) in SENSORS.into_iter().enumerate() {
            let item = next.sensors.get_mut(sensor);
            let prev = old.sensors.get(sensor);
            self.expires[i] = if item.status == Some(Status::Collecting) {
                let ttl = lifetime(*item);
                let age = item.age_ms.unwrap_or(ttl);
                let limit = observed + Duration::from_millis(ttl.saturating_sub(age));
                let same = item.pm25_run == prev.pm25_run
                    && ((item.polls.is_some() && item.polls == prev.polls)
                        || (item.sampled_ms.is_some() && item.sampled_ms == prev.sampled_ms));
                let end = self.expires[i]
                    .filter(|_| same)
                    .map_or(limit, |old| old.min(limit));
                if end <= observed {
                    expire(item);
                } else {
                    // A more accurate age can move the next redraw earlier.
                    self.deadline = Some(self.deadline.map_or(end, |d| d.min(end)));
                }
                Some(end)
            } else {
                None
            };
            if prev.status != item.status || prev.pm25_run != item.pm25_run {
                self.urgent |= prev.status == Some(Status::Collecting)
                    || item.status == Some(Status::Collecting);
                changed = true;
            }
        }
        self.pending |= changed;
        self.snapshot = next;
        changed
    }

    pub fn apply(&mut self, now: Instant, settled: bool) -> bool {
        let due = self.deadline.is_some_and(|end| now >= end);
        if !(due || self.pending && (settled || self.urgent)) {
            return false;
        }
        self.deadline = None;
        for (sensor, end) in SENSORS.into_iter().zip(self.expires) {
            let Some(end) = end else {
                continue;
            };
            if end <= now {
                expire(self.snapshot.sensors.get_mut(sensor));
            } else {
                self.deadline = Some(self.deadline.map_or(end, |d| d.min(end)));
            }
        }
        self.urgent = false;
        self.pending = false;
        true
    }
}

fn lifetime(item: Sample) -> u64 {
    // Both the original and new CGS1 workers use six seconds.
    item.stale_after_ms.unwrap_or(6000).min(6000)
}

fn expire(item: &mut Sample) {
    let ttl = lifetime(*item);
    item.status = Some(Status::Stale);
    item.age_ms = Some(item.age_ms.unwrap_or(0).max(ttl));
    item.value = None;
    item.raw = None;
}

#[cfg(test)]
mod tests;
