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
mod tests {
    use super::*;
    use crate::{decode, Egui, SIDE};
    use serde_json::json;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn state(poll: u64, pm_age: u64) -> Value {
        let value = |n, age| {
            json!({"status":"collecting","value":n,"raw":n,
            "age_ms":age,"stale_after_ms":6000,"polls":poll,"sampled_ms":null})
        };
        json!({"version":1,"simulated":false,"source":"direct","clock_available":false,
            "now_ms":0,"indices":{"poa":90,"pmv":1},"sensors":{
                "pm25":value(13,pm_age),"co2":value(750,0),"temperature":value(24,0),
                "humidity":value(53,0),"tvoc":{"status":"preparing","remaining_ms":352000}
        }})
    }

    #[test]
    fn a_new_clock_notice_does_not_require_a_new_sensor_poll() {
        let t = Instant::now();
        let mut frame = state(1, 0);
        frame["time_sync"] = json!("unavailable");
        let mut live = Live::new(frame.clone(), t);
        assert!(live.apply(t, true));
        frame["time_sync_error"] = json!("retry_wait");
        assert!(live.receive(frame, t + MS(100), false));
        assert!(live.apply(t + MS(100), true));
    }

    #[test]
    fn a_new_particle_run_has_its_own_lifetime_even_with_the_same_poll_count() {
        let t = Instant::now();
        let mut old = state(1, 5800);
        old["sensors"]["pm25"]["pm25_run"] = json!(1);
        let mut live = Live::new(old, t);
        assert!(live.apply(t, true));
        let mut new = state(1, 0);
        new["sensors"]["pm25"]["pm25_run"] = json!(2);
        new["sensors"]["pm25"]["value"] = json!(0);
        assert!(live.receive(new, t + MS(100), false));
        assert!(live.apply(t + MS(100), false));
        assert!(!live.apply(t + MS(200), true));
        assert_eq!(live.snapshot["sensors"]["pm25"]["value"], 0);
        assert!(live.apply(t + MS(6100), true));
        assert_eq!(live.snapshot["sensors"]["pm25"]["status"], "stale");
    }

    #[test]
    fn held_touch_coalesces_until_the_displayed_sample_expires() {
        let t = Instant::now();
        let mut live = Live::new(state(1, 0), t);
        assert!(live.apply(t, true));
        for n in 2..=3 {
            let at = t + MS((n - 1) * 2000);
            assert!(live.receive(state(n, 0), at, false));
            assert!(!live.apply(at, false));
        }
        assert!(live.pending);
        assert!(!live.apply(t + MS(5999), false));
        assert!(live.apply(t + MS(6000), false));
        assert_eq!(live.snapshot["sensors"]["co2"]["polls"], 3);
        assert_eq!(live.snapshot["sensors"]["co2"]["value"], 750);
        assert_eq!(live.deadline, Some(t + MS(10000)));
        assert!(!live.apply(t + MS(6001), false));
    }

    #[test]
    fn no_reply_expires_only_the_old_uart_frame_and_does_not_change_polls() {
        let t = Instant::now();
        let mut live = Live::new(state(18, 5800), t);
        assert!(live.apply(t, true));
        assert!(!live.apply(t + MS(199), true));
        assert!(live.apply(t + MS(200), false));
        let s = &live.snapshot["sensors"];
        assert_eq!(s["co2"]["polls"], 18);
        assert_eq!(s["co2"]["value"], 750);
        assert_eq!(s["pm25"]["status"], "stale");
        assert!(s["pm25"]["value"].is_null() && s["pm25"]["raw"].is_null());
        assert_eq!(s["tvoc"]["remaining_ms"], 352000);
        assert_eq!(live.deadline, Some(t + MS(6000)));
        assert!(!live.apply(t + MS(201), true));
        assert_eq!(decode(&live.snapshot).unwrap().1[0].value, None);
    }

    #[test]
    fn repeated_payload_cannot_revive_a_stale_sample_but_a_new_poll_can() {
        let t = Instant::now();
        let mut live = Live::new(state(5, 5900), t);
        assert!(live.apply(t, true));
        live.receive(state(5, 5900), t + MS(70), false);
        assert!(live.apply(t + MS(100), false));
        assert!(!live.receive(state(5, 5900), t + MS(200), false));
        assert!(!live.apply(t + MS(201), true));
        assert_eq!(live.snapshot["sensors"]["pm25"]["status"], "stale");
        assert!(live.receive(state(6, 80), t + MS(250), false));
        assert!(live.apply(t + MS(250), false));
        assert_eq!(live.snapshot["sensors"]["pm25"]["value"], 13);
    }

