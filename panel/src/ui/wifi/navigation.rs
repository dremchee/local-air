//! Open and close the Wi-Fi page, apply driver replies and route its touches.
use super::*;

impl Navigation {
    pub fn open_wifi(&mut self) {
        self.close_wifi();
        self.page = Page::Wifi(View::List);
        if !self.wifi.busy() {
            self.wifi.send(Command::Scan)
        }
    }

    pub fn close_wifi(&mut self) {
        let sent = self.wifi.busy() && self.wifi.queued.is_none();
        if let Some(Command::Connect { password, .. }) = self.wifi.queued.take() {
            password.into_bytes().fill(0);
        }
        self.wifi = Editor {
            read_only: self.wifi.read_only,
            ..Editor::default()
        };
        // Drain an older terminal reply before scanning again. Never let it
        // change a newly opened page or authorize an unrelated action.
        if sent {
            self.wifi.pending = Some(Pending::Discard)
        }
        if matches!(self.page, Page::Wifi(_)) {
            if self.screen.prefs.setup_pending {
                self.step_back(Page::Language);
            } else {
                self.go_back(Page::Quick);
            }
        }
    }

    pub fn wifi_status_visible(&self) -> bool {
        matches!(self.page, Page::Wifi(View::List | View::Details))
            && !self.wifi.busy()
            && !self.wifi.networks.is_empty()
    }

    /// Passive observations never initiate a scan, join, or address renewal.
    pub fn update_wifi_status(&mut self, sample: &driver::Observation) -> bool {
        if !self.wifi_status_visible() {
            return false;
        }
        use driver::{Association, Link};
        let (ssid, missing) = match (&sample.association, sample.link) {
            (Association::Connected(ssid), Link::NoAddress) => (Some(ssid), true),
            (Association::Connected(ssid), Link::Online(_)) => (Some(ssid), false),
            (Association::Disconnected, Link::Offline) => (None, false),
            // An in-progress scan or a carrier reading cannot identify an SSID.
            _ => return false,
        };
        let e = &mut self.wifi;
        let mut changed = false;
        for network in &mut e.networks {
            let connected = Some(&network.ssid) == ssid;
            if connected != network.connected {
                // A row that previously opened Details might now start a
                // connection. Do not change the meaning of an active press.
                if self.page == Page::Wifi(View::List)
                    && e.contact.is_some_and(|(p, _)| settings::LIST.contains(p))
                {
                    e.stopped = true;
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
        if self.page == Page::Wifi(View::Details) {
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
        let e = &mut self.wifi;
        let Some(pending) = e.pending.take() else {
            return false;
        };
        e.queued = None;
        let background = pending == Pending::WebScan;
        if !background && !matches!(self.page, Page::Wifi(_)) {
            return false;
        }
        // The guide header is unchanged when a scan completes. A press on
        // Skip may span the reply, unlike a press on a changing network row.
        let skip = settings::guide_skip(self.screen.prefs.locale);
        let held = e.contact.filter(|(start, _)| {
            self.screen.prefs.setup_pending
                && matches!(pending, Pending::Scan | Pending::Discard)
                && !e.dragged
                && !e.stopped
                && skip.contains(*start)
        });
        let pull = e.pull.take();
        let scroll = e.scroll;
        e.cancel();
        e.contact = held;
        match (pending, event) {
            (Pending::Discard, _) => e.send(Command::Scan),
            (Pending::Scan | Pending::WebScan, Event::Networks(mut networks)) => {
                networks.retain(|n| {
                    (1..=32).contains(&n.ssid.len()) && !n.ssid.chars().any(char::is_control)
                });
                networks.sort_by_key(|n| n.away);
                e.networks = networks;
                if let Some(mut pull) = pull {
                    pull.finish(self.motion.now.max(e.motion.now));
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
                self.finish_guide();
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
        matches!(self.page, Page::Wifi(_))
    }

    pub(crate) fn wifi_input(&mut self, view: View, event: Pointer, now: Duration) -> bool {
        let e = &mut self.wifi;
        let pos = match event {
            Pointer::Cancel => {
                e.cancel();
                e.keyboard.reveal = false;
                return true;
            }
            Pointer::Down(p) => {
                e.stopped =
                    e.motion.down(now, e.scroll) || (e.pull.is_some() && p.y >= settings::TOP);
                e.contact = Some((p, e.scroll));
                e.dragged = false;
                let key = matches!(view, View::Name | View::Password);
                return e.keyboard.preview(key.then_some((p, p))) || e.stopped;
            }
            Pointer::Up(p) | Pointer::Move(p) => p,
        };
        let Some((start, scroll)) = e.contact else {
            return false;
        };
        let delta = pos - start;
        e.dragged |= delta.x.abs().max(delta.y.abs()) >= 20.;
        let release = matches!(event, Pointer::Up(_));
        if release {
            e.contact = None
        }
        let key = matches!(view, View::Name | View::Password);
        let preview = e
            .keyboard
            .preview((key && !e.dragged && !release).then_some((start, pos)));
        if e.dragged && view == View::List && start.y >= settings::TOP && !e.busy() {
            // A re-grab starts at the displayed offset. A tap during
            // the return is consumed and cannot select a moving network.
            let displayed = e.scroll.min(0.);
            e.pull = None;
            e.scroll = (scroll - delta.y).clamp(-180., e.limit());
            if e.scroll < 0. {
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
                e.motion.flick(now, e.scroll, release, false)
            }
            return true;
        }
        if e.dragged || e.stopped || !release {
            return !key || preview;
        }
        if view == View::List
            && start.x <= 120.
            && start.y <= 120.
            && pos.x <= 120.
            && pos.y <= 120.
        {
            self.close_wifi();
            return true;
        }
        if self.screen.prefs.setup_pending && view == View::List {
            let skip = settings::guide_skip(self.screen.prefs.locale);
            if (!e.busy() || e.scanning()) && skip.contains(start) && skip.contains(pos) {
                self.finish_guide();
                return true;
            }
            if e.failed_scan() {
                if settings::hit(3, start, pos) {
                    e.send(Command::Scan);
                }
                return true;
            }
        }
        let old_language = e.keyboard.language;
        let next = e.tap(view, start, pos);
        if next == View::Name && next != view {
            e.keyboard
                .configure(self.screen.prefs.locale, self.english_input);
        } else if next == View::Name && old_language != e.keyboard.language {
            self.english_input = e.keyboard.language == Layout::En;
        }
        if next == View::List && !e.busy() && e.failed_scan() {
            self.close_wifi();
            return true;
        }
        // OK, Cancel and Retry can all dismiss a dialog. Opening a
        // confirmation from either Details or Error is a forward step.
        if next == View::List
            || view == View::Confirm
            || matches!(
                (view, next),
                (View::Security, View::Name) | (View::Password, View::Security)
            )
        {
            self.step_back(Page::Wifi(next));
        } else {
            self.page = Page::Wifi(next);
        }
        true
    }
}
