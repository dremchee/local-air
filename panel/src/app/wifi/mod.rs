//! Panel and web Wi-Fi setup. No credentials in preferences, logs or previews.
pub use crate::services::wifi as driver;
pub use crate::services::wifi::{Command, Event, Failure, Network, Security};
mod keyboard;
pub mod reconnect;
pub(crate) use keyboard::{Keyboard, KeyboardKey};
mod navigation;
use crate::input::geometry::{Area, Point};
use crate::keyboard::Layout;
use crate::{
    app::App,
    locale::{Key, Locale},
    motion::{Motion, Tween},
    nav::{Contact, Page},
    settings,
    touch::Pointer,
};
use air_ui::widget::list::{Item, Line, List};
use std::time::Duration;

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

/// The kind of protection as the LCD and the web panel name it.
pub(crate) fn security_label(security: Security, locale: Locale) -> &'static str {
    match security {
        Security::Open => locale.text(Key::NoSecurity),
        Security::Wep => "WEP",
        Security::Wpa => "WPA",
        Security::Wpa2 => "WPA2/WPA3",
        Security::Wpa3 => "WPA3",
        Security::Unsupported => locale.text(Key::Unavailable),
    }
}

/// One slot of the network list: networks in range, the hidden network
/// entry, then saved networks out of range under their own heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Network(usize),
    Other,
    Heading,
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
pub(crate) const REFRESH_ROW: f32 = 80.;
pub(crate) const RETRY_SCAN: Area = settings::row(4);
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

// The wizard may open before the radio starts. Keep retries queued
// during backoff so leaving the page cancels them immediately.
struct SetupScan {
    delays: &'static [u64],
    ready_at: Duration,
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
    pub(crate) motion: Motion,
    pull: Option<Pull>,
    contact: Option<Contact>,
    pending: Option<Pending>,
    queued: Option<Command>,
    setup: Option<SetupScan>,
}

impl Editor {
    pub fn touching(&self) -> bool {
        self.contact.is_some()
    }

    /// Whether the page is a step of the first setup.
    pub(crate) fn in_setup(&self) -> bool {
        self.setup.is_some()
    }

    /// Whether the list is pulled down or on its way back.
    pub(crate) fn pulled(&self) -> bool {
        self.pull.is_some()
    }

    pub fn take_request(&mut self) -> Option<Command> {
        if self.pending == Some(Pending::Scan)
            && self
                .setup
                .as_ref()
                .is_some_and(|s| self.motion.now < s.ready_at)
        {
            return None;
        }
        self.queued.take()
    }

    fn retry_startup_scan(&mut self, event: &Event) -> bool {
        let Some(setup) = &mut self.setup else {
            return false;
        };
        let retry = match event {
            Event::Networks(rows) => rows.iter().all(|n| n.away),
            Event::Error(Failure::Unavailable | Failure::Timeout) => true,
            _ => false,
        };
        if !retry {
            setup.delays = &[];
            return false;
        }
        let Some((&delay, rest)) = setup.delays.split_first() else {
            return false;
        };
        // A scan can already have waited 12 seconds for the radio. Allow
        // one more attempt after a timeout, without stacking long waits.
        setup.delays = if matches!(event, Event::Error(Failure::Timeout)) {
            &[]
        } else {
            rest
        };
        setup.ready_at = self.motion.now + Duration::from_secs(delay);
        self.send(Command::Scan);
        true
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
    pub(crate) fn failed_scan(&self) -> bool {
        self.failure.is_some() && self.networks.is_empty() && self.selected.ssid.is_empty()
    }

    pub(crate) fn list_bounds(&self) -> Area {
        let mut bounds = settings::LIST;
        if self.setup.is_some() {
            bounds.max.y = settings::FOOTER_EDGE;
        }
        bounds
    }

    pub(crate) fn limit(&self) -> f32 {
        // The fixed footer already reserves the gap after the last row.
        let trailing = if self.setup.is_some() {
            settings::GAP
        } else {
            0.
        };
        (self.rows() as f32 * settings::PITCH - trailing - self.list_bounds().height()).max(0.)
    }

    // Networks arrive with the ones out of range last.
    fn nearby(&self) -> usize {
        self.networks.iter().take_while(|n| !n.away).count()
    }

    pub(crate) fn rows(&self) -> usize {
        let away = self.networks.len() - self.nearby();
        self.networks.len() + usize::from(!self.read_only) + usize::from(away > 0)
    }

    /// The network rows scrolled by `offset`, answering taps inside `area`.
    /// The page paints the rows itself.
    pub(crate) fn networks_list(&self, area: Area, offset: f32) -> List<'static, Row> {
        let items = (0..self.rows())
            .filter_map(|i| self.row(i))
            .map(|row| match row {
                Row::Heading => Item::still(Line::Blank),
                _ => Item::new(Line::Custom, row),
            })
            .collect();
        List::new(settings::LIST_ROWS, items).scrolled(area, offset)
    }

