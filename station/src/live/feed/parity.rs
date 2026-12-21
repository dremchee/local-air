//! The device feed and the simulator given the same observations. Both must
//! publish the same number, age and sample time at every moment.
use super::*;
use crate::simulation::{Channel, Sample as Recorded, Scenario, Simulation};

const ORIGIN: u64 = 1_797_336_000_000;
const LIVE: [(Sensor, usize); 4] = [
    (Sensor::Co2, CO2),
    (Sensor::Temperature, TEMPERATURE),
    (Sensor::Humidity, HUMIDITY),
    (Sensor::Tvoc, TVOC),
];

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// Replay `attempts` into both paths and compare them every 100 ms.
fn replay(
    attempts: &[(u64, Option<f32>)],
    trusted: bool,
    end: u64,
    mut check: impl FnMut(u64, Reading, Reading),
) {
    for (sensor, i) in LIVE {
        let start = Instant::now();
        let feed = Feed::default();
        let stamp = Stamp {
            ms: ORIGIN,
            trusted,
        };
        feed.tick(stamp, empty("", Status::Disabled), start, None);
        let mut simulated = Channel::new(sensor, 2000, 0);
        let mut left = attempts.iter().peekable();
        let mut failures = 0;
        for now in (attempts[0].0..=end).step_by(100) {
            while let Some(&(at, value)) = left.next_if(|a| a.0 <= now) {
                failures = if value.is_some() { 0 } else { failures + 1 };
                feed.sample(
                    i,
                    start + ms(at),
                    Sample {
                        value,
                        raw: value.map(|v| v + 1.),
                        failures,
                        remaining_ms: 0,
                        progress: Progress::Ready,
                    },
                );
                simulated.record(
                    at,
                    value
                        .map(|value| Recorded {
                            raw: value + 1.,
                            value,
                        })
                        .ok_or("sensor_read"),
                );
            }
            let state = *feed.0.lock().unwrap();
            let live = state.snapshot(start + ms(now)).sensors.get(sensor);
            let mut replayed = simulated.reading(now, now);
            // The simulator counts time from zero, the device from the epoch.
            replayed.sampled_ms = replayed.sampled_ms.filter(|_| trusted).map(|t| ORIGIN + t);
            let context = format!("{} at {now} ms", sensor.key());
            assert_eq!(live.unit, replayed.unit, "{context}");
            assert_eq!(live.value, replayed.value, "{context}");
            assert_eq!(live.raw, replayed.raw, "{context}");
            assert_eq!(live.age_ms, replayed.age_ms, "{context}");
            assert_eq!(live.sampled_ms, replayed.sampled_ms, "{context}");
            assert_eq!(live.polls, replayed.polls, "{context}");
            assert_eq!(live.failures, replayed.failures, "{context}");
            assert_eq!(live.stale_after_ms, replayed.stale_after_ms);
            assert_eq!(
                live.fresh_value(live.age_ms),
                replayed.fresh_value(replayed.age_ms),
                "{context}"
            );
            check(now, live, replayed);
        }
    }
}

#[test]
fn failures_expiry_and_recovery_match_with_and_without_a_trusted_clock() {
    let attempts = [
        (1000, Some(21.)),
        (3000, Some(22.)),
        (5000, None),
        (7000, None),
        (9000, None),
        (11_000, None),
        (13_000, None),
        (15_000, None),
        (17_000, Some(23.)),
        (19_000, None),
        (21_000, Some(24.)),
    ];
    for trusted in [true, false] {
        replay(&attempts, trusted, 22_000, |now, live, simulated| {
            let expected = match now {
                ..9000 | 17_000.. => (Status::Collecting, Status::Collecting),
                // Documented difference: after the age limit the device calls
                // failed reads a fault. The simulator follows the stock count
                // of six and shows an expired sample first.
                9000..15_000 => (Status::Abnormal, Status::Stale),
                _ => (Status::Abnormal, Status::Abnormal),
            };
            assert_eq!((live.status, simulated.status), expected, "{now} ms");
        });
    }
}

#[test]
fn a_reader_that_stops_expires_at_the_same_moment() {
    let attempts = [(1000, Some(21.)), (3000, Some(0.)), (12_000, Some(23.))];
    replay(&attempts, true, 13_000, |now, live, simulated| {
        let expected = if (9000..12_000).contains(&now) {
            Status::Stale
        } else {
            Status::Collecting
        };
        assert_eq!((live.status, simulated.status), (expected, expected));
    });
}

#[test]
fn misses_before_the_first_value_never_show_a_number() {
    let misses: Vec<_> = (1..=16).map(|n| (n * 2000, None)).collect();
    replay(&misses, true, 32_000, |now, live, simulated| {
        // Documented difference: six misses on the device, 30 s in the simulator.
        let fault = |after| {
            if now >= after {
                Status::Abnormal
            } else {
                Status::Preparing
            }
        };
        assert_eq!(
            (live.status, simulated.status),
            (fault(12_000), fault(30_000)),
            "{now} ms"
        );
    });
}

#[test]
fn tvoc_warm_up_reports_the_same_countdown() {
    for (scenario, total) in [(Scenario::Cold, 14_400_000), (Scenario::Restart, 720_000)] {
        let mut simulation = Simulation::new(scenario, false);
        for now in [0, 2000, total / 2, total - 1] {
            let left = ms(total - now);
            let progress = match scenario {
                Scenario::Cold => Progress::Initializing(left),
                _ => Progress::Preparing {
                    left,
                    total: ms(total),
                },
            };
            let feed = Feed::default();
            let at = Instant::now();
            feed.sample(
                TVOC,
                at,
                Sample {
                    value: None,
                    raw: None,
                    failures: 0,
                    remaining_ms: remaining(progress),
                    progress,
                },
            );
            let state = *feed.0.lock().unwrap();
            let live = state.snapshot(at).sensors.tvoc;
            let simulated = simulation.advance_to(now).sensors.tvoc;
            for r in [live, simulated] {
                assert_eq!((r.value, r.raw, r.age_ms), (None, None, None));
                assert_eq!((r.remaining_ms, r.startup_ms), (total - now, Some(total)));
            }
            assert_eq!(live.status, simulated.status);
        }
    }
}
