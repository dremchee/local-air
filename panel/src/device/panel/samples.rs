//! Accept independent collector replies and apply the visible sample when due.
use super::{station_api::state, station_poll::StationPoll, StationTime};
use crate::{fs, Egui, Result};
use air_display::{app::live::Live, wifi_driver::Link};
use air_sensors::state::StationState;
use std::time::{Duration, Instant};

pub(super) struct Samples {
    live: Live,
    poll: StationPoll,
    pub time: StationTime,
    pub display_polls: u64,
    dirty: bool,
}

pub(super) struct SampleUpdate {
    pub changed: bool,
    pub clock_changed: bool,
}

impl Samples {
    pub fn new(live: Live, time: StationTime, start: Instant) -> Result<Self> {
        Ok(Self {
            live,
            time,
            poll: StationPoll::new(|| state().map_err(|e| e.to_string()), start)?,
            display_polls: 0,
            dirty: true,
        })
    }

    pub fn request(&mut self) {
        self.poll.start();
    }

    pub fn receive(&mut self, ui: &Egui, installed: bool) -> Result<Option<Duration>> {
        let Some(reply) = self.poll.take() else {
            return Ok(None);
        };
        match reply.state {
            Ok(s) => {
                let received = reply.started + reply.elapsed;
                self.time = StationTime::from_state(&s, received);
                let countdown = installed && ui.app.countdown_changed_state(&s);
                self.dirty |= self.live.receive(s, reply.started, countdown);
            }
            // Installed panels keep polling and let stale readings expire.
            // Their heartbeat stops advancing if the collector never recovers.
            Err(_) if installed || !self.poll.outage(Instant::now()) => (),
            // Boot and USB trials fail closed for their guards.
            Err(e) => return Err(e.into()),
        }
        Ok(Some(reply.elapsed))
    }

    pub fn apply(&mut self, ui: &mut Egui, settled: bool, installed: bool) -> SampleUpdate {
        // Channel expiration bypasses gesture settling without extending last_ok.
        let changed = self
            .live
            .apply(Instant::now(), settled || !ui.app.navigation.page.is_home());
        let mut clock_changed = false;
        if changed {
            let clock_unavailable = ui.app.screen.clock_unavailable;
            ui.app.observe_state(&self.live.snapshot);
            clock_changed = clock_unavailable != ui.app.screen.clock_unavailable;
            self.display_polls = self.live.snapshot.station_cycle().unwrap_or(0);
            ui.app.battery = fs::read_to_string("/sys/class/power_supply/battery/capacity")
                .ok()
                .and_then(|raw| crate::device::battery::capacity(&raw));
            if !installed {
                ui.app.set_link(Link::from_kernel(), Duration::ZERO);
            }
        }
        SampleUpdate {
            changed,
            clock_changed,
        }
    }

    pub fn snapshot(&self) -> &StationState {
        &self.live.snapshot
    }
    pub fn cycle(&self) -> Result<u64> {
        self.snapshot()
            .station_cycle()
            .ok_or_else(|| "missing station poll".into())
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.live.deadline
    }
    pub fn pending(&self) -> bool {
        self.live.pending
    }
    pub fn busy(&self) -> bool {
        self.poll.busy()
    }
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }
}
