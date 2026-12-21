//! The second Private Cloud row normally refreshes MQTT. Only offer a
//! network retry after the appliance has actually observed a lost link.
use crate::locale::Key;
use crate::services::wifi::{Event, Link};
use std::time::{Duration, Instant};

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Queued,
    Waiting,
    Result(Key, Instant),
}

#[derive(Default)]
pub struct Reconnect {
    offline: bool,
    pressed: bool,
    phase: Phase,
}

impl Reconnect {
    pub fn observe(&mut self, link: Link) -> bool {
        let offline = matches!(link, Link::Offline | Link::NoAddress);
        if self.offline == offline {
            return false;
        }
        self.offline = offline;
        self.pressed = false;
        if matches!(self.phase, Phase::Queued | Phase::Result(_, _)) {
            self.phase = Phase::Idle;
        }
        true
    }

    pub(crate) fn label(&self) -> Option<Key> {
        match self.phase {
            Phase::Idle => self.offline.then_some(Key::WifiReconnect),
            Phase::Queued | Phase::Waiting => Some(Key::WifiReconnecting),
            Phase::Result(key, _) => Some(key),
        }
    }

    pub(crate) fn begin(&mut self) {
        self.pressed = self.offline && matches!(self.phase, Phase::Idle);
    }

    pub(crate) fn submit(&mut self) {
        if std::mem::take(&mut self.pressed) && self.offline && matches!(self.phase, Phase::Idle) {
            self.phase = Phase::Queued;
        }
    }

    pub fn take_request(&mut self) -> bool {
        if !matches!(self.phase, Phase::Queued) {
            return false;
        }
        self.phase = Phase::Waiting;
        true
    }

    pub fn waiting(&self) -> bool {
        matches!(self.phase, Phase::Waiting)
    }

    pub fn finish(&mut self, event: Option<Event>, now: Instant) {
        if !self.waiting() {
            return;
        }
        let label = if matches!(event, Some(Event::Connected)) {
            self.offline = false;
            Key::WifiConnected
        } else {
            Key::WifiUnavailable
        };
        self.phase = Phase::Result(label, now + Duration::from_secs(3));
    }

    pub fn expire(&mut self, now: Instant) -> bool {
        if matches!(self.phase, Phase::Result(_, end) if now >= end) {
            self.phase = Phase::Idle;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        nav::{Navigation, Page},
        touch::Pointer,
        wifi::Failure,
    };

    fn panel() -> Navigation {
        let mut nav = Navigation::co2();
        nav.page = Page::PrivateCloud;
        nav
    }

    fn tap(nav: &mut Navigation) {
        for down in [true, false] {
            nav.input(Pointer::button(210., 260., down));
        }
    }

    #[test]
    fn refresh_is_passive_until_a_lost_link_is_observed_before_touch() {
        let mut n = panel();
        for link in [None, Some(Link::Joining), Some(Link::Online(Some(3)))] {
            if let Some(link) = link {
                n.wifi_reconnect.observe(link);
            }
            n.mqtt_refresh = false;
            tap(&mut n);
            assert!(n.mqtt_refresh);
            assert!(!n.wifi_reconnect.take_request());
            assert!(n.wifi_reconnect.label().is_none());
        }
        n.input(Pointer::button(210., 260., true));
        n.wifi_reconnect.observe(Link::Offline);
        n.input(Pointer::button(210., 260., false));
        assert!(!n.wifi_reconnect.take_request());
        n.input(Pointer::button(210., 260., true));
        n.wifi_reconnect.observe(Link::Online(None));
        n.wifi_reconnect.observe(Link::Offline);
        n.input(Pointer::button(210., 260., false));
        assert!(!n.wifi_reconnect.take_request());
        tap(&mut n);
        n.wifi_reconnect.observe(Link::Online(None));
        assert!(!n.wifi_reconnect.take_request());
    }

    #[test]
    fn retry_is_single_use_and_reports_wifi_independently_of_the_broker() {
        let mut n = panel();
        n.wifi_reconnect.observe(Link::NoAddress);
        assert!(matches!(n.wifi_reconnect.label(), Some(Key::WifiReconnect)));
        tap(&mut n);
        tap(&mut n);
        assert!(n.wifi_reconnect.take_request());
        tap(&mut n);
        assert!(!n.wifi_reconnect.take_request());
        assert!(matches!(
            n.wifi_reconnect.label(),
            Some(Key::WifiReconnecting)
        ));
        let now = Instant::now();
        n.wifi_reconnect
            .finish(Some(Event::Error(Failure::Timeout)), now);
        tap(&mut n);
        assert!(!n.wifi_reconnect.take_request());
        assert!(matches!(
            n.wifi_reconnect.label(),
            Some(Key::WifiUnavailable)
        ));
        assert!(n.wifi_reconnect.expire(now + Duration::from_secs(3)));
        tap(&mut n);
        assert!(n.wifi_reconnect.take_request());
        n.wifi_reconnect.finish(Some(Event::Connected), now);
        assert!(matches!(n.wifi_reconnect.label(), Some(Key::WifiConnected)));
        assert!(n.wifi_reconnect.expire(now + Duration::from_secs(3)));
        assert!(n.wifi_reconnect.label().is_none());
        assert!(!n.mqtt_report.busy());
        assert!(n.wifi.take_request().is_none());
    }

    #[test]
    fn new_observation_clears_a_contradictory_reconnect_result() {
        let mut nav = panel();
        nav.wifi_reconnect.observe(Link::NoAddress);
        tap(&mut nav);
        assert!(nav.wifi_reconnect.take_request());
        nav.wifi_reconnect
            .finish(Some(Event::Connected), Instant::now());
        assert!(nav.wifi_reconnect.observe(Link::Offline));
        assert!(matches!(
            nav.wifi_reconnect.label(),
            Some(Key::WifiReconnect)
        ));
        tap(&mut nav);
        assert!(nav.wifi_reconnect.take_request());
        nav.wifi_reconnect
            .finish(Some(Event::Error(Failure::Timeout)), Instant::now());
        assert!(nav.wifi_reconnect.observe(Link::Online(None)));
        assert!(nav.wifi_reconnect.label().is_none());
    }

    #[test]
    fn cancelled_touch_page_exit_and_late_reply_never_trigger_a_retry() {
        let mut n = panel();
        n.wifi_reconnect.observe(Link::Offline);
        n.input(Pointer::button(210., 260., true));
        n.input(Pointer::Cancel);
        n.input(Pointer::button(210., 260., false));
        assert!(!n.wifi_reconnect.take_request());
        tap(&mut n);
        assert!(n.wifi_reconnect.take_request());
        for down in [true, false] {
            n.input(Pointer::button(60., 60., down));
        }
        assert_eq!(n.page, Page::Menu);
        n.wifi_reconnect
            .finish(Some(Event::Connected), Instant::now());
        assert!(!n.wifi_reconnect.waiting());
        assert!(n.wifi_reconnect.label().is_none());
    }
}
