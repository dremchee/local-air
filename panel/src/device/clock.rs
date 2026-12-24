use air_sensors::state::StationState;
use std::time::{Duration, Instant};

const CLOCK_RANGE: std::ops::Range<u64> = 1_577_836_800..4_102_444_800;
const MAX_SKEW: Duration = Duration::from_secs(6);

#[derive(Clone, Copy)]
struct Anchor {
    utc: Duration,
    observed: Instant,
}

impl Anchor {
    fn at(self, now: Instant) -> Duration {
        self.utc + now.saturating_duration_since(self.observed)
    }
}

pub(super) struct StationTime {
    anchor: Option<Anchor>,
    trusted: bool,
    unavailable: bool,
}

impl StationTime {
    pub fn from_state(state: &StationState, observed: Instant) -> Self {
        Self {
            anchor: u64::try_from(state.now_ms)
                .ok()
                .map(Duration::from_millis)
                .filter(|utc| CLOCK_RANGE.contains(&utc.as_secs()))
                .map(|utc| Anchor { utc, observed }),
            trusted: state.clock_trusted,
            unavailable: state.clock_available == Some(false),
        }
    }
}

#[derive(Default)]
pub(super) struct PanelClock {
    anchor: Option<Anchor>,
}

impl PanelClock {
    pub fn utc(
        &mut self,
        wall: Option<Duration>,
        state: &StationTime,
        now: Instant,
    ) -> Option<Duration> {
        if state.unavailable {
            return None;
        }
        let reference = state.anchor.or(self.anchor);
        // Only a clock the station has set back may lead the display back.
        let set_back = |a: Anchor| {
            state
                .anchor
                .is_some_and(|station| station.at(now) + MAX_SKEW < a.at(now))
        };
        if let Some(utc) = wall.filter(|utc| {
            state.trusted
                && CLOCK_RANGE.contains(&utc.as_secs())
                && reference.is_none_or(|a| a.at(now).abs_diff(*utc) <= MAX_SKEW)
                && self.anchor.is_none_or(|a| *utc >= a.utc || set_back(a))
        }) {
            // Keep the realtime fraction for second and minute boundaries,
            // including while continuing from this point on the monotonic clock.
            self.anchor = Some(Anchor { utc, observed: now });
            return Some(utc);
        }

        let utc = self
            .anchor
            .or(state.anchor)
            .map_or(Duration::ZERO, |anchor| {
                self.anchor = Some(anchor);
                anchor.at(now)
            });
        Some(utc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn from_json(mut state: Value, observed: Instant) -> StationTime {
        state["version"] = json!(1);
        state["sensors"] = json!({});
        StationTime::from_state(&StationState::decode(&state).unwrap(), observed)
    }

    const UTC: u64 = 1_797_336_000_875;

    #[test]
    fn follows_realtime_until_a_jump_then_recovers() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let state = from_json(json!({"now_ms": UTC - 900, "clock_trusted": true}), start);
        let mut clock = PanelClock::default();
        assert_eq!(clock.utc(Some(ms(UTC)), &state, start), Some(ms(UTC)));
        assert_eq!(
            clock.utc(Some(ms(UTC + 12_000)), &state, start + ms(124)),
            Some(ms(UTC + 124))
        );
        let untrusted = from_json(
            json!({"now_ms": UTC + 125, "clock_trusted": false}),
            start + ms(125),
        );
        assert_eq!(
            clock.utc(None, &untrusted, start + ms(125)),
            Some(ms(UTC + 125))
        );
        assert_eq!(
            clock.utc(Some(ms(UTC + 210)), &untrusted, start + ms(200)),
            Some(ms(UTC + 200))
        );
        let recovered = from_json(
            json!({"now_ms": UTC + 500, "clock_available": true, "clock_trusted": true}),
            start + ms(500),
        );
        assert_eq!(
            clock.utc(Some(ms(UTC + 603)), &recovered, start + ms(600)),
            Some(ms(UTC + 603))
        );
    }

    #[test]
    fn follows_the_station_when_it_sets_a_fast_clock_back() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let hour = 3_600_000;
        let fast = from_json(json!({"now_ms": UTC + hour, "clock_trusted": true}), start);
        let mut clock = PanelClock::default();
        let ahead = Some(ms(UTC + hour));
        assert_eq!(clock.utc(ahead, &fast, start), ahead);
        // Linux is already set, the station has not confirmed it yet.
        assert_eq!(
            clock.utc(Some(ms(UTC + 1000)), &fast, start + ms(1000)),
            Some(ms(UTC + hour + 1000))
        );
        let state = json!({"now_ms": UTC + 2000, "clock_trusted": true});
        let right = from_json(state, start + ms(2000));
        for later in [2000, 3000] {
            let utc = Some(ms(UTC + later));
            assert_eq!(clock.utc(utc, &right, start + ms(later)), utc);
        }
    }

