//! Open and close the Wi-Fi page, apply driver replies and route its touches.
use super::*;

impl App {
    pub fn open_wifi(&mut self) {
        self.close_wifi();
        self.navigation.page = Page::Wifi(View::List);
        if self.screen.prefs.setup_pending {
            self.connectivity.wifi.setup = Some(SetupScan {
                delays: &[1, 3, 6],
                ready_at: Duration::ZERO,
            });
        }
        if !self.connectivity.wifi.busy() {
            self.connectivity.wifi.send(Command::Scan)
        }
    }

    pub fn close_wifi(&mut self) {
        let sent = self.connectivity.wifi.busy() && self.connectivity.wifi.queued.is_none();
        if let Some(Command::Connect { password, .. }) = self.connectivity.wifi.queued.take() {
            password.into_bytes().fill(0);
        }
        self.connectivity.wifi = Editor {
            read_only: self.connectivity.wifi.read_only,
            ..Editor::default()
        };
        // Drain an older terminal reply before scanning again. Never let it
        // change a newly opened page or authorize an unrelated action.
        if sent {
            self.connectivity.wifi.pending = Some(Pending::Discard)
        }
        if matches!(self.navigation.page, Page::Wifi(_)) {
            if self.screen.prefs.setup_pending {
                self.navigation.step_back(Page::Language);
            } else {
                self.navigation.go_back(Page::Quick);
            }
        }
    }

    pub fn wifi_status_visible(&self) -> bool {
        matches!(self.navigation.page, Page::Wifi(View::List | View::Details))
            && !self.connectivity.wifi.busy()
            && !self.connectivity.wifi.networks.is_empty()
    }

    /// Passive observations never initiate a scan, join, or address renewal.
    pub fn update_wifi_status(&mut self, sample: &crate::services::wifi::Observation) -> bool {
        if !self.wifi_status_visible() {
            return false;
        }
        use crate::services::wifi::{Association, Link};
        let (ssid, missing) = match (&sample.association, sample.link) {
            (Association::Connected(ssid), Link::NoAddress) => (Some(ssid), true),
            (Association::Connected(ssid), Link::Online(_)) => (Some(ssid), false),
            (Association::Disconnected, Link::Offline) => (None, false),
            // An in-progress scan or a carrier reading cannot identify an SSID.
            _ => return false,
        };
        let e = &mut self.connectivity.wifi;
        let bounds = e.list_bounds();
        let mut changed = false;
        for network in &mut e.networks {
            let connected = Some(&network.ssid) == ssid;
            if connected != network.connected {
                // A row that previously opened Details might now start a
                // connection. Do not change the meaning of an active press.
                if self.navigation.page == Page::Wifi(View::List) {
                    if let Some(c) = e
                        .contact
                        .as_mut()
                        .filter(|c| c.start.y < bounds.bottom() && bounds.contains(c.start))
                    {
                        c.stopped = true;
                    }
                }
                network.connected = connected;
                changed = true;
            }
            if network.no_address != (connected && missing) {
                network.no_address = connected && missing;
                changed = true;
            }
            let address = sample.address.filter(|_| connected && !missing);
            if network.address != address && (address.is_some() || !connected || missing) {
                network.address = address;
                changed = true;
            }
        }
        if self.navigation.page == Page::Wifi(View::Details) {
            let connected = Some(&e.selected.ssid) == ssid;
            changed |= e.selected.connected != connected
                || e.selected.no_address != (connected && missing);
            e.selected.connected = connected;
            e.selected.no_address = connected && missing;
            let address = sample.address.filter(|_| connected && !missing);
            if e.selected.address != address && (address.is_some() || !connected || missing) {
                e.selected.address = address;
                changed = true;
            }
        }
        changed
    }

    pub fn wifi_reply(&mut self, event: Event) -> bool {
        let e = &mut self.connectivity.wifi;
        let Some(pending) = e.pending.take() else {
            return false;
        };
        e.queued = None;
        let background = pending == Pending::WebScan;
        if !background && !matches!(self.navigation.page, Page::Wifi(_)) {
            return false;
        }
        // A press on the fixed footer may span a scan reply, unlike a
        // press on a changing network row.
        let held = e.contact.filter(|c| {
            self.screen.prefs.setup_pending
                && matches!(pending, Pending::Scan | Pending::Discard)
                && !c.dragged
                && !c.stopped
                && settings::FOOTER.contains(c.start)
        });
        let pull = e.pull.take();
        let scroll = e.scroll;
        e.cancel();
        e.contact = held;
        if pending == Pending::Scan && e.retry_startup_scan(&event) {
            return true;
        }
        match (pending, event) {
            (Pending::Discard, _) => e.send(Command::Scan),
            (Pending::Scan | Pending::WebScan, Event::Networks(mut networks)) => {
                networks.retain(|n| {
                    (1..=32).contains(&n.ssid.len()) && !n.ssid.chars().any(char::is_control)
                });
                if e.setup.is_some() {
                    networks.sort_by_key(|n| (n.away, !n.connected, !n.saved));
                } else {
                    networks.sort_by_key(|n| n.away);
                }
                e.networks = networks;
                if let Some(mut pull) = pull {
                    pull.finish(self.navigation.motion.now.max(e.motion.now));
                    e.pull = Some(pull);
                    e.scroll = scroll;
                } else {
                    e.scroll = e.scroll.clamp(0., e.limit());
                }
                if !background {
                    self.reply_page(Page::Wifi(View::List), true);
                }
            }
            (Pending::WebScan, reply) => {
                e.failure = Some(match reply {
                    Event::Error(f) => f,
                    _ => Failure::Unavailable,
                });
            }
            (Pending::Join, Event::Connected) if self.screen.prefs.setup_pending => {
                self.guide_location();
            }
            (Pending::Scan, Event::Error(f)) if self.screen.prefs.setup_pending => {
                // A failed scan must leave Skip accessible even with no adapter.
                e.networks.clear();
                e.selected = Network::default();
                e.failure = Some(f);
                e.scroll = 0.;
                self.reply_page(Page::Wifi(View::List), true);
            }
            (Pending::Join, Event::Connected) | (Pending::Forget, Event::Forgotten) => {
                e.selected = Network::default();
                e.hidden = false;
                e.scroll = 0.;
                e.send(Command::Scan);
                self.reply_page(Page::Wifi(View::List), true);
            }
            (_, response) => {
                let error = match response {
                    _ if pending == Pending::Forget => Failure::Forget,
                    Event::Error(f) => f,
                    _ => Failure::Unavailable,
                };
                if pending == Pending::Scan {
                    e.selected = Network::default();
                    e.hidden = false;
                }
                e.failure = Some(error);
                self.reply_page(Page::Wifi(View::Error), false);
            }
        }
        matches!(self.navigation.page, Page::Wifi(_))
    }

