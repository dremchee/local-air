//! Passive indication of the local network. Never scan or probe an Internet host.
use super::{current_ssid, field, has_ip, Control};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Offline,
    Joining,
    NoAddress,
    Online(Option<u8>),
}

#[derive(Default)]
pub enum Association {
    #[default]
    Unknown,
    Disconnected,
    Connected(String),
}

#[derive(Default)]
pub struct Observation {
    pub link: Link,
    pub association: Association,
    /// The leased IPv4 address, when the supplicant reports a usable one.
    pub address: Option<std::net::Ipv4Addr>,
}

pub(super) fn dbm(level: i16) -> Option<i16> {
    match level {
        -126..=-1 => Some(level),
        130..=255 => Some(level - 256),
        _ => None,
    }
}

pub(super) fn bars(level: i16) -> u8 {
    match dbm(level) {
        Some(-60..) => 4,
        Some(-80..) => 3,
        Some(-90..) => 2,
        _ => 1,
    }
}

fn kernel_signal(wireless: &str) -> Option<i16> {
    let line = wireless
        .lines()
        .find_map(|s| s.trim_start().strip_prefix("wlan0:"))?;
    let level = line.split_whitespace().nth(2)?.trim_end_matches('.');
    dbm(level.parse().ok()?)
}

impl Link {
    pub fn observe() -> Self {
        Observation::observe().link
    }

    pub fn from_kernel() -> Self {
        if std::fs::read_to_string("/sys/class/net/wlan0/operstate").is_ok_and(|s| s.trim() == "up")
        {
            Self::Online(Self::strength(None))
        } else {
            Self::Offline
        }
    }

    fn strength(response: Option<&str>) -> Option<u8> {
        response
            .and_then(|s| field(s, "RSSI=")?.parse().ok())
            .and_then(dbm)
            .or_else(|| kernel_signal(&std::fs::read_to_string("/proc/net/wireless").ok()?))
            .map(bars)
    }

    fn status(status: &str, strength: impl FnOnce() -> Option<u8>) -> Option<Self> {
        Some(match field(status, "wpa_state=")? {
            "COMPLETED" if has_ip(status) => Self::Online(strength()),
            "COMPLETED" => Self::NoAddress,
            "AUTHENTICATING" | "ASSOCIATING" | "ASSOCIATED" | "4WAY_HANDSHAKE"
            | "GROUP_HANDSHAKE" => Self::Joining,
            _ => Self::Offline,
        })
    }

    pub(crate) fn icon(self, elapsed: Duration) -> &'static str {
        let level = match self {
            Self::Offline => return "wifi_disconnected",
            Self::NoAddress => return "wifi_unusable",
            Self::Joining => ((elapsed.as_millis() / 500 + 1) % 4 + 1) as u8,
            Self::Online(level) => level.unwrap_or(4),
        };
        match level {
            1 => "wifi_signal1",
            2 => "wifi_signal2",
            3 => "wifi_signal3",
            _ => "wifi_signal4",
        }
    }
}

impl Observation {
    fn read(ctrl: &Control) -> Option<Self> {
        Self::parse(&ctrl.request("STATUS").ok()?, || {
            Link::strength(ctrl.request("SIGNAL_POLL").ok().as_deref())
        })
    }

    fn parse(state: &str, strength: impl FnOnce() -> Option<u8>) -> Option<Self> {
        let link = Link::status(state, strength)?;
        let address = field(state, "ip_address=")
            .and_then(|s| s.parse().ok())
            .filter(|_| has_ip(state));
        Some(Self {
            link,
            address,
            association: match field(state, "wpa_state=") {
                Some("DISCONNECTED" | "INACTIVE" | "INTERFACE_DISABLED") => {
                    Association::Disconnected
                }
                _ => current_ssid(state)
                    .map(Association::Connected)
                    .unwrap_or_default(),
            },
        })
    }

    /// The caller is the station worker in its private session directory.
    pub fn observe_station() -> Self {
        let Some(station) = super::Station::detect(std::path::Path::new("."), 0) else {
            return Self::observe();
        };
        let mut sample = Self::reported(&station, || {
            let signal = Control::open().and_then(|mut ctrl| {
                ctrl.scan_only = true;
                ctrl.request("SIGNAL_POLL")
            });
            Link::strength(signal.ok().as_deref())
        })
        .unwrap_or_else(Self::observe);
        sample.check_lease(&station);
        sample
    }

    /// What the supervisor saw. It looks every five seconds, too rarely to
    /// follow a connection in progress, so only a working one counts.
    pub(super) fn reported(
        station: &super::Station,
        strength: impl FnOnce() -> Option<u8>,
    ) -> Option<Self> {
        Self::parse(&station.status()?, strength).filter(|o| matches!(o.link, Link::Online(_)))
    }