    /// The security choices. Modes the panel cannot join are dimmed rows,
    /// and taps on them do nothing.
    pub(crate) fn security_list(&self, locale: Locale) -> List<'static, Security> {
        let items = OPTIONS
            .iter()
            .map(|&mode| {
                if mode.supported() {
                    let line = Line::Choice {
                        name: security_label(mode, locale).into(),
                        detail: "",
                        chosen: mode == self.selected.security,
                    };
                    Item::new(line, mode)
                } else {
                    Item::still(Line::Info {
                        name: security_label(mode, locale),
                        value: locale.text(Key::Unavailable).into(),
                        dimmed: true,
                    })
                }
            })
            .collect();
        List::new(settings::LIST_ROWS, items)
    }

    pub(crate) fn row(&self, index: usize) -> Option<Row> {
        let near = self.nearby();
        if index < near {
            return Some(Row::Network(index));
        }
        let mut i = index - near;
        if !self.read_only {
            if i == 0 {
                return Some(Row::Other);
            }
            i -= 1;
        }
        match i {
            _ if near == self.networks.len() => None,
            0 => Some(Row::Heading),
            _ => (near + i - 1 < self.networks.len()).then_some(Row::Network(near + i - 1)),
        }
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

    fn select(&mut self, row: Row) -> View {
        let index = match row {
            Row::Heading => return View::List,
            Row::Network(index) => index,
            Row::Other => self.networks.len(),
        };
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
        self.hidden = row == Row::Other;
        if self.hidden {
            self.selected = Network::default();
            return View::Name;
        }
        self.selected = self.networks[index].clone();
        if self.selected.connected || self.selected.away {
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

    fn keyboard_tap(&mut self, view: View, start: Point, end: Point, motion: &mut Motion) -> View {
        let secret = view == View::Password;
        let eye = Keyboard::eye_area();
        if secret && start.inside(eye) && end.inside(eye) {
            self.keyboard.reveal = !self.keyboard.reveal;
            return view;
        }
        if self.keyboard.place_cursor(start, end) {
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
            Some(KeyboardKey::Submit) => view,
            Some(k) => {
                motion.key_tapped(end);
                self.keyboard.press(k, if secret { 64 } else { 32 });
                view
            }
            None => view,
        }
    }

    /// A network in range opens a details page; one out of range a dialog.
    pub(crate) fn details_page(&self) -> bool {
        !self.selected.away
    }

    pub(crate) fn message(&self, view: View, locale: Locale) -> &'static str {
        let message = match view {
            View::Confirm if self.busy() => Key::Removing,
            View::Confirm => Key::ForgetNetworkQuestion,
            View::Details if self.selected.away => Key::NetworkOutOfRange,
            View::Details if !self.selected.connected => Key::WifiNotConnected,
            View::Details if self.selected.no_address => Key::WifiNoAddress,
            View::Details => Key::NetworkConnected,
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

    pub(crate) fn button_keys(&self, view: View) -> (Key, Option<Key>) {
        match view {
            View::Confirm => (Key::Cancel, Some(Key::Forget)),
            View::Details if self.selected.saved && !self.read_only => {
                (Key::Cancel, Some(Key::ForgetNetwork))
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
            View::Details if right && self.selected.saved && !self.read_only => View::Confirm,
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
                self.keyboard.preset(&self.selected.ssid, 32);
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

    fn tap(&mut self, view: View, start: Point, end: Point, motion: &mut Motion) -> View {
        if self.busy() {
            return view;
        }
        if view == View::Details && self.details_page() {
            let forget = !self.read_only && self.selected.saved;
            if forget && settings::footer_tapped(start, end) {
                return View::Confirm;
            }
            return view;
        }
        match view {
            View::List => {
                // The fixed footer covers the rows below the list bounds.
                let list = self.networks_list(self.list_bounds(), self.scroll.round());
                if let Some(&row) = list.tap(start, end) {
                    return self.select(row);
                }
            }
            View::Name | View::Password => return self.keyboard_tap(view, start, end, motion),
            View::Security => {
                if let Some(&mode) = self.security_list(Locale::En).tap(start, end) {
                    self.selected.security = mode;
                }
                if settings::footer_tapped(start, end) {
                    return if self.selected.security == Security::Open {
                        self.join(false)
                    } else {
                        View::Password
                    };
                }
            }
            View::Details | View::Confirm | View::Error => {
                if self.button_keys(view).1.is_some() {
                    if let Some(right) = settings::dialog_choice(start, end) {
                        return self.dialog(view, right);
                    }
                } else if settings::footer_tapped(start, end) {
                    return self.dialog(view, false);
                }
            }
        }
        view
    }
}

#[cfg(test)]
mod tests;
