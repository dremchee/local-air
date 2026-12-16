//! Coalesce ordinary samples during home gestures without extending their lifetime.
use crate::KEYS;
use serde_json::Value;
use std::time::{Duration, Instant};

/// The station cycle that the panel confirms to the supervisor. Sensors are
/// polled on their own timers, so no single channel's poll count can stand
/// in for it. Older stations published only the CO2 poll count.
pub fn station_cycle(v: &Value) -> Option<u64> {
    v["cycle"]
        .as_u64()
        .or_else(|| v["sensors"]["co2"]["polls"].as_u64())
}

/// Channels updated by the station's own sensor runners.
const RUNNERS: [&str; 4] = ["co2", "temperature", "humidity", "tvoc"];

pub struct Live {
    pub snapshot: Value,
    pub pending: bool,
    // Keep the on-screen deadline even when a fresher poll is queued.
    pub deadline: Option<Instant>,
    expires: [Option<Instant>; KEYS.len()],
    urgent: bool,
}

impl Live {
    pub fn new(snapshot: Value, observed: Instant) -> Self {
        let mut live = Self {
            snapshot: Value::Null,
            pending: true,
            deadline: None,
            expires: [None; KEYS.len()],
            urgent: true,
        };
        live.receive(snapshot, observed, false);
        live
    }

    /// Use the collector's elapsed ages even without an RTC. A repeated
    /// HTTP response or held UART frame must never renew a sample's lifetime.
    pub fn receive(&mut self, mut next: Value, observed: Instant, countdown: bool) -> bool {
        let old = &self.snapshot["sensors"];
        // A new sample of any runner counts, so a delayed CO2 reading does
        // not hold back fresh climate or TVOC values.
        let mut changed = station_cycle(&next) != station_cycle(&self.snapshot)
            || RUNNERS
                .iter()
                .any(|key| next["sensors"][key]["polls"] != old[key]["polls"])
            || next["clock_available"] != self.snapshot["clock_available"]
            || next["time_sync"] != self.snapshot["time_sync"]
            || next["time_sync_error"] != self.snapshot["time_sync_error"]
            || countdown;
        for (i, key) in KEYS.iter().enumerate() {
            let item = &next["sensors"][key];
            let prev = &old[key];
            self.expires[i] = if item["status"] == "collecting" {
                let ttl = lifetime(item);
                let age = item["age_ms"].as_u64().unwrap_or(ttl);
                let limit = observed + Duration::from_millis(ttl.saturating_sub(age));
                let same = item["pm25_run"] == prev["pm25_run"]
                    && ["polls", "sampled_ms"]
                        .iter()
                        .any(|field| item[field].is_u64() && item[field] == prev[field]);
                let end = self.expires[i]
                    .filter(|_| same)
                    .map_or(limit, |old| old.min(limit));
                if end <= observed {
                    expire(&mut next["sensors"][key]);
                } else {
                    // A more accurate age can move the next redraw earlier.
                    self.deadline = Some(self.deadline.map_or(end, |d| d.min(end)));
                }
                Some(end)
            } else {
                None
            };
            let current = &next["sensors"][key];
            if prev["status"] != current["status"] || prev["pm25_run"] != current["pm25_run"] {
                self.urgent |= prev["status"] == "collecting" || current["status"] == "collecting";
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
        for (key, end) in KEYS.iter().zip(self.expires) {
            let Some(end) = end else {
                continue;
            };
            if end <= now {
                expire(&mut self.snapshot["sensors"][key]);
            } else {
                self.deadline = Some(self.deadline.map_or(end, |d| d.min(end)));
            }
        }
        self.urgent = false;
        self.pending = false;
        true
    }
}

fn lifetime(item: &Value) -> u64 {
    // Both the original and new CGS1 workers use six seconds.
    item["stale_after_ms"].as_u64().unwrap_or(6000).min(6000)
}

fn expire(item: &mut Value) {
    let ttl = lifetime(item);
    item["status"] = "stale".into();
    item["age_ms"] = item["age_ms"].as_u64().unwrap_or(0).max(ttl).into();
    item["value"] = Value::Null;
    item["raw"] = Value::Null;
}

#[cfg(test)]
mod tests;
