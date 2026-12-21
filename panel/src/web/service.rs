//! The saved switch and the lifetime of a particular Wi-Fi address are independent.
use super::{wlan_address, Access, Server};
use crate::app::App;
use serde_json::Value;
use std::{
    net::SocketAddrV4,
    path::Path,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Service {
    listener: Option<(SocketAddrV4, Server)>,
    next_check: Option<Instant>,
}

impl Service {
    pub fn poll(
        &mut self,
        app: &mut App,
        ui: &mut crate::Egui,
        dir: &Path,
        health: fn() -> Value,
        get: fn(&str) -> crate::Result<Value>,
        save: impl FnMut(&mut App) -> bool,
    ) -> bool {
        let changed = self.reconcile(app, dir, health, Instant::now(), || {
            wlan_address().ok().map(|ip| SocketAddrV4::new(ip, 80))
        });
        let check = ui.package_check();
        let redraw = self.listener.as_ref().is_some_and(|(_, s)| {
            let redraw = s.poll(app, dir, save, &check);
            s.sync_history(app, get);
            redraw
        });
        changed || redraw
    }

    /// Readable while a web request waits for the LCD loop.
    pub fn wake(&self) -> Option<std::os::fd::BorrowedFd<'_>> {
        self.listener.as_ref().map(|(_, server)| server.wake())
    }

    fn close(&mut self, nav: &mut App) {
        self.listener = None;
        nav.connectivity.web.approve(false);
        nav.connectivity.web = Access::default();
    }

    pub(super) fn reconcile(
        &mut self,
        nav: &mut App,
        dir: &Path,
        health: fn() -> Value,
        now: Instant,
        probe: impl FnOnce() -> Option<SocketAddrV4>,
    ) -> bool {
        if !nav.screen.prefs.web_enabled || nav.screen.prefs.setup_pending {
            if self.next_check.take().is_none() {
                return false;
            }
            self.close(nav);
            return true;
        }
        if self.next_check.is_some_and(|when| now < when)
            && !self.listener.as_ref().is_some_and(|(_, s)| s.finished())
        {
            return false;
        }
        let address = probe();
        self.next_check = Some(now + Duration::from_secs(3));
        if let Some(bind) = address {
            if self
                .listener
                .as_ref()
                .is_some_and(|(active, server)| *active == bind && !server.finished())
            {
                self.next_check = Some(now + Duration::from_secs(15));
                return false;
            }
        }
        let had_server = self.listener.is_some();
        let failed = nav.connectivity.web.failed;
        self.close(nav);
        if let Some(bind) = address {
            match Server::start(nav, bind, dir, health) {
                Ok(server) => {
                    self.listener = Some((bind, server));
                    self.next_check = Some(now + Duration::from_secs(15));
                    return true;
                }
                Err(_) => nav.connectivity.web.failed = true,
            }
        }
        had_server || failed != nav.connectivity.web.failed
    }
}
