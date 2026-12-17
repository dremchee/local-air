//! Automatic UTC. DNS and the single UDP exchange run off the sensor thread.
use super::{policy::Network, sntp, Anchor};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs},
    sync::{mpsc, Arc, Weak},
    thread,
    time::{Duration, Instant},
};

const INTERVAL: u64 = 16;
const PUBLIC_TIMEOUT: Duration = Duration::from_secs(16);
const HOUR: u64 = 3600;
// Tried in order within one attempt. Some networks drop UDP to one operator
// only, so the next name is tried after any failure except a server's
// refusal. The last entry is Cloudflare's anycast NTP address, reachable
// when every name fails to resolve.
const PUBLIC: [Host; 3] = [
    Host::Name(Cow::Borrowed("time.cloudflare.com")),
    Host::Name(Cow::Borrowed("pool.ntp.org")),
    Host::Fixed(Ipv4Addr::new(162, 159, 200, 123)),
];

#[derive(Clone)]
enum Host {
    Name(Cow<'static, str>),
    Fixed(Ipv4Addr),
}

// Servers from time.json replace both DHCP and the public list. They may be
// on the local network.
fn custom_hosts(servers: &[String]) -> Vec<Host> {
    servers
        .iter()
        .map(|s| match s.parse() {
            Ok(ip) => Host::Fixed(ip),
            Err(_) => Host::Name(Cow::Owned(s.clone())),
        })
        .collect()
}

fn usable(ip: Ipv4Addr) -> bool {
    !(ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() || ip.is_broadcast())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Status {
    #[default]
    Off,
    Checking,
    RetryWait,
    Unavailable,
    Conflict,
    Failed,
    Synced,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Checking => "checking",
            Self::RetryWait | Self::Unavailable => "unavailable",
            Self::Conflict => "conflict",
            Self::Failed => "failed",
            Self::Synced => "synced",
        }
    }
}

fn public(ip: Ipv4Addr) -> bool {
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_documentation()
        && !matches!(
            ip.octets(),
            [0 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [192, 0, 0, _]
                | [192, 88, 99, _]
                | [198, 18..=19, ..]
        )
}

type Reply = io::Result<(Instant, u64)>;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    #[default]
    Public,
    Resolved(Ipv4Addr),
    Dhcp(Ipv4Addr),
}

// Keep the resolver's preference on the first attempt. On a retry walk
// the numeric ring of *current* public addresses. DNS order, duplicates and
// removed answers cannot pin the client to a failed address.
fn public_server(
    answers: impl Iterator<Item = SocketAddr>,
    previous: Option<Ipv4Addr>,
    custom: bool,
) -> Option<Ipv4Addr> {
    let allowed = |ip: Ipv4Addr| if custom { usable(ip) } else { public(ip) };
    let mut ips = answers.filter_map(|addr| match addr {
        SocketAddr::V4(v4) if allowed(*v4.ip()) => Some(*v4.ip()),
        _ => None,
    });
    let Some(last) = previous else {
        return ips.next();
    };
    ips.min_by_key(|&ip| (ip <= last, ip))
}

/// Walk the public hosts until one answers. `server` is the last address
/// tried, so a failure is still attributed to an endpoint.
fn query_public(
    hosts: &[Host],
    custom: bool,
    previous: Option<Ipv4Addr>,
    active: &Weak<()>,
    resolve: impl Fn(&str) -> io::Result<Vec<SocketAddr>>,
    sample: impl Fn(SocketAddrV4) -> Reply,
) -> Attempt {
    let mut server = None;
    let mut last: Reply = Err(io::ErrorKind::AddrNotAvailable.into());
    for host in hosts {
        if active.upgrade().is_none() {
            return Attempt {
                server,
                reply: Err(io::ErrorKind::Interrupted.into()),
            };
        }
        let ip = match host {
            Host::Fixed(ip) => *ip,
            Host::Name(name) => match resolve(name) {
                Ok(answers) => match public_server(answers.into_iter(), previous, custom) {
                    Some(ip) => ip,
                    None => {
                        last = Err(io::ErrorKind::AddrNotAvailable.into());
                        continue;
                    }
                },
                Err(e) => {
                    last = Err(e);
                    continue;
                }
            },
        };
        if active.upgrade().is_none() {
            return Attempt {
                server,
                reply: Err(io::ErrorKind::Interrupted.into()),
            };
        }
        server = Some(ip);
        last = sample(SocketAddrV4::new(ip, 123));
        match &last {
            Ok(_) => break,
            Err(e) if sntp::refused(e) => break,
            Err(_) => {}
        }
    }
    Attempt {
        server,
        reply: last,
    }
}

