//! The LCD owns configuration. HTTP workers can only submit bounded requests
//! while an operator has enabled pairing on the physical panel.
mod addons;
mod archive;
mod auth;
mod backup_data;
use backup_data as backups;
pub use backup_data::{recover_backup, restore_requires_restart};
mod diagnostics;
mod http;
mod i18n;
pub mod installation;
mod online;
pub use online::{lcd::Firmware, Channel};
pub(crate) use online::{lcd::Phase, Failure as OnlineFailure};
mod ota;
pub mod package;
mod panel;
mod readings;
mod service;
pub use service::Service;
mod settings;
mod time;
mod weather;
use crate::{input::idle::Wake, nav::Navigation, Result};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use settings::Request;
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpListener},
    os::fd::{AsFd, BorrowedFd},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

/// A non-blocking reservation shared by HTTP and LCD operations.
pub(crate) struct Slot<'a>(&'a AtomicBool);
impl<'a> Slot<'a> {
    fn claim(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(flag))
    }
}
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Default)]
pub struct Access {
    active: Option<Arc<AtomicBool>>,
    weather: Option<weather::Check>,
    weather_salt: [u8; 32],
    pub failed: bool,
    pub initial: bool,
    pub address: String,
    pub pending: Option<Approval>,
}

pub enum Purpose {
    Login,
    Install(String),
    Restore,
}

pub struct Approval {
    pub purpose: Purpose,
    pub peer: String,
    pub until: Instant,
    pub reply: mpsc::Sender<bool>,
}
impl Access {
    /// Serialize the reset with direct HTTP writes and ongoing maintenance.
    /// Offline previews without a listener have independent settings directories.
    pub(crate) fn begin_reset(&self, dir: &Path) -> Result<Option<Slot<'static>>> {
        if self.active.is_none() && dir != Path::new(device_paths::CONFIG) {
            return Ok(None);
        }
        if restore_requires_restart() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock).into());
        }
        Slot::claim(&ota::BUSY)
            .map(Some)
            .ok_or_else(|| io::Error::from(io::ErrorKind::WouldBlock).into())
    }

    pub(crate) fn close(&self) {
        if let Some(active) = &self.active {
            active.store(false, Ordering::Release);
        }
    }

    pub fn approve(&mut self, yes: bool) {
        if let Some(p) = self.pending.take() {
            let _ = p.reply.send(yes && Instant::now() < p.until);
        }
    }
}

