//! Estimate a recent, sustained light level without chasing individual BH1721 steps.
use std::{collections::VecDeque, time::Duration};

pub(super) const SAMPLE: Duration = Duration::from_millis(200);
const WINDOW: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reaction {
    Focus,
    Wink,
}

#[derive(Default)]
pub(super) struct Shadow {
    last: Option<Duration>,
    samples: VecDeque<(Duration, u32)>,
    mild: u8,
    deep: u8,
    pub(super) baseline: Option<u32>,
}

impl Shadow {
    pub(super) fn poll(
        &mut self,
        now: Duration,
        read: impl FnOnce() -> Option<u32>,
    ) -> Option<Reaction> {
        if let Some(last) = self.last {
            let gap = now.saturating_sub(last);
            if gap < SAMPLE {
                return None;
            }
            if gap > SAMPLE * 3 {
                *self = Self::default();
            }
        }
        let Some(lux) = read() else {
            *self = Self {
                last: Some(now),
                ..Default::default()
            };
            return None;
        };
        self.last = Some(now);
        while self
            .samples
            .front()
            .is_some_and(|(at, _)| now.saturating_sub(*at) > WINDOW)
        {
            self.samples.pop_front();
        }
        self.samples.push_back((now, lux));

        // Use the brightest level sustained for three polls. A passing shadow
        // leaves that reference intact, but a permanent change ages out.
        self.baseline = self
            .samples
            .make_contiguous()
            .windows(3)
            .map(|w| w[0].1.min(w[1].1).min(w[2].1))
            .max();
        let base = self.baseline?;
        let drop = base.saturating_sub(lux);
        // A single lux can be a large fraction of a dim room. Allow a
        // sustained small dip to attract attention, never to trigger a wink.
        let deep = drop >= 2.max(base.div_ceil(4));
        let mild = base >= 4 && u64::from(drop) * 100 >= u64::from(base) * 15;
        self.deep = if deep { self.deep.saturating_add(1) } else { 0 };
        self.mild = if mild { self.mild.saturating_add(1) } else { 0 };
        if self.deep == 3 {
            Some(Reaction::Wink)
        } else if self.mild == 7 && !deep {
            Some(Reaction::Focus)
        } else {
            None
        }
    }
}
