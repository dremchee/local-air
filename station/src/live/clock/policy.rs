//! The existing automatic clock setting is the only network time opt-in.
//! Validate the local profile independently from the screen and from HTTP.
use super::{internet::Status, Anchor, Archive, Clock, Reference, TOLERANCE};
use air_sensors::archive::CLOCK;
use serde::Deserialize;
use std::{
    fs::OpenOptions,
    io::Read,
    net::{IpAddr, Ipv4Addr},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

#[derive(Deserialize)]
struct Profile {
    version: u8,
    clock: Settings,
    #[serde(default)]
    setup_pending: bool,
}
#[derive(Deserialize)]
struct Settings {
    automatic: bool,
}

pub(super) fn automatic(path: &Path, uid: u32) -> bool {
    automatic_in(crate::live::profile::read(path, uid).as_deref())
}

pub(super) fn automatic_in(snapshot: Option<&[u8]>) -> bool {
    snapshot.is_some_and(|bytes| {
        serde_json::from_slice::<Profile>(bytes)
            .is_ok_and(|p| p.version == 1 && !p.setup_pending && p.clock.automatic)
    })
}

/// The furthest a date is corrected without the owner: from the last record
/// on a start without a clock, or from a running clock.
const MAX_STEP: u64 = 86_400_000;
/// Two pairs of replies up to an hour apart, with the drift of the CGS1.
const PAIRS_AGREE: u64 = 1000;

/// Two consistent network replies are evidence of continuity, not authenticity.
/// One pair cannot move a running clock out of the archive's tolerance, nor
/// any clock behind the last record: a second one, asked after a pause, has to
/// name the same time.
pub(super) fn target(
    clock: &mut Clock,
    db: &Archive,
    sample: Anchor,
    tick: u64,
) -> Result<(u64, Status), Status> {
    if tick < sample.tick || tick - sample.tick > 5000 {
        return Err(Status::Unavailable);
    }
    let target = sample.expected(tick);
    if !CLOCK.contains(&target) {
        return Err(Status::Conflict);
    }
    // What the network says has to be confirmed by what it said before.
    let confirmed = |clock: &mut Clock| {
        clock.offer.replace(sample).is_some_and(|first| {
            tick >= first.tick && target.abs_diff(first.expected(tick)) <= PAIRS_AGREE
        })
    };
    match clock.reference {
        Reference::Waiting { .. } if !clock.can_recover() => Err(Status::Checking),
        Reference::Waiting { .. } => {
            let last = db.clock_floor_ms();
            // The clock was ahead when it dated the last record.
            let behind = target < last;
            if db.has_history() && target.abs_diff(last) > MAX_STEP || behind && !confirmed(clock) {
                return Err(Status::Conflict);
            }
            clock.offer = None;
            Ok((target, Status::Synced))
        }
        Reference::Known(anchor) => {
            let expected = anchor.expected(tick);
            let delta = target.abs_diff(expected);
            if delta > TOLERANCE {
                return match confirmed(clock) && delta <= MAX_STEP {
                    true => Ok((target, Status::Synced)),
                    false => Err(Status::Conflict),
                };
            }
            clock.offer = None;
            if clock.trusted && delta <= 250 {
                return Err(Status::Synced);
            }
            // Avoid repeating a sample. Converge over independent pairs.
            let step = target.clamp(expected.saturating_sub(500), expected.saturating_add(500));
            Ok((
                step,
                if step.abs_diff(target) <= 250 {
                    Status::Synced
                } else {
                    Status::Checking
                },
            ))
        }
    }
}

// A short-lived comparison key only. Never log the resolver configuration
// or forward it to the API. DHCP option 42 works even without DNS.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Network {
    pub lease: Option<Vec<u8>>,
    pub local: Vec<Ipv4Addr>,
    pub dns: Vec<IpAddr>,
    /// Servers chosen in the web interface. When set, only these are asked.
    pub servers: Vec<String>,
}

impl Network {
    pub fn read(local: Vec<Ipv4Addr>, path: &Path, servers: Vec<String>) -> Option<Self> {
        let dns = nameservers(path).unwrap_or_default();
        let fixed = servers.iter().any(|s| s.parse::<Ipv4Addr>().is_ok());
        (!local.is_empty() || !dns.is_empty() || fixed).then_some(Self {
            lease: None,
            local,
            dns,
            servers,
        })
    }
}

/// time.json sits next to display.json. A bad profile means the defaults.
pub(super) fn servers(display: &Path, uid: u32) -> Vec<String> {
    let path = display.with_file_name(air_offsets::time::FILE);
    air_offsets::time::Servers::parse(crate::live::profile::read(&path, uid).as_deref()).servers
}

