//! Station time, including autonomous starts without a usable RTC. Calendar discontinuities must not
//! stop the sensors or advance SQLite's retention window.
mod internet;
mod policy;
mod recovery;
mod rtc;
mod sntp;
pub(super) use recovery::Recovery;

use crate::history::archive::Archive;
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub(super) struct Stamp {
    pub ms: u64,
    pub trusted: bool,
}

impl Stamp {
    pub fn confirmed(ms: u64) -> Self {
        Self { ms, trusted: true }
    }

    pub fn persisted(self) -> Option<u64> {
        self.trusted.then_some(self.ms)
    }
}

#[derive(Clone, Copy)]
pub(super) struct SyncReport {
    pub status: &'static str,
    pub source: Option<&'static str>,
    pub error: Option<&'static str>,
    pub rtc_saved: Option<bool>,
}

pub(super) enum Boot {
    Strict,
    Appliance { rtc_failed: bool },
}

#[derive(Clone, Copy)]
struct Anchor {
    ms: u64,
    tick: u64,
}

impl Anchor {
    fn agrees(self, tick: u64, ms: u64) -> bool {
        tick >= self.tick && ms.abs_diff(self.expected(tick)) <= 250
    }

    fn advances(self, tick: u64, ms: u64) -> bool {
        ms > self.ms && tick > self.tick && self.agrees(tick, ms)
    }

    fn expected(self, tick: u64) -> u64 {
        self.ms.saturating_add(tick - self.tick)
    }
}

enum Reference {
    Waiting {
        rejected: Option<u64>,
        candidate: Option<Anchor>,
        unstable: bool,
    },
    Known(Anchor),
}

pub(super) struct Clock {
    pub origin: Instant,
    reference: Reference,
    trusted: bool,
    // First and latest reading of an unconfirmed but steady new time line.
    step: Option<(Anchor, Anchor)>,
    // A network time too far from the clock to be used without a second one.
    offer: Option<Anchor>,
}

/// Same six-second tolerance as archive boundary selection.
const TOLERANCE: u64 = 6000;

/// A lasting step, such as ntpd correcting RTC drift, must agree with the
/// monotonic clock for this long before it can date history again.
const RESYNC_MS: u64 = 300_000;

impl Clock {
    pub fn new(ms: u64) -> Self {
        Self {
            origin: Instant::now(),
            reference: Reference::Known(Anchor { ms, tick: 0 }),
            trusted: true,
            step: None,
            offer: None,
        }
    }

    pub fn start(db: &Archive, wall: Option<u64>, mode: &Boot) -> Option<Self> {
        if !matches!(mode, Boot::Appliance { rtc_failed: true }) {
            if let Some(ms) = wall.filter(|&t| db.boot_clock_valid(t)) {
                return Some(Self::new(ms));
            }
        }
        match mode {
            Boot::Strict => None,
            Boot::Appliance { .. } => Some(Self {
                origin: Instant::now(),
                reference: Reference::Waiting {
                    rejected: wall,
                    candidate: None,
                    unstable: false,
                },
                trusted: false,
                step: None,
                offer: None,
            }),
        }
    }

    // Give a possible external correction one cycle to prove itself. If
    // successive samples disagree, keep watching them without indefinitely
    // suppressing manual recovery or a verified pair of network replies.
    fn can_recover(&self) -> bool {
        matches!(
            self.reference,
            Reference::Waiting {
                candidate: None,
                ..
            } | Reference::Waiting { unstable: true, .. }
        )
    }

    pub fn confirmed_seconds(&self) -> Option<u64> {
        match self.reference {
            Reference::Known(a) if self.trusted => Some(a.ms / 1000),
            _ => None,
        }
    }

    pub fn sample(&mut self, archive: &Archive, tick: u64, wall: Option<u64>) -> Stamp {
        let reading = wall.filter(|&ms| archive.clock_valid(ms));
        let (expected, accepted) = match &mut self.reference {
            Reference::Waiting {
                rejected,
                candidate,
                unstable,
            } => {
                // A failed RTC can leave a plausible, ticking default date.
                // Require a correction and two consistent polls before dating
                // anything. Even a stable but implausibly distant date needs
                // explicit confirmation through the recovery path.
                let next = reading.filter(|&ms| {
                    archive.boot_clock_valid(ms)
                        && rejected.is_none_or(|t| ms.abs_diff(t.saturating_add(tick)) > 250)
                });
                let stable =
                    next.filter(|&ms| candidate.is_some_and(|prev| prev.advances(tick, ms)));
                *unstable = candidate.is_some() && stable.is_none();
                *candidate = next.map(|ms| Anchor { ms, tick });
                (0, stable)
            }
            Reference::Known(anchor) => {
                let expected = anchor.expected(tick);
                let anchor = *anchor;
                let near =
                    reading.filter(|&ms| ms > anchor.ms && ms.abs_diff(expected) <= TOLERANCE);
                let accepted = match near {
                    Some(ms) => {
                        self.step = None;
                        Some(ms)
                    }
                    None => self.settled(archive, anchor, tick, reading),
                };
                (expected, accepted)
            }
        };
        self.finish(tick, expected, accepted)
    }

    /// Take a large correction that the network confirmed twice and Linux read
    /// back. A clock that was ahead has already dated later samples. It waits
    /// until the time has passed them, as after any other step.
    fn corrected(&mut self, archive: &Archive, tick: u64, ms: u64) -> Option<Stamp> {
        let Reference::Known(anchor) = self.reference else {
            return None;
        };
        let expected = anchor.expected(tick);
        if ms.abs_diff(expected) <= TOLERANCE || ms <= anchor.ms || !archive.clock_valid(ms) {
            return None;
        }
        self.step = None;
        self.offer = None;
        air_journal::report!(
            "station clock corrected offset_ms={}",
            ms as i128 - expected as i128
        );
        Some(self.finish(tick, expected, Some(ms)))
    }