    #[test]
    fn uses_station_time_if_the_panel_starts_after_a_reset() {
        let start = Instant::now();
        let ms = Duration::from_millis;
        let state = from_json(
            json!({"now_ms": UTC, "clock_available": true, "clock_trusted": false}),
            start,
        );
        let mut clock = PanelClock::default();
        assert_eq!(
            clock.utc(Some(Duration::ZERO), &state, start + ms(250)),
            Some(ms(UTC + 250))
        );
        assert_eq!(
            clock.utc(None, &state, start + ms(750)),
            Some(ms(UTC + 750))
        );
    }

    #[test]
    fn missing_trust_never_authorizes_wall_time() {
        let start = Instant::now();
        let state = from_json(json!({"now_ms": 0}), start);
        let mut clock = PanelClock::default();
        assert_eq!(
            clock.utc(Some(Duration::from_millis(UTC)), &state, start),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn holdover_keeps_the_manual_offset_and_night_boundary() {
        use air_display::{app::App, screen::Mode};

        let start = Instant::now();
        let ms = Duration::from_millis;
        let state = from_json(json!({"now_ms": UTC, "clock_trusted": false}), start);
        let mut clock = PanelClock::default();
        let mut nav = App::co2();
        let prefs = &mut nav.screen.prefs;
        prefs.clock.automatic = false;
        prefs.night = true;
        prefs.from = 23 * 60;
        prefs.to = 7 * 60;
        let offset = i64::from(prefs.clock.offset_min) * 60;
        prefs.correction = 23 * 3600 - 1 - (UTC as i64 / 1000 + offset).rem_euclid(86400);

        let mut tick = |elapsed| {
            let utc = clock
                .utc(Some(Duration::ZERO), &state, start + elapsed)
                .unwrap();
            nav.sync_display_time(Some(utc.as_secs() as i64));
            let seconds = (nav.screen.unix + offset).rem_euclid(86400) as u32;
            nav.screen.tick(elapsed, seconds, true);
            (nav.screen.next_deadline(elapsed, utc), nav.screen.mode)
        };
        assert_eq!(tick(ms(0)), (ms(125), Mode::Active));
        assert_eq!(tick(ms(125)), (ms(60_125), Mode::Active));
        assert_eq!(tick(ms(60_125)).1, Mode::Off);
    }

    #[test]
    fn cold_start_disables_night_until_the_station_has_time() {
        use air_display::{app::App, screen::Mode};

        let start = Instant::now();
        let ms = Duration::from_millis;
        let cold = from_json(
            json!({"now_ms": 0, "clock_available": false, "clock_trusted": false}),
            start,
        );
        let mut clock = PanelClock::default();
        let mut nav = App::co2();
        nav.screen.prefs.night = true;
        nav.screen.prefs.from = 23 * 60;
        nav.screen.prefs.to = 7 * 60;
        let unavailable = clock.utc(Some(ms(UTC)), &cold, start);
        assert_eq!(unavailable, None);
        nav.sync_display_time(None);
        nav.screen.tick(ms(0), 0, true);
        nav.screen.tick(ms(90_000), 0, true);
        assert_eq!(nav.screen.mode, Mode::Active);

        let recovered = from_json(
            json!({"now_ms": UTC, "clock_available": true, "clock_trusted": true}),
            start + ms(91_000),
        );
        let utc = clock.utc(Some(ms(UTC)), &recovered, start + ms(91_000));
        assert_eq!(utc, Some(ms(UTC)));
        nav.sync_display_time(utc.map(|utc| utc.as_secs() as i64));
        nav.screen.tick(ms(91_000), 0, true);
        assert_eq!(nav.screen.mode, Mode::Off);
    }
}
