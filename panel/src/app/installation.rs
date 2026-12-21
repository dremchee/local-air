//! The LCD is the sole confirmation surface for a signed USB first boot.
use crate::input::geometry::Area;
use crate::services::{
    diagnostics,
    installation::{self as service, Found, Outcome},
    ota::{Slot, BUSY},
};
use crate::{
    app::App,
    nav::{Contact, Page},
    screen::Mode,
    system::{self, Power},
    touch::Pointer,
    Result,
};
use serde_json::Value;
use std::{path::Path, thread, time::Duration};

const HIDE_FOR: Duration = Duration::from_secs(8);
pub(crate) const OVERLAY_TOP: f32 = 562.;
pub(crate) const ENTRY: Area = Area::new(30., 600., 660., 90.);
pub(crate) const PRIMARY: Area = Area::new(30., 494., 660., 90.);
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Phase {
    #[default]
    Hidden,
    Offer,
    Confirm,
    Restore,
    Installing,
    Returning,
    Restoring,
    Failed,
    RestoreFailed,
    Power,
    Done,
    RestartRequested,
    Restarting,
    RestartPower,
    RestartFailed,
    Offline,
}

#[derive(Default)]
pub struct Installation {
    pub phase: Phase,
    pub stock: bool,
    pub(crate) pulse: u8,
    pub(crate) press: Option<Contact>,
    pub(crate) drag: f32,
    hidden: Option<(Page, Duration)>,
    job: Option<thread::JoinHandle<Outcome>>,
    restart: Option<(Duration, Slot<'static>)>,
}

impl Installation {
    pub fn detect(&mut self) {
        let Some((stock, found)) = service::detect() else {
            return;
        };
        self.stock = stock;
        self.phase = match found {
            Found::Trial => Phase::Offer,
            Found::Installed => Phase::Done,
            Found::Incomplete => Phase::Hidden,
        };
    }
}

impl From<Outcome> for Phase {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Failed => Self::Failed,
            Outcome::Power => Self::Power,
            Outcome::Restoring => Self::Restoring,
            Outcome::RestoreFailed => Self::RestoreFailed,
            Outcome::Done => Self::Done,
            Outcome::Offline => Self::Offline,
        }
    }
}

impl App {
    // Called after the display preferences have been flushed. The existing
    // USB guard, not the LCD, stops the pair and verifies history before reboot.
    pub fn commit_install_restart(&mut self, saved: bool, now: Duration) -> bool {
        let dir = Path::new(".");
        if self.maintenance.installation.phase == Phase::RestartRequested {
            let ready = saved
                && self.can_shutdown
                && self.power == Power::Closed
                && self.navigation.page == Page::Installation
                && self.screen.mode == Mode::Active
                && service::restart_ready();
            self.maintenance.installation.phase = if !ready {
                Phase::RestartFailed
            } else if !diagnostics::powered() {
                Phase::RestartPower
            } else if let Some(slot) =
                Slot::claim(&BUSY).filter(|_| system::request_usb_restart(dir).is_ok())
            {
                self.maintenance.installation.restart = Some((now + Duration::from_secs(10), slot));
                self.power = Power::Waiting;
                Phase::Restarting
            } else {
                Phase::RestartFailed
            };
            return true;
        }

        // The guard polls every two seconds. Withdraw an unclaimed request
        // if the cable was unplugged, so reconnecting cannot trigger it later.
        if self
            .maintenance
            .installation
            .restart
            .as_ref()
            .is_some_and(|(deadline, _)| now >= *deadline)
        {
            self.maintenance.installation.restart = None;
            if system::usb_restart_timed_out(dir) {
                self.power = Power::Closed;
                self.maintenance.installation.phase = Phase::RestartFailed;
                return true;
            }
        }
        false
    }

    pub fn installation_visible(&self) -> bool {
        self.maintenance.installation.phase == Phase::Offer
            && !self.screen.prefs.setup_pending
            // Leave approval buttons reachable. A pending editor also needs
            // its own page to receive the result of a scan or a save.
            && self.connectivity.web.pending.is_none()
            && !(matches!(self.navigation.page, Page::Wifi(_)) && self.connectivity.wifi.busy())
            && !(matches!(self.navigation.page, Page::Weather(_)) && self.editors.weather.busy())
            && self.navigation.page != Page::Installation
            && !self.maintenance.installation
                .hidden
                .is_some_and(|(page, _)| page == self.navigation.page)
            && self.power == Power::Closed
            && self.screen.mode == Mode::Active
    }

    // Capture the entire contact before any editor can handle a key underneath.
    pub(crate) fn installation_input(&mut self, event: Pointer, now: Duration) -> bool {
        if let Some((_, deadline)) = &mut self.maintenance.installation.hidden {
            *deadline = now + HIDE_FOR;
        }
        let visible = self.installation_visible();
        let offer = &mut self.maintenance.installation;
        match event {
            Pointer::Down(p) if visible && p.y >= OVERLAY_TOP => {
                offer.press = Some(Contact::new(p, 0., false));
            }
            Pointer::Down(_) => return false,
            Pointer::Cancel => {
                if offer.press.take().is_none() {
                    return false;
                }
                offer.drag = 0.;
            }
            Pointer::Move(p) | Pointer::Up(p) => {
                let Some(mut press) = offer.press.take() else {
                    return false;
                };
                press.track(p, true, 12.);
                let dy = (p.y - press.start.y).max(0.);
                if matches!(event, Pointer::Move(_)) {
                    offer.drag = if press.scrolling { dy } else { 0. };
                    offer.press = Some(press);
                } else {
                    offer.drag = 0.;
                    if visible && press.scrolling && (dy >= 40. || p.y >= 712.) {
                        offer.hidden = Some((self.navigation.page, now + HIDE_FOR));
                    } else if visible
                        && !press.dragged
                        && ENTRY.contains(press.start)
                        && ENTRY.contains(p)
                    {
                        offer.phase = Phase::Confirm;
                        self.go_to(Page::Installation);
                    }
                }
            }
        }
        true
    }

    pub fn poll_installation(&mut self, now: Duration, get: fn(&str) -> Result<Value>) -> bool {
        use Phase::*;
        let reveal = self
            .maintenance
            .installation
            .hidden
            .is_some_and(|(page, deadline)| {
                page != self.navigation.page || (now >= deadline && !self.touching())
            });
        if reveal {
            self.maintenance.installation.hidden = None;
        }
        let visible = self.installation_visible();
        let install = &mut self.maintenance.installation;
        if visible {
            let frame = ((now.as_millis() / 100) % 18) as u8;
            let changed = frame != install.pulse;
            install.pulse = frame;
            return reveal || changed;
        }
        if install.job.as_ref().is_some_and(|job| job.is_finished()) {
            install.phase = install
                .job
                .take()
                .unwrap()
                .join()
                .map_or(Failed, Phase::from);
            return true;
        }
        if install.job.is_none() && matches!(install.phase, Installing | Returning) {
            let restore = install.phase == Returning;
            match thread::Builder::new()
                .name("usb-confirm".into())
                .spawn(move || service::run(restore, get))
            {
                Ok(job) => install.job = Some(job),
                Err(_) => install.phase = Failed,
            }
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests;
