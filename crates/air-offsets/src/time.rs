//! Schema of time.json: NTP servers chosen in the web interface. The panel
//! writes it, the station reads it before every automatic clock check.
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

pub const FILE: &str = "time.json";
pub const MAX_SERVERS: usize = 3;
/// Public servers the station asks, in order, after the DHCP ones when no
/// list is set. The last one is an address and works without DNS.
pub const PUBLIC: [&str; 3] = ["time.cloudflare.com", "pool.ntp.org", "162.159.200.123"];

/// An empty list keeps the default sources: DHCP, then public servers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Servers {
    pub version: u8,
    pub servers: Vec<String>,
}

/// A usable IPv4 address, or an ASCII host name. No ports, IPv6 or URLs.
pub fn valid_host(host: &str) -> bool {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return !(ip.is_unspecified()
            || ip.is_loopback()
            || ip.is_multicast()
            || ip.is_broadcast());
    }
    let labels = || host.split('.');
    (1..=253).contains(&host.len())
        && !host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && labels().all(|l| {
            (1..=63).contains(&l.len())
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
}

impl Default for Servers {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl Servers {
    pub fn new(servers: Vec<String>) -> Self {
        Self {
            version: 1,
            servers,
        }
    }

    pub fn valid(&self) -> bool {
        self.version == 1
            && self.servers.len() <= MAX_SERVERS
            && self.servers.iter().all(|s| valid_host(s))
            && self
                .servers
                .iter()
                .enumerate()
                .all(|(i, s)| !self.servers[..i].iter().any(|t| t.eq_ignore_ascii_case(s)))
    }

    /// A missing, unreadable or invalid profile means the default sources.
    pub fn parse(snapshot: Option<&[u8]>) -> Self {
        snapshot
            .filter(|bytes| bytes.len() as u64 <= crate::profile::MAX_BYTES)
            .and_then(|bytes| serde_json::from_slice::<Self>(bytes).ok())
            .filter(Self::valid)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_is_a_valid_empty_v1_profile() {
        let fallback = Servers::new(vec![]);
        assert_eq!(Servers::parse(None), fallback);
        assert_eq!(Servers::parse(Some(b"{}")), fallback);
        assert!(Servers::default().valid());
    }

    #[test]
    fn ignores_profiles_larger_than_the_station_reader_accepts() {
        let list = Servers::new(vec!["ntp.lan".into()]);
        let mut data = serde_json::to_vec(&list).unwrap();
        data.resize(16_384, b' ');
        assert_eq!(Servers::parse(Some(&data)), list);
        data.push(b' ');
        assert!(Servers::parse(Some(&data)).servers.is_empty());
    }

    #[test]
    fn hosts_and_lists() {
        for good in [
            "pool.ntp.org",
            "ntp",
            "192.168.1.1",
            "time-1.example.lan",
            "8.8.8.8",
        ] {
            assert!(valid_host(good), "{good}");
        }
        for bad in [
            "",
            "127.0.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "1.2.3",
            "a..b",
            "-a.org",
            "a-.org",
            "ntp.org:123",
            "udp://ntp.org",
            "фото.рф",
            "::1",
            "a b",
        ] {
            assert!(!valid_host(bad), "{bad}");
        }
        let list = |v: &[&str]| Servers::new(v.iter().map(|s| s.to_string()).collect());
        assert!(list(&[]).valid() && list(&["a", "b", "c"]).valid());
        assert!(!list(&["a", "b", "c", "d"]).valid());
        assert!(!list(&["a.org", "A.org"]).valid());
        let saved = serde_json::to_vec(&list(&["ntp.lan"])).unwrap();
        assert_eq!(Servers::parse(Some(&saved)).servers, ["ntp.lan"]);
        for bad in [
            &b"{"[..],
            br#"{"version":2,"servers":[]}"#,
            br#"{"version":1,"servers":["x y"]}"#,
        ] {
            assert!(Servers::parse(Some(bad)).servers.is_empty());
        }
        assert!(Servers::parse(None).servers.is_empty());
    }
}