    fn wifi_back(&mut self, view: View) -> bool {
        if view == View::List {
            self.close_wifi();
            return true;
        }
        let e = &mut self.connectivity.wifi;
        if e.busy() {
            return false;
        }
        let parent = match view {
            View::Details if e.details_page() => View::List,
            View::Security => View::Name,
            View::Password if e.hidden => View::Security,
            View::Name | View::Password => View::List,
            _ => return false,
        };
        e.keyboard = Keyboard::default();
        if parent == View::Name {
            e.keyboard.preset(&e.selected.ssid, 32);
            e.keyboard
                .configure(self.screen.prefs.locale, self.editors.english_input);
        }
        self.navigation.step_back(Page::Wifi(parent));
        true
    }

    pub(crate) fn wifi_input(&mut self, view: View, event: Pointer, now: Duration) -> bool {
        let e = &mut self.connectivity.wifi;
        let pos = match event {
            Pointer::Cancel => {
                e.cancel();
                e.keyboard.reveal = false;
                return true;
            }
            Pointer::Down(p) => {
                let footer =
                    view == View::List && e.setup.is_some() && settings::FOOTER.contains(p);
                let stopped = !footer
                    && (e.motion.down(now, e.scroll) || (e.pull.is_some() && p.y >= settings::TOP));
                e.contact = Some(Contact::new(p, e.scroll, stopped));
                let key = matches!(view, View::Name | View::Password);
                return e.keyboard.preview(key.then_some((p, p))) || stopped;
            }
            Pointer::Up(p) | Pointer::Move(p) => p,
        };
        let Some(mut contact) = e.contact.take() else {
            return false;
        };
        let start = contact.start;
        let release = matches!(event, Pointer::Up(_));
        let list = view == View::List
            && start.y >= settings::TOP
            && start.y < e.list_bounds().bottom()
            && !e.busy();
        contact.track(pos, list, 20.);
        if !release {
            e.contact = Some(contact);
        } else if contact.back(self.navigation.page, pos) {
            return self.wifi_back(view);
        }
        let key = matches!(view, View::Name | View::Password);
        let preview = e
            .keyboard
            .preview((key && !contact.dragged && !release).then_some((start, pos)));
        if contact.scrolling && list {
            // A re-grab starts at the displayed offset. A tap during
            // the return is consumed and cannot select a moving network.
            let displayed = e.scroll.min(0.);
            e.pull = None;
            let raw = contact.scroll - (pos.y - start.y);
            if raw < 0. {
                e.scroll = raw.max(-180.);
                e.motion.track_pull(now, e.scroll, release);
                if release {
                    let scan = e.scroll <= -2. * REFRESH_ROW;
                    // Up can be the first event with displacement. Do not
                    // jump to a position the user never saw while holding.
                    e.scroll = displayed;
                    if scan || displayed < 0. {
                        e.pull = Some(Pull::released(displayed, now, scan));
                    }
                    if scan {
                        e.send(Command::Scan);
                    }
                }
            } else {
                e.scroll = e.motion.scroll_list(now, raw, e.limit(), release, false);
            }
            return true;
        }
        if contact.dragged || contact.stopped || !release {
            return !key || preview;
        }
        if self.screen.prefs.setup_pending && view == View::List {
            if (!e.busy() || e.scanning()) && settings::footer_tapped(start, pos) {
                self.guide_location();
                return true;
            }
            if e.failed_scan() {
                if RETRY_SCAN.contains(start) && RETRY_SCAN.contains(pos) {
                    e.send(Command::Scan);
                }
                return true;
            }
        }
        let old_language = e.keyboard.language;
        let next = e.tap(view, start, pos, &mut self.navigation.motion);
        if next == View::Name && next != view {
            e.keyboard
                .configure(self.screen.prefs.locale, self.editors.english_input);
        } else if next == View::Name && old_language != e.keyboard.language {
            self.editors.english_input = e.keyboard.language == Layout::En;
        }
        if next == View::List && !e.busy() && e.failed_scan() {
            self.close_wifi();
            return true;
        }
        // OK, Cancel and Retry can all dismiss a dialog. Opening a
        // confirmation from either Details or Error is a forward step.
        if next == View::List || view == View::Confirm {
            self.navigation.step_back(Page::Wifi(next));
        } else {
            self.navigation.page = Page::Wifi(next);
        }
        true
    }
}
