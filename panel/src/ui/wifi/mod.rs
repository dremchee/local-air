//! Panel and web Wi-Fi setup. No credentials in preferences, logs or previews.
pub mod driver;
pub mod reconnect;
mod view;
use crate::keyboard::Layout;
use crate::{
    locale::{Key, Locale},
    motion::{Motion, Tween},
    nav::{Navigation, Page},
    settings,
    touch::Pointer,
};
use egui::{pos2, vec2, Pos2, Rect};
use std::time::Duration;

// One terminal event per command. Password ownership moves directly to the driver.
pub enum Command {
    Scan,
    Connect {
        ssid: String,
        password: String,
        security: Security,
        hidden: bool,
    },
    Saved {
        ssid: String,
    },
    Forget {
        ssid: String,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Security {
    Open,
    Wep,
    Wpa,
    #[default]
    Wpa2,
    Wpa3,
    Unsupported,
}

#[derive(Clone, Default)]
pub struct Network {
    pub ssid: String,
    pub signal: u8,
    pub security: Security,
    pub saved: bool,
    pub connected: bool,
    pub no_address: bool,
}

pub enum Event {
    Networks(Vec<Network>),
    Connected,
    Forgotten,
    Error(Failure),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Password,
    Timeout,
    Unavailable,
    Unsupported,
    Forget,
    Connection,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    List,
    Name,
    Security,
    Password,
    Details,
    Confirm,
    Error,
}

pub(crate) const OPTIONS: [Security; 5] = [
    Security::Open,
    Security::Wep,
    Security::Wpa,
    Security::Wpa2,
    Security::Wpa3,
];

impl Security {
    pub(crate) fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Open => locale.text(Key::NoSecurity),
            Self::Wep => "WEP",
            Self::Wpa => "WPA",
            Self::Wpa2 => "WPA2/WPA3",
            Self::Wpa3 => "WPA3",
            Self::Unsupported => locale.text(Key::Unavailable),
        }
    }

    pub(crate) fn supported(self) -> bool {
        matches!(self, Self::Open | Self::Wpa | Self::Wpa2)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyboardKey {
    Char(char),
    Shift,
    Symbols,
    Language,
    Accent,
    Space,
    Delete,
    Submit,
}

#[derive(Default)]
pub(crate) struct Keyboard {
    pub(crate) pressed: Option<KeyboardKey>,
    text: Vec<u8>,
    // None selects the text keyboard. The number pad has an optional dot for IPv4.
    pub(crate) number_pad: Option<bool>,
    pub(crate) language: Layout,
    primary: Layout,
    pub(crate) accents: bool,
    pub(crate) upper: bool,
    pub(crate) symbols: bool,
    pub(crate) reveal: bool,
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        self.text.fill(0);
    }
}

impl Keyboard {
    pub(crate) fn text(&self) -> &str {
        std::str::from_utf8(&self.text).unwrap_or_default()
    }

    pub(crate) fn take(&mut self) -> String {
        String::from_utf8(std::mem::take(&mut self.text)).unwrap_or_default()
    }

    pub(crate) fn preset(&mut self, text: &str, limit: usize) {
        self.text.fill(0);
        self.text.clear();
        self.reveal = false;
        for c in text.chars().filter(|c| !c.is_control()) {
            if self.text.len() + c.len_utf8() > limit {
                break;
            }
            self.press(KeyboardKey::Char(c), limit);
        }
    }

    pub(crate) fn configure(&mut self, locale: Locale, english: bool) {
        self.primary = Layout::for_locale(locale);
        self.language = if english { Layout::En } else { self.primary };
        self.accents = false;
        self.symbols = false;
        self.upper = false;
    }

    pub(crate) fn eye_rect() -> Rect {
        Rect::from_min_size(pos2(578., 133.), vec2(73., 73.))
    }

    pub(crate) fn valid(&self, secret: bool) -> bool {
        let n = self.text.len();
        if secret {
            (8..=63).contains(&n) || (n == 64 && self.text.iter().all(u8::is_ascii_hexdigit))
        } else {
            (1..=32).contains(&n)
        }
    }