    #[test]
    fn older_report_shortens_the_deadline_and_failed_poll_does_not_extend_it() {
        let t = Instant::now();
        let mut frame = state(1, 200);
        frame["sensors"]["pm25"]["sampled_ms"] = 20_000.into();
        let mut live = Live::new(frame.clone(), t);
        assert!(live.apply(t, true));
        frame["sensors"]["pm25"]["age_ms"] = 5700.into();
        live.receive(frame.clone(), t + MS(100), false);
        frame["sensors"]["pm25"]["polls"] = 2.into();
        frame["sensors"]["pm25"]["error"] = "checksum".into();
        live.receive(frame.clone(), t + MS(200), false);
        assert!(!live.apply(t + MS(399), false));
        assert!(live.apply(t + MS(400), false));
        assert_eq!(live.snapshot["sensors"]["pm25"]["status"], "stale");
        frame["sensors"]["pm25"]["polls"] = 3.into();
        frame["sensors"]["pm25"]["sampled_ms"] = 26_000.into();
        frame["sensors"]["pm25"]["age_ms"] = 0.into();
        frame["sensors"]["pm25"]["error"] = Value::Null;
        live.receive(frame, t + MS(500), false);
        assert!(live.apply(t + MS(500), false));
        assert_eq!(live.snapshot["sensors"]["pm25"]["status"], "collecting");
    }

    #[test]
    fn unknown_age_is_not_current_and_inactive_channels_keep_their_status() {
        let t = Instant::now();
        let mut frame = state(1, 0);
        frame["sensors"]["co2"]["age_ms"] = Value::Null;
        frame["sensors"]["pm25"] = json!({"status":"disabled"});
        frame["sensors"]["tvoc"] = json!({"status":"initializing","remaining_ms":12000000});
        let mut live = Live::new(frame, t);
        assert!(live.apply(t, true));
        assert_eq!(live.snapshot["sensors"]["co2"]["status"], "stale");
        assert!(live.apply(t + MS(6000), false));
        assert_eq!(live.snapshot["sensors"]["pm25"]["status"], "disabled");
        assert_eq!(live.snapshot["sensors"]["tvoc"]["status"], "initializing");
        assert_eq!(live.deadline, None);
    }

    #[test]
    fn expiry_preserves_the_saved_chart_and_cursor() {
        let t = Instant::now();
        let mut sample = state(1, 0);
        sample["clock_available"] = true.into();
        sample["now_ms"] = 90_000_000.into();
        let mut live = Live::new(sample, t);
        let mut ui = Egui::new().unwrap();
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        assert!(live.apply(t, true));
        ui.update(&live.snapshot).unwrap();
        ui.nav.open_history(crate::history::Window::Day);
        ui.set_history(&json!({"window":"24h","now_ms":90000000,"end_ms":90000000,
            "simulated":false,"step_ms":900000,"sensors":{"co2":vec![600.;96]}}))
            .unwrap();
        ui.render(&mut frame).unwrap();
        let cursor = ui.nav.cursor;
        let before = frame.clone();
        assert!(live.apply(t + MS(6000), false));
        ui.update(&live.snapshot).unwrap();
        assert_eq!(ui.history_request(), None);
        assert_eq!(ui.nav.cursor, cursor);
        ui.render(&mut frame).unwrap();
        assert!(frame == before);
    }

    #[test]
    fn expiry_refreshes_the_saver_without_waking_a_dark_screen() {
        use crate::screen::Mode;
        let t = Instant::now();
        let mut ui = Egui::new().unwrap();
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        for mode in [Mode::Saver, Mode::Off] {
            let mut live = Live::new(state(1, 0), t);
            assert!(live.apply(t, true));
            ui.nav.screen.mode = mode;
            ui.nav.screen.prefs.saver = 1;
            ui.update(&live.snapshot).unwrap();
            if mode == Mode::Saver {
                ui.render(&mut frame).unwrap();
            }
            assert!(!ui.sample_needs_frame());
            assert!(live.apply(t + MS(6000), false));
            ui.update(&live.snapshot).unwrap();
            assert_eq!(ui.nav.screen.mode, mode);
            assert_eq!(ui.sample_needs_frame(), mode == Mode::Saver);
        }
    }

    #[test]
    fn status_change_clears_a_cached_card_and_its_index_during_a_hold() {
        let t = Instant::now();
        let mut live = Live::new(state(4, 0), t);
        let mut ui = Egui::new().unwrap();
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        assert!(live.apply(t, true));
        ui.update(&live.snapshot).unwrap();
        ui.render(&mut frame).unwrap();
        let prior = frame.clone();
        ui.nav
            .input(crate::touch::Pointer::button(350., 410., true));
        assert!(ui.nav.touching());
        let mut lost = state(4, 300);
        lost["sensors"]["co2"] = json!({"status":"stale","polls":4});
        assert!(live.receive(lost.clone(), t + MS(300), false));
        assert!(live.apply(t + MS(300), false));
        ui.update(&live.snapshot).unwrap();
        ui.render(&mut frame).unwrap();
        assert!(frame != prior);
        assert!(ui.nav.touching());
        lost["indices"]["poa"] = Value::Null;
        ui.update(&lost).unwrap();
        let mut expected = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut expected).unwrap();
        assert!(frame == expected);
    }
}