struct Attempt {
    server: Option<Ipv4Addr>,
    reply: Reply,
}

impl Source {
    fn query(self, active: Weak<()>, previous: Option<Ipv4Addr>, servers: &[String]) -> Attempt {
        let ip = match self {
            Self::Dhcp(ip) | Self::Resolved(ip) => ip,
            Self::Public => {
                let custom = custom_hosts(servers);
                return query_public(
                    if custom.is_empty() { &PUBLIC } else { &custom },
                    !custom.is_empty(),
                    previous,
                    &active,
                    |name| Ok((name, 123).to_socket_addrs()?.collect()),
                    sntp::query,
                );
            }
        };
        if active.upgrade().is_none() {
            return Attempt {
                server: None,
                reply: Err(io::ErrorKind::Interrupted.into()),
            };
        }
        Attempt {
            server: Some(ip),
            reply: sntp::query(SocketAddrV4::new(ip, 123)),
        }
    }
}

struct Worker {
    active: Option<Arc<()>>,
    result: mpsc::Receiver<Attempt>,
}

impl Worker {
    fn start(source: Source, previous: Option<Ipv4Addr>, servers: Vec<String>) -> io::Result<Self> {
        let active = Arc::new(());
        let token = Arc::downgrade(&active);
        let (tx, result) = mpsc::channel();
        thread::Builder::new().name("utc".into()).spawn(move || {
            let _ = tx.send(source.query(token, previous, &servers));
        })?;
        Ok(Self {
            active: Some(active),
            result,
        })
    }
}

#[derive(Default)]
struct Retry {
    seconds: u64,
    until: Option<Instant>,
}

impl Retry {
    fn ready(&self, now: Instant) -> bool {
        self.until.is_none_or(|t| now >= t)
    }

    fn fail(&mut self, now: Instant) {
        self.seconds = (self.seconds * 2).clamp(30, HOUR);
        self.until = Some(now + Duration::from_secs(self.seconds));
    }
}

#[derive(Default)]
pub(super) struct Client {
    status: Status,
    error: Option<&'static str>,
    last_public: Option<Ipv4Addr>,
    network: Option<Network>,
    source: Source,
    worker: Option<Worker>,
    public_deadline: Option<Instant>,
    // At most one outstanding resolver. A cancelled lookup can finish
    // independently of numeric DHCP queries on the next network.
    cancelled_public: Option<Worker>,
    first: Option<Anchor>,
    due: Option<Instant>,
    // Reachability can differ by LAN. Keep unexpired limits when returning
    // to A, without penalizing a different server on B.
    // Give each remaining lease entry a turn before revisiting earlier entries.
    next_dhcp: usize,
    dhcp: BTreeMap<Ipv4Addr, Retry>,
    public_retry: BTreeMap<Vec<IpAddr>, Retry>,
    public_limit: Option<Instant>,
    revision: u64,
}

impl Client {
    pub fn status(&self) -> Status {
        self.status
    }

    pub fn synced_on(&self, network: &Network) -> bool {
        self.status == Status::Synced && self.network.as_ref() == Some(network)
    }