    pub(crate) fn press(&mut self, key: KeyboardKey, limit: usize) {
        match key {
            KeyboardKey::Shift => self.upper = !self.upper,
            KeyboardKey::Symbols => {
                self.accents = false;
                self.symbols = !self.symbols;
            }
            KeyboardKey::Language => {
                if self.primary != Layout::En {
                    self.language = if self.language == Layout::En {
                        self.primary
                    } else {
                        Layout::En
                    };
                    self.upper = false;
                    self.symbols = false;
                    self.accents = false;
                }
            }
            KeyboardKey::Accent => {
                self.symbols = false;
                self.accents = !self.accents && self.language.has_accents();
            }
            KeyboardKey::Delete => {
                if let Some((i, _)) = self.text().char_indices().next_back() {
                    self.text[i..].fill(0);
                    self.text.truncate(i);
                }
            }
            KeyboardKey::Space => self.press(KeyboardKey::Char(' '), limit),
            KeyboardKey::Char(c) if !c.is_control() && self.text.len() + c.len_utf8() <= limit => {
                if self.text.is_empty() {
                    self.text.reserve_exact(limit)
                }
                self.text
                    .extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
            _ => {}
        }
    }

    pub(crate) fn hit(&self, start: Pos2, end: Pos2) -> Option<KeyboardKey> {
        let mut key = None;
        self.layout(|button, r| {
            if r.contains(start) && r.contains(end) {
                key = Some(button);
            }
        });
        key
    }

    // A small excursion into a gap can return to the same key. Once a
    // gesture becomes a drag, pass None until the next contact.
    pub(crate) fn preview(&mut self, contact: Option<(Pos2, Pos2)>) -> bool {
        let next = contact.and_then(|(start, end)| self.hit(start, end));
        std::mem::replace(&mut self.pressed, next) != next
    }

    /// The same key rectangles drive hit testing, pressed previews and painting.
    pub(crate) fn layout(&self, mut visit: impl FnMut(KeyboardKey, Rect)) {
        let mut add = |key, x, y, w| visit(key, Rect::from_min_size(pos2(x, y), vec2(w, 80.)));
        if let Some(dot) = self.number_pad {
            for i in 0..9 {
                let x = 30. + (i % 3) as f32 * 223.;
                let y = 274. + (i / 3) as f32 * 88.;
                add(KeyboardKey::Char(char::from(b'1' + i)), x, y, 214.);
            }
            if dot {
                add(KeyboardKey::Char('.'), 30., 538., 214.);
            }
            add(
                KeyboardKey::Char('0'),
                if dot { 253. } else { 30. },
                538.,
                if dot { 214. } else { 437. },
            );
            add(KeyboardKey::Delete, 476., 538., 214.);
            add(KeyboardKey::Submit, 30., 626., 660.);
            return;
        }
        crate::keyboard::keys(
            self.language,
            self.upper,
            self.symbols,
            self.accents,
            self.primary != Layout::En,
            visit,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    Scan,
    WebScan,
    Join,
    Forget,
    Discard,
}

// The stock refresh row is 80 px high and arms when its top
// reaches 80 px below the list edge (160 px of total travel).
const REFRESH_ROW: f32 = 80.;
const SETTLE_MS: u32 = 150;
const RETURN_MS: u32 = 180;

struct Pull {
    from: f32,
    start: Duration,
    back: Option<Duration>,
}

impl Pull {
    fn released(from: f32, start: Duration, scan: bool) -> Self {
        Self {
            from,
            start,
            back: (!scan).then_some(start),
        }
    }

    fn finish(&mut self, now: Duration) {
        let settled = self.start + Duration::from_millis(SETTLE_MS.into());
        self.back = Some(now.max(settled) + Duration::from_millis(100));
    }

    fn position(&self, now: Duration) -> Option<f32> {
        if let Some(at) = self.back.filter(|&at| now >= at) {
            let from = if at == self.start {
                self.from
            } else {
                -REFRESH_ROW
            };
            let back = Tween::new(from, 0., at, RETURN_MS);
            return back.moving(now).then(|| back.quad(now));
        }
        Some(Tween::new(self.from, -REFRESH_ROW, self.start, SETTLE_MS).quad(now))
    }
}

#[derive(Default)]
pub struct Editor {
    pub read_only: bool,
    pub(crate) networks: Vec<Network>,
    pub(crate) selected: Network,
    pub(crate) hidden: bool,
    pub(crate) keyboard: Keyboard,
    pub(crate) scroll: f32,
    pub(crate) failure: Option<Failure>,
    motion: Motion,
    pull: Option<Pull>,
    contact: Option<(Pos2, f32)>,
    dragged: bool,
    stopped: bool,
    pending: Option<Pending>,
    queued: Option<Command>,
}

impl Editor {
    pub fn touching(&self) -> bool {
        self.contact.is_some()
    }

    pub fn take_request(&mut self) -> Option<Command> {
        self.queued.take()
    }

    pub(crate) fn send(&mut self, cmd: Command) {
        debug_assert!(self.pending.is_none());
        self.pending = Some(match cmd {
            Command::Scan => Pending::Scan,
            Command::Connect { .. } | Command::Saved { .. } => Pending::Join,
            Command::Forget { .. } => Pending::Forget,
        });
        self.queued = Some(cmd);
        self.failure = None;
    }

    pub(crate) fn scan_for_web(&mut self) {
        self.send(Command::Scan);
        self.pending = Some(Pending::WebScan);
    }

    pub fn web_scan_pending(&self) -> bool {
        self.pending == Some(Pending::WebScan)
    }

    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn joining(&self) -> bool {
        self.pending == Some(Pending::Join)
    }
    pub(crate) fn scanning(&self) -> bool {
        matches!(
            self.pending,
            Some(Pending::Scan | Pending::WebScan | Pending::Discard)
        )
    }
    fn failed_scan(&self) -> bool {
        self.failure.is_some() && self.networks.is_empty() && self.selected.ssid.is_empty()
    }

    fn limit(&self) -> f32 {
        (self.rows() as f32 * settings::PITCH - settings::GAP - settings::LIST.height()).max(0.)
    }

    pub(crate) fn rows(&self) -> usize {
        self.networks.len() + usize::from(!self.read_only)
    }

    pub fn tick(&mut self, now: Duration) -> bool {
        self.motion.now = now;
        if let Some(pull) = &self.pull {
            match pull.position(now) {
                Some(y) => self.scroll = y,
                None => {
                    self.scroll = 0.;
                    self.pull = None;
                }
            }
            true
        } else if let Some(y) = self.motion.coast(self.limit()) {
            self.scroll = y;
            true
        } else {
            self.busy()
        }
    }

    fn cancel(&mut self) {
        self.contact = None;
        self.keyboard.pressed = None;
        self.motion.cancel();
        if !self.scanning() {
            self.pull = None;
            self.scroll = self.scroll.max(0.)
        }
    }

    fn join(&mut self, saved: bool) -> View {
        let ssid = self.selected.ssid.clone();
        let cmd = if saved {
            Command::Saved { ssid }
        } else {
            Command::Connect {
                ssid,
                password: self.keyboard.take(),
                security: self.selected.security,
                hidden: self.hidden,
            }
        };
        self.keyboard = Keyboard::default();
        self.send(cmd);
        View::List
    }

    fn select(&mut self, index: usize) -> View {
        if self.read_only {
            self.selected = self.networks[index].clone();
            return if self.selected.connected {
                View::Details
            } else {
                View::List
            };
        }
        self.keyboard = Keyboard::default();
        self.failure = None;
        self.hidden = index == self.networks.len();
        if self.hidden {
            self.selected = Network::default();
            return View::Name;
        }
        self.selected = self.networks[index].clone();
        if self.selected.connected {
            View::Details
        } else if !self.selected.security.supported() {
            self.failure = Some(Failure::Unsupported);
            View::Error
        } else if self.selected.saved {
            self.join(true)
        } else if self.selected.security == Security::Open {
            self.join(false)
        } else {
            View::Password
        }
    }

    fn keyboard_tap(&mut self, view: View, start: Pos2, end: Pos2) -> View {
        let secret = view == View::Password;
        let eye = Keyboard::eye_rect();
        if secret && eye.contains(start) && eye.contains(end) {
            self.keyboard.reveal = !self.keyboard.reveal;
            return view;
        }
        match self.keyboard.hit(start, end) {
            Some(KeyboardKey::Submit) if self.keyboard.valid(secret) => {
                if secret {
                    return self.join(false);
                }
                self.selected.ssid = self.keyboard.take();
                self.keyboard = Keyboard::default();
                View::Security
            }
            Some(k) => {
                self.keyboard.press(k, if secret { 64 } else { 32 });
                view
            }
            None => view,
        }
    }

    pub(crate) fn message(&self, view: View, locale: Locale) -> &'static str {
        let message = match view {
            View::Confirm if self.busy() => Key::Removing,
            View::Confirm => Key::ForgetNetworkQuestion,
            View::Details if !self.selected.connected => Key::WifiNotConnected,
            View::Details if self.selected.no_address => Key::WifiNoAddress,
            View::Details if self.selected.saved => Key::NetworkConnected,
            View::Details => Key::NetworkManagedExternally,
            _ => match self.failure {
                Some(Failure::Password) => Key::IncorrectPassword,
                Some(Failure::Timeout) => Key::ConnectionTimeout,
                Some(Failure::Unsupported) => Key::UnsupportedSecurity,
                Some(Failure::Forget) => Key::ForgetNetworkFailed,
                Some(Failure::Unavailable) => Key::WifiUnavailable,
                _ => Key::ConnectionFailed,
            },
        };
        locale.text(message)
    }

    #[cfg(test)]
    fn buttons(&self, view: View, locale: Locale) -> (&'static str, Option<&'static str>) {
        let (left, right) = self.button_keys(view);
        (locale.text(left), right.map(|key| locale.text(key)))
    }

    fn button_keys(&self, view: View) -> (Key, Option<Key>) {
        match view {
            View::Confirm => (Key::Cancel, Some(Key::Forget)),
            View::Details if self.selected.saved && !self.read_only => {
                (Key::ForgetNetwork, Some(Key::Cancel))
            }
            View::Error => match self.failure {
                Some(Failure::Unsupported | Failure::Forget) => (Key::Ok, None),
                _ if self.selected.ssid.is_empty() => (Key::Cancel, Some(Key::Retry)),
                _ if self.hidden => (Key::Cancel, Some(Key::Reenter)),
                Some(Failure::Password) if self.selected.saved => {
                    (Key::Retry, Some(Key::NewPassword))
                }
                _ if self.selected.saved => (Key::ForgetNetwork, Some(Key::Retry)),
                _ if self.selected.security == Security::Open => (Key::Cancel, Some(Key::Retry)),
                _ => (Key::Cancel, Some(Key::EnterPassword)),
            },
            _ => (Key::Ok, None),
        }
    }

    fn dialog(&mut self, view: View, right: bool) -> View {
        match view {
            View::Details if !right && self.selected.saved && !self.read_only => View::Confirm,
            View::Confirm if right && self.selected.saved => {
                self.send(Command::Forget {
                    ssid: self.selected.ssid.clone(),
                });
                View::Confirm
            }
            View::Confirm if self.failure.is_some() => View::Error,
            View::Confirm => View::Details,
            View::Error if right && self.selected.ssid.is_empty() => {
                self.send(Command::Scan);
                View::List
            }
            View::Error if right && self.hidden => {
                self.keyboard.text = self.selected.ssid.as_bytes().to_vec();
                View::Name
            }
            View::Error if self.selected.saved && self.button_keys(view).1.is_some() => {
                match (self.failure, right) {
                    (Some(Failure::Password), true) => View::Password,
                    (Some(Failure::Password), false) | (_, true) => self.join(true),
                    _ => View::Confirm,
                }
            }
            View::Error if right && self.selected.security == Security::Open => self.join(false),
            View::Error if right => View::Password,
            _ => View::List,
        }
    }

    fn tap(&mut self, view: View, start: Pos2, end: Pos2) -> View {
        let hit = |r: Rect| r.contains(start) && r.contains(end);
        let at = |x, y, w, h| hit(Rect::from_min_size(pos2(x, y), vec2(w, h)));
        if self.busy() {
            return view;
        }
        if at(0., 0., 120., 120.) && matches!(view, View::Password | View::Name | View::Security) {
            self.keyboard = Keyboard::default();
            return match view {
                View::Security => {
                    self.keyboard.text = self.selected.ssid.as_bytes().to_vec();
                    View::Name
                }
                View::Password if self.hidden => View::Security,
                _ => View::List,
            };
        }
        match view {
            View::List => {
                let scroll = self.scroll.round();
                if let Some(i) = settings::list_index(start, scroll)
                    .filter(|&i| i < self.rows() && settings::list_index(end, scroll) == Some(i))
                {
                    return self.select(i);
                }
            }
            View::Name | View::Password => return self.keyboard_tap(view, start, end),
            View::Security => {
                for (i, mode) in OPTIONS.iter().enumerate() {
                    if settings::hit(i, start, end) && mode.supported() {
                        self.selected.security = *mode
                    }
                }
                if at(570., 30., 120., 60.) {
                    return if self.selected.security == Security::Open {
                        self.join(false)
                    } else {
                        View::Password
                    };
                }
            }
            View::Details | View::Confirm | View::Error => {
                if view == View::Error && at(572., 110., 88., 88.) {
                    return View::List;
                }
                let split = self.button_keys(view).1.is_some();
                if at(60., 530., if split { 270. } else { 600. }, 80.) {
                    return self.dialog(view, false);
                }
                if split && at(390., 530., 270., 80.) {
                    return self.dialog(view, true);
                }
            }
        }
        view
    }
}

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
            self.page = if self.screen.prefs.setup_pending {
                Page::Language
            } else {
                Page::Quick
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
        }
        if self.page == Page::Wifi(View::Details) {
            let connected = Some(&e.selected.ssid) == ssid;
            changed |= e.selected.connected != connected
                || e.selected.no_address != (connected && missing);
            e.selected.connected = connected;
            e.selected.no_address = connected && missing;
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
                e.networks = networks;
                if let Some(mut pull) = pull {
                    pull.finish(self.motion.now.max(e.motion.now));
                    e.pull = Some(pull);
                    e.scroll = scroll;
                } else {
                    e.scroll = e.scroll.clamp(0., e.limit());
                }
                if !background {
                    self.page = Page::Wifi(View::List);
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
                self.page = Page::Wifi(View::List);
            }
            (Pending::Join, Event::Connected) | (Pending::Forget, Event::Forgotten) => {
                e.selected = Network::default();
                e.hidden = false;
                e.scroll = 0.;
                e.send(Command::Scan);
                self.page = Page::Wifi(View::List);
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
                self.page = Page::Wifi(View::Error);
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
        self.page = Page::Wifi(next);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network() -> Network {
        Network {
            ssid: "test".into(),
            signal: 3,
            ..Network::default()
        }
    }

    fn list(items: Vec<Network>) -> Navigation {
        let mut nav = Navigation::co2();
        nav.open_wifi();
        assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
        assert!(nav.wifi_reply(Event::Networks(items)));
        nav
    }

    fn point(nav: &mut Navigation, event: Pointer, millis: u64) {
        let Page::Wifi(v) = nav.page else { panic!() };
        nav.wifi_input(v, event, Duration::from_millis(millis));
    }
    fn tap(nav: &mut Navigation, x: f32, y: f32) {
        let p = pos2(x, y);
        point(nav, Pointer::Down(p), 1);
        point(nav, Pointer::Up(p), 2);
    }

    fn press(nav: &mut Navigation, want: KeyboardKey) {
        let mut pos = None;
        nav.wifi.keyboard.layout(|k, r| {
            if k == want {
                pos = Some(r.center())
            }
        });
        let p = pos.unwrap();
        tap(nav, p.x, p.y)
    }

    #[test]
    fn scan_only_list_cannot_open_an_editor_or_forget_the_current_network() {
        let mut nav = Navigation::co2();
        nav.wifi.read_only = true;
        nav.open_wifi();
        assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
        assert!(nav.wifi_reply(Event::Networks(vec![
            network(),
            Network {
                ssid: "current".into(),
                connected: true,
                saved: true,
                ..network()
            },
        ])));

        assert_eq!(nav.wifi.rows(), 2);
        tap(&mut nav, 240., 160.);
        tap(&mut nav, 240., 360.);
        assert_eq!(nav.page, Page::Wifi(View::List));
        tap(&mut nav, 240., 260.);
        assert_eq!(nav.page, Page::Wifi(View::Details));
        tap(&mut nav, 195., 570.);
        assert_eq!(nav.page, Page::Wifi(View::List));
        assert!(nav.wifi.take_request().is_none());
        nav.close_wifi();
        assert!(nav.wifi.read_only);
    }

    #[test]
    fn errors_and_buttons_follow_language_without_changing_the_network() {
        let mut n = list(vec![Network {
            ssid: "Отмена".into(),
            ..network()
        }]);
        tap(&mut n, 240., 160.);
        let e = &mut n.wifi;
        for failure in [
            Failure::Password,
            Failure::Timeout,
            Failure::Unavailable,
            Failure::Unsupported,
            Failure::Forget,
            Failure::Connection,
        ] {
            e.failure = Some(failure);
            for locale in Locale::ALL.into_iter().skip(1) {
                assert_ne!(
                    e.message(View::Error, locale),
                    e.message(View::Error, Locale::Ru)
                );
                assert_ne!(
                    e.buttons(View::Error, locale),
                    e.buttons(View::Error, Locale::Ru)
                );
            }
        }
        assert_eq!(e.message(View::Error, Locale::En), "Could not connect");
        assert_eq!(
            e.buttons(View::Confirm, Locale::ZhHant),
            ("取消", Some("忘記"))
        );
        assert_eq!(e.selected.ssid, "Отмена");
    }

    #[test]
    fn passwords_are_masked_and_consumed_only_on_valid_submit() {
        let mut nav = list(vec![network()]);
        tap(&mut nav, 240., 160.);
        assert_eq!(nav.page, Page::Wifi(View::Password));
        for _ in 0..7 {
            press(&mut nav, KeyboardKey::Char('x'))
        }
        press(&mut nav, KeyboardKey::Submit);
        assert!(nav.wifi.take_request().is_none());
        assert!(!nav.wifi.keyboard.reveal);
        tap(&mut nav, 615., 170.);
        assert!(nav.wifi.keyboard.reveal);
        point(&mut nav, Pointer::Cancel, 10);
        assert!(!nav.wifi.keyboard.reveal);
        press(&mut nav, KeyboardKey::Char('9'));
        press(&mut nav, KeyboardKey::Submit);
        assert!(
            matches!(nav.wifi.take_request(),Some(Command::Connect{password,hidden:false,security:Security::Wpa2,..}) if password.len()==8)
        );
        assert!(nav.wifi.keyboard.text().is_empty());
        assert!(nav.wifi_reply(Event::Error(Failure::Password)));
        assert_eq!(nav.page, Page::Wifi(View::Error));
        tap(&mut nav, 535., 570.);
        assert_eq!(nav.page, Page::Wifi(View::Password));
        assert!(nav.wifi.keyboard.text().is_empty());
        press(&mut nav, KeyboardKey::Char('z'));
        nav.close_wifi();
        assert!(nav.wifi.keyboard.text().is_empty());
        assert_eq!(nav.page, Page::Quick);
    }

    #[test]
    fn french_shift_and_delete_accept_taps_inside_the_former_gaps() {
        let mut nav = list(vec![]);
        nav.screen.prefs.locale = Locale::Fr;
        tap(&mut nav, 300., 160.);
        tap(&mut nav, 130., 578.);
        assert!(nav.wifi.keyboard.upper);
        tap(&mut nav, 185., 578.);
        assert_eq!(nav.wifi.keyboard.text(), "W");
        tap(&mut nav, 590., 578.);
        assert!(nav.wifi.keyboard.text().is_empty());
        tap(&mut nav, 150., 578.);
        assert!(nav.wifi.keyboard.upper);
        assert!(nav.wifi.keyboard.text().is_empty());
    }

    #[test]
    fn localized_ssid_keeps_text_and_password_remains_ascii() {
        let mut nav = list(vec![]);
        tap(&mut nav, 300., 160.);
        for key in [
            KeyboardKey::Char('ё'),
            KeyboardKey::Shift,
            KeyboardKey::Char('Я'),
            KeyboardKey::Symbols,
            KeyboardKey::Language,
            KeyboardKey::Char('a'),
        ] {
            press(&mut nav, key);
        }
        assert_eq!(nav.wifi.keyboard.text(), "ёЯa");
        assert_eq!(nav.screen.prefs.locale, Locale::Ru);
        press(&mut nav, KeyboardKey::Language);
        press(&mut nav, KeyboardKey::Char('й'));
        press(&mut nav, KeyboardKey::Submit);
        assert_eq!(nav.wifi.selected.ssid, "ёЯaй");
        tap(&mut nav, 310., 560.);
        tap(&mut nav, 630., 60.);
        assert_eq!(nav.page, Page::Wifi(View::Password));
        assert_eq!(nav.wifi.keyboard.language, Layout::En);
        nav.wifi
            .keyboard
            .layout(|key, _| assert!(key != KeyboardKey::Language));
    }

    #[test]
    fn utf8_boundaries_and_accent_page_do_not_split_letters() {
        let mut k = Keyboard::default();
        k.configure(Locale::Fr, false);
        k.preset("aéœz", 4);
        assert_eq!(k.text(), "aé");
        k.press(KeyboardKey::Delete, 4);
        assert_eq!(k.text(), "a");
        k.press(KeyboardKey::Symbols, 4);
        k.press(KeyboardKey::Accent, 4);
        assert!(k.accents && !k.symbols);
        k.press(KeyboardKey::Char('œ'), 4);
        k.press(KeyboardKey::Char('é'), 4);
        assert_eq!(k.text(), "aœ");
        k.press(KeyboardKey::Language, 4);
        assert!(!k.accents && !k.symbols && k.language == Layout::En);
        k.press(KeyboardKey::Char('z'), 4);
        assert_eq!(k.take(), "aœz");
        k.configure(Locale::En, false);
        k.layout(|key, _| assert!(key != KeyboardKey::Language));
    }

    #[test]
    fn hidden_network_security_selection_and_reusable_keys() {
        let mut nav = list(vec![]);
        tap(&mut nav, 300., 160.);
        assert_eq!(nav.page, Page::Wifi(View::Name));
        for key in [
            KeyboardKey::Language,
            KeyboardKey::Shift,
            KeyboardKey::Char('Z'),
            KeyboardKey::Space,
            KeyboardKey::Symbols,
            KeyboardKey::Char('#'),
            KeyboardKey::Delete,
            KeyboardKey::Char('!'),
            KeyboardKey::Submit,
        ] {
            press(&mut nav, key);
        }
        assert_eq!(nav.page, Page::Wifi(View::Security));
        assert_eq!(nav.wifi.selected.ssid, "Z !");
        tap(&mut nav, 310., 560.);
        assert!(nav.wifi.selected.security == Security::Wpa2);
        tap(&mut nav, 630., 60.);
        assert_eq!(nav.page, Page::Wifi(View::Password));
        press(&mut nav, KeyboardKey::Char('w'));
        tap(&mut nav, 60., 60.);
        assert_eq!(nav.page, Page::Wifi(View::Security));
        tap(&mut nav, 310., 160.);
        tap(&mut nav, 630., 60.);
        assert!(
            matches!(nav.wifi.take_request(),Some(Command::Connect{ssid,password,hidden:true,security:Security::Open}) if ssid=="Z !" && password.is_empty())
        );
        assert!(nav.wifi_reply(Event::Connected));
        assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
    }

    #[test]
    fn forget_needs_an_owned_profile_and_confirmation() {
        let mut nav = list(vec![Network {
            connected: true,
            ..network()
        }]);
        tap(&mut nav, 300., 160.);
        tap(&mut nav, 200., 570.);
        assert_eq!(nav.page, Page::Wifi(View::List));
        assert!(nav.wifi.take_request().is_none());

        let mut nav = list(vec![Network {
            connected: true,
            saved: true,
            ..network()
        }]);
        tap(&mut nav, 300., 160.);
        tap(&mut nav, 200., 570.);
        assert_eq!(nav.page, Page::Wifi(View::Confirm));
        assert!(nav.wifi.take_request().is_none());
        tap(&mut nav, 200., 570.);
        assert_eq!(nav.page, Page::Wifi(View::Details));
        tap(&mut nav, 200., 570.);
        tap(&mut nav, 525., 570.);
        assert!(matches!(nav.wifi.take_request(),Some(Command::Forget{ssid}) if ssid=="test"));
        tap(&mut nav, 525., 570.);
        assert!(nav.wifi.take_request().is_none());
        assert!(nav.wifi_reply(Event::Error(Failure::Forget)));
        assert_eq!(nav.page, Page::Wifi(View::Error));
        assert!(nav.wifi.networks[0].connected);
        tap(&mut nav, 200., 570.);
        assert!(nav.wifi.take_request().is_none());
    }

    #[test]
    fn late_reply_cannot_override_reopened_page() {
        let mut nav = list(vec![Network {
            saved: true,
            ..network()
        }]);
        tap(&mut nav, 200., 160.);
        assert!(matches!(
            nav.wifi.take_request(),
            Some(Command::Saved { .. })
        ));
        nav.close_wifi();
        nav.open_wifi();
        assert!(nav.wifi.take_request().is_none());
        nav.wifi_reply(Event::Error(Failure::Timeout));
        assert_eq!(nav.page, Page::Wifi(View::List));
        assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
        nav.close_wifi();
        assert!(!nav.wifi_reply(Event::Networks(vec![network()])));
        assert_eq!(nav.page, Page::Quick);
        assert!(nav.wifi.networks.is_empty());
    }

    #[test]
    fn passive_address_changes_follow_the_association_without_rerouting_a_tap() {
        use driver::{Association, Link, Observation};
        let saved = Network {
            saved: true,
            connected: true,
            ..network()
        };
        let other = Network {
            ssid: "other".into(),
            saved: true,
            ..network()
        };
        let mut nav = list(vec![saved, other]);
        let observe = |nav: &mut Navigation, link, association| {
            nav.update_wifi_status(&Observation { link, association })
        };
        let home = || Association::Connected("test".into());
        assert!(observe(&mut nav, Link::NoAddress, home()));
        assert!(nav.wifi.networks[0].no_address);
        assert!(!nav.wifi.networks[1].no_address);
        assert!(!observe(&mut nav, Link::Online(None), Association::Unknown));
        tap(&mut nav, 230., 160.);
        assert_eq!(nav.page, Page::Wifi(View::Details));
        for locale in Locale::ALL {
            assert_eq!(
                nav.wifi.message(View::Details, locale),
                locale.text(Key::WifiNoAddress)
            );
        }
        assert!(observe(&mut nav, Link::Online(Some(3)), home()));
        assert!(!nav.wifi.networks[0].no_address);
        assert_eq!(
            nav.wifi.message(View::Details, Locale::Ru),
            "Подключено к сети"
        );
        assert!(!observe(&mut nav, Link::Offline, Association::Unknown));
        assert!(observe(&mut nav, Link::Offline, Association::Disconnected));
        assert_eq!(
            nav.wifi.message(View::Details, Locale::Ru),
            "Нет подключения к этой сети"
        );
        assert!(observe(&mut nav, Link::Online(None), home()));
        tap(&mut nav, 520., 570.);
        assert_eq!(nav.page, Page::Wifi(View::List));
        point(&mut nav, Pointer::Down(pos2(230., 160.)), 100);
        assert!(observe(
            &mut nav,
            Link::NoAddress,
            Association::Connected("other".into())
        ));
        point(&mut nav, Pointer::Up(pos2(230., 160.)), 120);
        assert_eq!(nav.page, Page::Wifi(View::List));
        assert!(!nav.wifi.networks[0].connected);
        assert!(nav.wifi.networks[1].connected && nav.wifi.networks[1].no_address);
        assert!(nav.wifi.take_request().is_none());
    }

    #[test]
    fn refresh_settles_then_holds_and_returns_without_activating_a_row() {
        let mut nav = list(vec![Network {
            saved: true,
            ..network()
        }]);
        let ms = Duration::from_millis;
        point(&mut nav, Pointer::Down(pos2(200., 160.)), 10);
        point(&mut nav, Pointer::Move(pos2(200., 320.)), 30);
        assert!(nav.wifi.take_request().is_none());
        point(&mut nav, Pointer::Up(pos2(200., 320.)), 40);
        assert_eq!(nav.wifi.scroll, -160.);
        assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
        assert!(nav.tick_ui(ms(100)));
        assert!((-160.0..-80.).contains(&nav.wifi.scroll));
        assert!(nav.tick_ui(ms(300)));
        assert_eq!(nav.wifi.scroll, -80.);
        nav.wifi_reply(Event::Networks(vec![Network {
            saved: true,
            ..network()
        }]));
        nav.tick_ui(ms(399));
        assert_eq!(nav.wifi.scroll, -80.);
        assert!(nav.tick_ui(ms(475)));
        assert!((-80.0..0.).contains(&nav.wifi.scroll));
        point(&mut nav, Pointer::Down(pos2(240., 218.)), 475);
        nav.tick_ui(ms(590));
        point(&mut nav, Pointer::Up(pos2(240., 218.)), 590);
        assert_eq!(nav.wifi.scroll, 0.);
        assert!(!nav.tick_ui(ms(700)));
        assert!(nav.wifi.take_request().is_none());
        assert_eq!(nav.page, Page::Wifi(View::List));
    }

    #[test]
    fn short_pull_reverses_and_cancel_clears_the_animation() {
        let mut nav = list(vec![network(); 10]);
        point(&mut nav, Pointer::Down(pos2(200., 160.)), 10);
        point(&mut nav, Pointer::Move(pos2(200., 335.)), 40);
        point(&mut nav, Pointer::Up(pos2(200., 319.)), 60);
        assert!(nav.wifi.take_request().is_none());
        assert!(nav.tick_ui(Duration::from_millis(140)));
        assert!((-159.0..0.).contains(&nav.wifi.scroll));
        point(&mut nav, Pointer::Cancel, 155);
        assert_eq!(nav.wifi.scroll, 0.);
        assert!(!nav.tick_ui(Duration::from_millis(310)));
        assert!(nav.wifi.take_request().is_none());
    }

    #[test]
    fn pull_to_refresh_and_scroll_do_not_connect() {
        let mut nav = list(vec![network(); 10]);
        point(&mut nav, Pointer::Down(pos2(200., 160.)), 0);
        point(&mut nav, Pointer::Up(pos2(200., 340.)), 60);
        assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
        nav.wifi_reply(Event::Networks(vec![network(); 10]));
        point(&mut nav, Pointer::Down(pos2(200., 400.)), 110);
        point(&mut nav, Pointer::Move(pos2(200., 300.)), 160);
        point(&mut nav, Pointer::Up(pos2(200., 280.)), 172);
        assert!(nav.wifi.tick(Duration::from_millis(220)));
        assert!(nav.wifi.scroll > 120.);
        assert!(nav.wifi.take_request().is_none());
        assert_eq!(nav.page, Page::Wifi(View::List));
    }

    #[test]
    fn accepts_complete_ascii_keyboard_and_validates_psks() {
        let mut k = Keyboard::default();
        let mut chars = std::collections::BTreeSet::new();
        for (upper, symbols) in [(false, false), (true, false), (false, true)] {
            k.upper = upper;
            k.symbols = symbols;
            k.layout(|key, r| {
                assert!(r.min.x >= 14. && r.max.x <= 706.);
                if let KeyboardKey::Char(c) = key {
                    chars.insert(c);
                }
            });
        }
        assert_eq!(chars.len(), 94);
        for _ in 0..64 {
            k.press(KeyboardKey::Char('a'), 64)
        }
        assert!(k.valid(true));
        k.press(KeyboardKey::Delete, 64);
        k.press(KeyboardKey::Char('z'), 64);
        assert!(!k.valid(true));
        k.press(KeyboardKey::Delete, 64);
        assert!(k.valid(true));
        assert!(!k.valid(false));
    }
}