    pub(super) fn check_lease(&mut self, station: &super::Station) {
        if matches!(self.link, Link::Online(_)) && !station.lease_ready() {
            self.link = Link::NoAddress;
        }
    }

    /// May block on the local control socket. Only call from a worker.
    pub fn observe() -> Self {
        Control::open()
            .ok()
            .and_then(|mut ctrl| {
                ctrl.scan_only = true;
                Self::read(&ctrl)
            })
            .unwrap_or_else(|| Self {
                link: Link::from_kernel(),
                ..Default::default()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_signal_thresholds_and_kernel_encoding() {
        for (level, expected) in [(-91, 1), (-90, 2), (-81, 2), (-80, 3), (-61, 3), (-60, 4)] {
            assert_eq!(bars(level), expected);
            assert_eq!(bars(256 + level), expected);
        }
        let data = " wlan1: 0000 50. -20. -90.\n wlan0: 0000 61. -72. -90.";
        assert_eq!(kernel_signal(data), Some(-72));
        assert_eq!(kernel_signal("wlan0: 0000 12 171 0"), Some(-85));
        for n in [0, 42, 128, -127, -256, 1000] {
            assert_eq!(kernel_signal(&format!("wlan0: 0000 0 {n} 0")), None);
        }
    }

    #[test]
    fn local_association_is_separate_from_signal_and_address() {
        for (state, want) in [
            ("INACTIVE", Link::Offline),
            ("SCANNING", Link::Offline),
            ("4WAY_HANDSHAKE", Link::Joining),
            ("ASSOCIATING", Link::Joining),
            ("COMPLETED", Link::NoAddress),
        ] {
            let text = format!("wpa_state={state}\nip_address=169.254.1.1\n");
            assert_eq!(Link::status(&text, || panic!()), Some(want));
        }
        assert_eq!(Link::status("FAIL", || panic!()), None);
        assert_eq!(
            Link::status("wpa_state=COMPLETED\nip_address=10.0.0.2", || Some(1)),
            Some(Link::Online(Some(1)))
        );
    }

    #[test]
    fn observation_only_queries_association_and_signal() {
        use std::{os::unix::net::UnixDatagram, thread};
        let dir = std::env::temp_dir().join(format!("air-link-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("test");
        let server = UnixDatagram::bind(&path).unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let worker = thread::spawn(move || {
            for (request, response) in [
                (
                    "STATUS",
                    "wpa_state=COMPLETED\nid=1\nssid=home\nip_address=192.0.2.1\n",
                ),
                ("SIGNAL_POLL", "RSSI=-83\nLINKSPEED=42\n"),
                ("STATUS", "wpa_state=COMPLETED\nid=1\nssid=\\xd0\\x90\n"),
                ("STATUS", "wpa_state=COMPLETED\nssid=unconfirmed\n"),
                ("STATUS", "wpa_state=COMPLETED\nid=1\nssid=\\xff\n"),
                ("STATUS", "wpa_state=DISCONNECTED\n"),
            ] {
                let mut buf = [0; 64];
                let (n, sender) = server.recv_from(&mut buf).unwrap();
                assert_eq!(&buf[..n], request.as_bytes());
                server
                    .send_to(response.as_bytes(), sender.as_pathname().unwrap())
                    .unwrap();
            }
        });
        let mut ctrl = Control::at(&path).ok().unwrap();
        ctrl.scan_only = true;
        for (link, current) in [
            (Link::Online(Some(2)), Some("home")),
            (Link::NoAddress, Some("А")),
            (Link::NoAddress, None),
            (Link::NoAddress, None),
            (Link::Offline, None),
        ] {
            let observation = Observation::read(&ctrl).unwrap();
            assert_eq!(observation.link, link);
            match observation.association {
                Association::Connected(ssid) => assert_eq!(Some(ssid.as_str()), current),
                Association::Disconnected => assert_eq!(link, Link::Offline),
                Association::Unknown => assert!(current.is_none() && link != Link::Offline),
            }
        }
        worker.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn joining_cycles_without_changing_the_link() {
        for (ms, icon) in [
            (0, "wifi_signal2"),
            (499, "wifi_signal2"),
            (500, "wifi_signal3"),
            (1000, "wifi_signal4"),
            (1500, "wifi_signal1"),
            (2000, "wifi_signal2"),
        ] {
            assert_eq!(Link::Joining.icon(Duration::from_millis(ms)), icon);
        }
    }
}