fn nameservers(path: &Path) -> Option<Vec<IpAddr>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(4097).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 4096 {
        return None;
    }
    let mut servers = Vec::new();
    for line in bytes.split(|&v| v == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let mut fields = line.split(['#', ';']).next()?.split_ascii_whitespace();
        if fields.next() != Some("nameserver") {
            continue;
        }
        if let Some(ip) = fields.next().and_then(|v| v.parse::<IpAddr>().ok()) {
            if !ip.is_unspecified() && !servers.contains(&ip) {
                servers.push(ip);
            }
        }
    }
    Some(servers)
}

/// udhcpc's current lease is advisory. Neither a hostname nor the gateway is
/// a time server by default. A stale local address cannot be bound after roam.
pub(super) fn lan_servers(
    lease: &[u8],
    assigned: impl FnOnce(Ipv4Addr) -> bool,
) -> Option<Vec<Ipv4Addr>> {
    if lease.len() > 256 {
        return None;
    }
    let (own, servers) = std::str::from_utf8(lease)
        .ok()?
        .strip_suffix('\n')?
        .split_once(' ')?;
    let own = own.parse::<Ipv4Addr>().ok()?;
    let mut valid = Vec::new();
    for field in servers.split(' ') {
        let ip = field.parse::<Ipv4Addr>().ok()?;
        if !ip.is_private() || ip == own || valid.contains(&ip) || valid.len() == 15 {
            return None;
        }
        valid.push(ip);
    }
    (own.is_private() && assigned(own)).then_some(valid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{symlink, MetadataExt, PermissionsExt},
    };
    #[test]
    fn only_a_saved_automatic_clock_enables_network_access() {
        crate::supervisor::shutdown::fixture("auto-clock", |_, dir| {
            let path = dir.join("display.json");
            let uid = fs::metadata(dir).unwrap().uid();
            let read = || automatic(&path, uid);
            assert!(!read());
            fs::write(&path, []).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            for bad in [
                r#"{"version":1,"automatic":true}"#,
                r#"{"version":1,"automatic":true,"clock":{"automatic":false}}"#,
                r#"{"version":2,"clock":{"automatic":true}}"#,
                r#"{"version":1,"setup_pending":true,"clock":{"automatic":true}}"#,
                "{",
            ] {
                fs::write(&path, bad).unwrap();
                assert!(!read());
            }
            fs::write(
                &path,
                r#"{"version":1,"automatic":false,"clock":{"automatic":true,"zone":42}}"#,
            )
            .unwrap();
            assert!(read());
            assert!(!automatic(&path, uid ^ 1));
            let link = dir.join("link");
            symlink(&path, &link).unwrap();
            assert!(!automatic(&link, uid));
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(!read());
        });
    }

    #[test]
    fn only_an_explicit_server_for_the_assigned_address_is_used() {
        let own = |ip: std::net::Ipv4Addr| ip.octets() == [192, 168, 2, 7];
        assert_eq!(
            lan_servers(b"192.168.2.7 192.168.2.1\n", own).unwrap(),
            [Ipv4Addr::new(192, 168, 2, 1)]
        );
        assert_eq!(
            lan_servers(b"192.168.2.7 172.16.0.5 10.1.2.3 192.168.2.1\n", own).unwrap(),
            [
                Ipv4Addr::new(172, 16, 0, 5),
                Ipv4Addr::new(10, 1, 2, 3),
                Ipv4Addr::new(192, 168, 2, 1),
            ]
        );
        let mut lease = "192.168.2.7".to_owned();
        for last in 100..115 {
            lease.push_str(&format!(" 192.168.100.{last}"));
        }
        assert_eq!(
            lan_servers(format!("{lease}\n").as_bytes(), own)
                .unwrap()
                .len(),
            15
        );
        assert!(lan_servers(format!("{lease} 10.1.1.1\n").as_bytes(), own).is_none());
        for bad in [
            "192.168.2.7 10.1.2.3 10.1.2.3",
            "192.168.2.7 10.1.2.3  172.16.0.5",
            "192.168.2.7 10.1.2.3 8.8.8.8",
            "192.168.2.7",
            "192.168.2.7 192.168.2.7",
            "192.168.2.4 192.168.2.1",
            "192.168.2.7 invalid",
            "192.168.2.7 224.0.0.1",
            "192.168.2.7 8.8.8.8",
            "192.168.2.7 127.0.0.1",
            "192.168.2.7 10.0.0.1 extra",
        ] {
            assert!(lan_servers(format!("{bad}\n").as_bytes(), own).is_none());
        }
    }
}