    pub fn error(&self) -> Option<&'static str> {
        match self.status {
            Status::RetryWait => Some("retry_wait"),
            _ => self.error,
        }
    }

    pub fn source_name(&self) -> Option<&'static str> {
        match self.status {
            Status::Off | Status::Checking | Status::RetryWait => None,
            _ if self.network.as_ref().is_some_and(|n| !n.servers.is_empty()) => Some("custom"),
            _ => Some(match self.source {
                Source::Dhcp(_) => "dhcp",
                Source::Public | Source::Resolved(_) => "public",
            }),
        }
    }

    pub fn lost_clock(&mut self) {
        if self.status == Status::Synced {
            self.finish(Status::Checking);
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn retry(&mut self) -> &mut Retry {
        match self.source {
            Source::Dhcp(ip) => self.dhcp.entry(ip).or_default(),
            Source::Public | Source::Resolved(_) => {
                let dns = self
                    .network
                    .as_ref()
                    .map(|n| n.dns.clone())
                    .unwrap_or_default();
                self.public_retry.entry(dns).or_default()
            }
        }
    }

    fn refuse(&mut self, now: Instant) {
        let until = now + Duration::from_secs(HOUR);
        match self.source {
            Source::Dhcp(_) => {
                let retry = self.retry();
                retry.seconds = HOUR;
                retry.until = Some(until);
            }
            // A public service's refusal also applies after a DNS change.
            Source::Public | Source::Resolved(_) => self.public_limit = Some(until),
        }
    }

    pub fn finish(&mut self, status: Status) {
        self.schedule(status, Instant::now());
    }

    fn schedule(&mut self, status: Status, now: Instant) {
        self.status = status;
        self.error = (status == Status::Unavailable).then_some("stale_sample");
        if status == Status::Synced {
            self.last_public = None;
        }
        self.first = None;
        self.due = Some(now + Duration::from_secs(INTERVAL));
        match status {
            Status::Synced => {
                self.next_dhcp = 0;
                *self.retry() = Retry::default();
                self.due = Some(now + Duration::from_secs(HOUR));
            }
            Status::Off | Status::Checking | Status::RetryWait => {}
            Status::Unavailable | Status::Conflict => self.retry().fail(now),
            Status::Failed => {
                // Linux or RTC rejected the write. Trying a different network
                // service cannot repair a local write failure.
                self.retry().fail(now);
                self.due = self.retry().until;
            }
        }
        if matches!(status, Status::Unavailable | Status::Conflict) {
            if let (Source::Dhcp(ip), Some(network)) = (self.source, &self.network) {
                if let Some(position) = network.local.iter().position(|&server| server == ip) {
                    self.next_dhcp = position + 1;
                }
            } else {
                self.next_dhcp = 0;
            }
        }
    }

    fn select(&self, now: Instant) -> Option<Source> {
        if self.due.is_some_and(|t| now < t) {
            return None;
        }
        // Never switch sources halfway through a pair, even when DHCP recovers.
        if self.first.is_some() {
            return Some(self.source);
        }
        let network = self.network.as_ref()?;
        let next = self.next_dhcp.min(network.local.len());
        let eligible = |servers: &[Ipv4Addr]| {
            servers
                .iter()
                .copied()
                .find(|ip| self.dhcp.get(ip).is_none_or(|r| r.ready(now)))
                .map(Source::Dhcp)
        };
        let custom = !network.servers.is_empty();
        let fixed = network
            .servers
            .iter()
            .any(|s| s.parse::<Ipv4Addr>().is_ok());
        let public = ((!network.dns.is_empty() || fixed)
            && self.cancelled_public.is_none()
            && self.public_limit.is_none_or(|t| now >= t)
            && self
                .public_retry
                .get(&network.dns)
                .is_none_or(|r| r.ready(now)))
        .then_some(Source::Public);
        if custom {
            return public;
        }
        eligible(&network.local[next..])
            .or(public)
            .or_else(|| eligible(&network.local[..next]))
    }

    pub fn poll(&mut self, origin: Instant, network: Option<Network>) -> Option<Anchor> {
        let previous = self.last_public;
        let servers = network
            .as_ref()
            .map(|n| n.servers.clone())
            .unwrap_or_default();
        self.poll_with(origin, network, Instant::now, |source| {
            Worker::start(source, previous, servers)
        })
    }

    fn poll_with(
        &mut self,
        origin: Instant,
        network: Option<Network>,
        now: impl Fn() -> Instant,
        launch: impl FnOnce(Source) -> io::Result<Worker>,
    ) -> Option<Anchor> {
        let enabled = network.is_some();
        let changed = enabled && self.network != network;
        self.network = network;
        if changed {
            let now = now();
            self.dhcp.retain(|_, r| !r.ready(now));
            self.public_retry.retain(|_, r| !r.ready(now));
            // The DHCP script writes resolv.conf one nameserver at a time.
            // Wait one interval for it to settle before starting a new pair.
            self.schedule(Status::Checking, now);
        }
        if !enabled || changed {
            self.next_dhcp = 0;
            if self.status != Status::Off {
                self.revision = self.revision.wrapping_add(1);
            }
            self.lost_clock();
            self.status = Status::Off;
            self.last_public = None;
            self.error = None;
            self.first = None;
            if let Some(worker) = &mut self.worker {
                worker.active = None;
                if self.source == Source::Public {
                    self.cancelled_public = self.worker.take();
                }
            }
        }
        if enabled && self.status == Status::Off {
            self.status = Status::Checking;
        }

        if let Some(old) = &self.cancelled_public {
            match old.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {}
                reply => {
                    self.cancelled_public = None;
                    if matches!(reply, Ok(Attempt {reply: Err(ref error), ..}) if sntp::refused(error))
                    {
                        self.public_limit = Some(now() + Duration::from_secs(HOUR));
                    }
                }
            }
        }

        if let Some(worker) = &self.worker {
            let attempt = match worker.result.try_recv() {
                Ok(reply) => reply,
                Err(mpsc::TryRecvError::Empty) => {
                    if self.source == Source::Public {
                        let at = now();
                        if self.public_deadline.is_some_and(|limit| at >= limit) {
                            // getaddrinfo cannot be interrupted. Revoke permission
                            // to send UDP and drain the one late result as on roam.
                            self.cancelled_public = self.worker.take();
                            if let Some(old) = &mut self.cancelled_public {
                                old.active = None;
                            }
                            self.schedule(Status::Unavailable, at);
                            self.error = Some("public_timeout");
                        }
                    }
                    return None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let cancelled = worker.active.is_none();
                    self.worker = None;
                    if !cancelled {
                        self.schedule(Status::Unavailable, now());
                        self.error = Some("worker");
                    }
                    return None;
                }
            };
            let cancelled = worker.active.is_none();
            self.worker = None;
            if cancelled {
                // A late numeric reply must not restart the settling interval.
                if attempt.reply.as_ref().is_err_and(sntp::refused) {
                    self.refuse(now());
                }
                return None;
            }
            // DNS may rotate addresses. Corroborate the first sample with
            // the same numeric endpoint, resolving afresh for the next pair.
            if self.source == Source::Public {
                if let Some(ip) = attempt.server {
                    self.last_public = Some(ip);
                    self.source = Source::Resolved(ip);
                } else {
                    self.schedule(Status::Unavailable, now());
                    self.error = Some(
                        if attempt
                            .reply
                            .is_err_and(|e| e.kind() == io::ErrorKind::AddrNotAvailable)
                        {
                            "no_public_ipv4"
                        } else {
                            "dns"
                        },
                    );
                    return None;
                }
            }
            return self.receive(origin, now(), attempt.reply);
        }

        if enabled {
            let at = now();
            let Some(source) = self.select(at) else {
                // A returning network can finish settling before any of its
                // servers may be contacted. No request is in flight. Calling
                // schedule here would extend the previous retry interval.
                if self.status == Status::Checking && self.due.is_none_or(|due| at >= due) {
                    self.status = Status::RetryWait;
                }
                return None;
            };
            self.source = source;
            self.status = Status::Checking;
            self.error = None;
            match launch(self.source) {
                Ok(worker) => {
                    self.public_deadline =
                        (source == Source::Public).then_some(at + PUBLIC_TIMEOUT);
                    self.worker = Some(worker);
                }
                Err(_) => {
                    self.schedule(Status::Unavailable, now());
                    self.error = Some("worker");
                }
            }
        }
        None
    }

    fn receive(&mut self, origin: Instant, now: Instant, reply: Reply) -> Option<Anchor> {
        let (at, ms) = match reply {
            Ok((at, ms)) if at >= origin && at <= now && now - at <= Duration::from_secs(5) => {
                (at, ms)
            }
            other => {
                self.schedule(Status::Unavailable, now);
                if let Err(error) = other {
                    use io::ErrorKind::*;
                    self.error = Some(if sntp::refused(&error) {
                        self.refuse(now);
                        "server_backoff"
                    } else {
                        match error.kind() {
                            WouldBlock | TimedOut => "udp_timeout",
                            ConnectionRefused => "udp_refused",
                            InvalidData => "invalid_reply",
                            _ => "io",
                        }
                    });
                }
                return None;
            }
        };
        let tick = at.duration_since(origin).as_millis() as u64;
        let sample = Anchor { tick, ms };
        let previous = self.first.take();
        self.schedule(Status::Checking, now);
        let Some(previous) =
            previous.filter(|a| (INTERVAL * 1000..=60_000).contains(&tick.saturating_sub(a.tick)))
        else {
            self.first = Some(sample);
            return None;
        };
        if !previous.advances(tick, ms) {
            self.schedule(Status::Conflict, now);
            return None;
        }
        Some(sample)
    }
}

#[cfg(test)]
mod tests;