pub struct Server {
    archive: Arc<archive::Source>,
    locale: Arc<AtomicU8>,
    initial_login: Arc<AtomicBool>,
    approvals: mpsc::Receiver<Approval>,
    incoming: mpsc::Receiver<Request>,
    wake: Arc<Wake>,
    active: Arc<AtomicBool>,
    worker: thread::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| io::Error::other("random unavailable"))?;
    Ok(bytes)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Server {
    pub fn start(
        nav: &mut Navigation,
        bind: SocketAddrV4,
        dir: &Path,
        health: fn() -> Value,
    ) -> Result<Self> {
        let weather_salt = random::<32>()?;
        let ip = *bind.ip();
        if !(ip.is_private() || ip.is_loopback()) {
            return Err("invalid web address".into());
        }
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        // Browsers omit the default port from Host and Origin.
        let host = match listener.local_addr()? {
            std::net::SocketAddr::V4(a) if a.port() == 80 => a.ip().to_string(),
            a => a.to_string(),
        };
        // Earlier builds served HTTPS with a stored identity. Drop it.
        for old in ["web-key.v1", "web-cert.v1"] {
            let _ = std::fs::remove_file(dir.join(old));
        }
        let wake = Arc::new(Wake::new()?);
        let (approve, approvals) = Queue::new(1, &wake);
        let (send, incoming) = Queue::new(4, &wake);
        let active = Arc::new(AtomicBool::new(true));
        let auth = auth::Auth::load(dir)?;
        let initial = auth.initial();
        let initial_login = Arc::new(AtomicBool::new(initial));
        let locale = Arc::new(AtomicU8::new(nav.screen.prefs.locale as u8));
        let archive = Arc::new(archive::Source::default());
        let site = Arc::new(http::Site {
            archive: archive.clone(),
            locale: locale.clone(),
            host: host.clone(),
            active: active.clone(),
            health,
            send,
            auth: Mutex::new(auth),
            streams: Default::default(),
            initial_login: initial_login.clone(),
            approve,
            approving: AtomicBool::new(false),
            verifying: AtomicBool::new(false),
            dir: dir.to_owned(),
        });
        let worker=thread::Builder::new().name("web-settings".into()).spawn(move || {
            while site.live() {
                // A browser can request many ES modules at once. Let the OS queue
                // them while all four workers are busy instead of resetting sockets.
                if Arc::strong_count(&site)>4 {
                    thread::sleep(Duration::from_millis(12));
                    continue;
                }
                match listener.accept() {
                    Ok((socket,peer)) => {
                        if !matches!(peer.ip(),std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_loopback()) {continue;}
                        let client=site.clone();
                        let _ = thread::Builder::new().name("web-client".into()).spawn(move || {
                            let _ = client.serve(socket);
                        });
                    }
                    Err(e) if e.kind()==io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(60)),
                    Err(e) if e.kind()==io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            site.active.store(false,Ordering::Release);
        })?;
        nav.web = Access {
            active: Some(active.clone()),
            weather: None,
            weather_salt,
            initial,
            address: format!("http://{host}"),
            pending: None,
            failed: false,
        };
        Ok(Self {
            archive,
            locale,
            initial_login,
            incoming,
            wake,
            approvals,
            active,
            worker,
        })
    }

    /// Publish metadata only. The bounded HTTP worker performs the actual read.
    pub fn sync_history(&self, ui: &crate::Egui, get: fn(&str) -> Result<Value>) {
        self.archive.update(ui, get);
    }

    pub fn finished(&self) -> bool {
        self.worker.is_finished() || !self.active.load(Ordering::Acquire)
    }

    pub fn poll(
        &self,
        nav: &mut Navigation,
        dir: &Path,
        mut save: impl FnMut(&mut Navigation) -> bool,
        check: &addons::Check<'_>,
    ) -> bool {
        // Clear before reading the queue, so a later request leaves a wake-up.
        self.wake.clear();
        if self.finished() || !nav.screen.prefs.web_enabled {
            return false;
        }
        self.locale
            .store(nav.screen.prefs.locale as u8, Ordering::Relaxed);
        if nav
            .web
            .weather
            .as_ref()
            .is_some_and(weather::Check::expired)
        {
            nav.web.weather = None;
        }
        let initial = self.initial_login.load(Ordering::Acquire);
        let mut redraw = initial != nav.web.initial;
        nav.web.initial = initial;
        if nav.web.pending.as_ref().is_some_and(|p| {
            (!initial && matches!(p.purpose, Purpose::Login)) || Instant::now() >= p.until
        }) {
            nav.web.approve(false);
            redraw = true;
        }
        if let Ok(p) = self.approvals.try_recv() {
            redraw |= nav.open_web_approval(p);
        }
        // Bounded, so a flood of requests cannot starve rendering and input.
        for handled in 1..=MAX_REQUESTS {
            let Ok(request) = self.incoming.try_recv() else {
                break;
            };
            redraw |= request.apply(nav, dir, &mut save, check);
            if !nav.screen.prefs.web_enabled {
                break;
            }
            self.locale
                .store(nav.screen.prefs.locale as u8, Ordering::Relaxed);
            if handled == MAX_REQUESTS {
                self.wake.notify();
            }
        }
        redraw
    }

    pub fn wake(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }
}

const MAX_REQUESTS: usize = 8;

/// Notify the LCD directly after enqueueing. Both requests and approvals
/// must wake an idle panel, and a full queue must never block a worker.
struct Queue<T> {
    sender: mpsc::SyncSender<T>,
    wake: Arc<Wake>,
}

impl<T> Queue<T> {
    fn new(capacity: usize, wake: &Arc<Wake>) -> (Self, mpsc::Receiver<T>) {
        let (sender, receiver) = mpsc::sync_channel(capacity);
        (
            Self {
                sender,
                wake: wake.clone(),
            },
            receiver,
        )
    }

    fn try_send(&self, item: T) -> std::result::Result<(), u16> {
        self.sender.try_send(item).map_err(|_| 503u16)?;
        self.wake.notify();
        Ok(())
    }
}

// Ask the kernel which source address it would use toward the wlan0 gateway
// or subnet. A UDP connect sends nothing and, unlike busybox, forks nothing.
pub fn wlan_address() -> io::Result<Ipv4Addr> {
    let offline = || io::Error::other("Wi-Fi offline");
    let table = std::fs::read_to_string("/proc/net/route")?;
    let peer = wlan_peer(&table).ok_or_else(offline)?;
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect((peer, 9))?;
    match socket.local_addr()?.ip() {
        std::net::IpAddr::V4(ip) if ip.is_private() => Ok(ip),
        _ => Err(offline()),
    }
}

// /proc/net/route prints each network-order address as a native integer.
fn wlan_peer(table: &str) -> Option<Ipv4Addr> {
    let address = |hex: &str| {
        u32::from_str_radix(hex, 16)
            .ok()
            .map(|n| Ipv4Addr::from(n.to_ne_bytes()))
    };
    let mut subnet = None;
    for line in table.lines().skip(1) {
        let f: Vec<_> = line.split_whitespace().collect();
        let [iface, dest, gateway, flags, _, _, _, mask, ..] = f[..] else {
            continue;
        };
        let up = u16::from_str_radix(flags, 16).is_ok_and(|f| f & 1 != 0);
        if iface != "wlan0" || !up {
            continue;
        }
        let (dest, gateway, mask) = (address(dest)?, address(gateway)?, address(mask)?);
        if !gateway.is_unspecified() {
            return Some(gateway);
        }
        if subnet.is_none() && !mask.is_unspecified() {
            // Any on-link address selects the interface's own source address.
            let host = if mask.is_broadcast() { 0 } else { 1 };
            subnet = Some(Ipv4Addr::from(u32::from(dest) & u32::from(mask) | host));
        }
    }
    subnet
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    use crate::input::idle::wait_with;
    use std::os::unix::net::UnixStream;

    fn woken(wake: BorrowedFd<'_>) -> bool {
        let (touch, _a) = UnixStream::pair().unwrap();
        let (power, _b) = UnixStream::pair().unwrap();
        let start = Instant::now();
        wait_with(&touch, &power, Some(wake), Duration::from_millis(300)).unwrap();
        start.elapsed() < Duration::from_millis(200)
    }

    #[test]
    fn a_queued_request_wakes_the_loop_and_a_burst_is_drained_in_bounded_turns() {
        let dir = std::env::temp_dir().join(format!(
            "web-queue-{}",
            super::hex(&random::<10>().unwrap())
        ));
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        }
        let mut nav = Navigation::co2();
        nav.screen.prefs.web_enabled = true;
        let bind = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
        let mut server = Server::start(&mut nav, bind, &dir, || Value::Null).unwrap();
        let (send, incoming) = Queue::new(MAX_REQUESTS + 2, &server.wake);
        server.incoming = incoming;
        assert!(!woken(server.wake()));
        let (reply, replies) = mpsc::channel();
        let mut auth = auth::Auth::load(&dir).unwrap();
        auth.issue().unwrap();
        let request = || Request {
            permit: auth.permit(0),
            route: "/api/info".into(),
            body: Vec::new(),
            deadline: Instant::now() + Duration::from_secs(5),
            reply: reply.clone(),
        };
        send.try_send(request()).unwrap();
        assert!(woken(server.wake()));
        server.poll(&mut nav, &dir, |_| true, &|_| Vec::new());
        assert!(replies.try_recv().unwrap().is_ok());
        assert!(!woken(server.wake()));
        for _ in 0..MAX_REQUESTS + 2 {
            send.try_send(request()).unwrap();
        }
        assert_eq!(send.try_send(request()), Err(503));
        let end = Instant::now() + Duration::from_secs(5);
        let mut turns = 0;
        let mut answered = 0;
        while answered < MAX_REQUESTS + 2 {
            assert!(Instant::now() < end);
            if woken(server.wake()) {
                server.poll(&mut nav, &dir, |_| true, &|_| Vec::new());
                turns += 1;
                let n = replies.try_iter().count();
                assert!(n <= MAX_REQUESTS);
                answered += n;
            }
        }
        assert!(turns >= 2);
        // A successful stop ends the batch even if another request is ready.
        send.try_send(Request {
            route: "/api/stop".into(),
            body: br#"{"confirm":true}"#.to_vec(),
            ..request()
        })
        .unwrap();
        send.try_send(request()).unwrap();
        server.poll(&mut nav, &dir, |_| true, &|_| Vec::new());
        assert!(!nav.screen.prefs.web_enabled);
        assert!(replies.try_recv().unwrap().is_ok());
        assert!(replies.try_recv().is_err());
        drop(server);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn hex(ip: [u8; 4]) -> String {
        format!("{:08X}", u32::from_ne_bytes(ip))
    }

    // Interface, destination, gateway, flags and mask.
    type Row<'a> = (&'a str, [u8; 4], [u8; 4], &'a str, [u8; 4]);

    fn table(rows: &[Row<'_>]) -> String {
        let mut out =
            "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n"
                .to_owned();
        for (iface, dest, gw, flags, mask) in rows {
            out += &format!(
                "{iface}\t{}\t{}\t{flags}\t0\t0\t0\t{}\t0\t0\t0\n",
                hex(*dest),
                hex(*gw),
                hex(*mask)
            );
        }
        out
    }

    #[test]
    fn the_wlan_gateway_or_subnet_selects_the_source_address() {
        let lan = [192, 168, 1, 0];
        let gw = [192, 168, 1, 1];
        let mask = [255, 255, 255, 0];
        let any = [0; 4];
        let routes = table(&[
            ("usb0", any, [10, 0, 0, 1], "0003", any),
            ("wlan0", lan, any, "0001", mask),
            ("wlan0", any, gw, "0003", any),
        ]);
        assert_eq!(wlan_peer(&routes), Some(Ipv4Addr::from(gw)));
        let routes = table(&[("wlan0", lan, any, "0001", mask)]);
        assert_eq!(wlan_peer(&routes), Some(Ipv4Addr::new(192, 168, 1, 1)));
        let routes = table(&[
            ("wlan0", lan, any, "0000", mask),
            ("usb0", lan, any, "0001", mask),
        ]);
        assert_eq!(wlan_peer(&routes), None);
        assert_eq!(wlan_peer(""), None);
    }
}

#[cfg(test)]
mod tests;