    /// Any gap, invalid date or disagreement restarts the run, so a transient
    /// jump is never dated. The new line must also pass the startup check.
    fn settled(
        &mut self,
        archive: &Archive,
        anchor: Anchor,
        tick: u64,
        reading: Option<u64>,
    ) -> Option<u64> {
        let Some(ms) = reading.filter(|&ms| ms > anchor.ms && archive.boot_clock_valid(ms)) else {
            self.step = None;
            return None;
        };
        let first = match self.step {
            Some((first, last)) if last.advances(tick, ms) => first,
            _ => Anchor { ms, tick },
        };
        self.step = Some((first, Anchor { ms, tick }));
        if tick - first.tick < RESYNC_MS {
            return None;
        }
        self.step = None;
        air_journal::report!(
            "station clock step accepted offset_ms={}",
            ms as i128 - anchor.expected(tick) as i128
        );
        Some(ms)
    }

    fn finish(&mut self, tick: u64, expected: u64, accepted: Option<u64>) -> Stamp {
        if self.trusted != accepted.is_some() {
            self.trusted = accepted.is_some();
            air_journal::report!("station clock_trusted={}", self.trusted);
        }
        if let Some(ms) = accepted {
            self.reference = Reference::Known(Anchor { ms, tick });
            Stamp::confirmed(ms)
        } else {
            Stamp {
                ms: expected,
                trusted: false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plausible_boot_date_cannot_expire_the_whole_archive() {
        crate::supervisor::shutdown::fixture("rtc-future", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            const GAP: u64 = 31 * 86_400_000;
            let file = dir.join("history.sqlite3");
            let mut db = Archive::open(&file).unwrap();
            let mode = Boot::Appliance { rtc_failed: false };
            assert!(Clock::start(&db, Some(T + GAP), &mode)
                .unwrap()
                .confirmed_seconds()
                .is_some());
            db.accept(T, [Some(630.), None, None, None]).unwrap();
            drop(db);
            let db = Archive::open(&file).unwrap();
            assert!(Clock::start(&db, Some(T + GAP - 1), &mode)
                .unwrap()
                .confirmed_seconds()
                .is_some());
            let mut clock = Clock::start(&db, Some(T + GAP), &mode).unwrap();
            assert_eq!(clock.confirmed_seconds(), None);
            assert!(Clock::start(&db, Some(T + GAP), &Boot::Strict).is_none());
            // A stable far-future value after an initially missing clock is no
            // stronger evidence than the same value seen on the first read.
            let mut missing = Clock::start(&db, None, &mode).unwrap();
            for tick in (2000..=120000).step_by(2000) {
                assert!(missing
                    .sample(&db, tick, Some(T + GAP + tick))
                    .persisted()
                    .is_none());
                assert!(clock
                    .sample(&db, tick, Some(T + GAP + tick))
                    .persisted()
                    .is_none());
            }
            assert!(clock
                .sample(&db, 122000, Some(T + 122000))
                .persisted()
                .is_none());
            assert_eq!(
                clock.sample(&db, 124000, Some(T + 124000)).persisted(),
                Some(T + 124000)
            );
        });
    }
    #[test]
    fn lasting_step_is_dated_only_after_five_steady_minutes() {
        crate::supervisor::shutdown::fixture("clock-step", |_, dir| {
            const T: u64 = 1_797_336_000_000;
            let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            db.accept(T, [Some(630.), None, None, None]).unwrap();
            let mut clock = Clock::new(T);
            let at = |clock: &mut Clock, tick, wall| clock.sample(&db, tick, wall).persisted();
            assert_eq!(at(&mut clock, 2000, Some(T + 2000)), Some(T + 2000));
            // A two-minute jump that returns to the old line is never dated.
            let jump = 90_000;
            for tick in (4000..=120_000).step_by(2000) {
                assert_eq!(at(&mut clock, tick, Some(T + jump + tick)), None);
            }
            assert_eq!(
                at(&mut clock, 122_000, Some(T + 122_000)),
                Some(T + 122_000)
            );
            // A gap or a disagreeing reading restarts the five-minute run.
            let mut tick = 122_000;
            for wall in [None, Some(T + 2 * jump)] {
                for _ in 0..100 {
                    tick += 2000;
                    assert_eq!(at(&mut clock, tick, Some(T + jump + tick)), None);
                }
                tick += 2000;
                assert_eq!(at(&mut clock, tick, wall), None);
            }
            let first = tick + 2000;
            while tick + 2000 < first + RESYNC_MS {
                tick += 2000;
                assert_eq!(at(&mut clock, tick, Some(T + jump + tick)), None);
            }
            tick += 2000;
            assert_eq!(
                at(&mut clock, tick, Some(T + jump + tick)),
                Some(T + jump + tick)
            );
            assert_eq!(
                at(&mut clock, tick + 2000, Some(T + jump + tick + 2000)),
                Some(T + jump + tick + 2000)
            );
            // A steady date beyond the retention window still needs a restart or panel.
            let far = 40 * 86_400_000;
            let base = tick + 2000;
            for tick in (base + 2000..base + 2 * RESYNC_MS).step_by(2000) {
                assert_eq!(at(&mut clock, tick, Some(T + far + tick)), None);
            }
        });
    }
}
