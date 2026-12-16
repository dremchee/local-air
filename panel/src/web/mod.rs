//! The LCD owns configuration. HTTPS workers can only submit bounded requests
//! while an operator has enabled pairing on the physical panel.
mod auth;
mod http;
mod i18n;
mod panel;
mod service;
pub use service::Service;
mod settings;
mod weather;
use crate::{nav::Navigation, Result};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use rustls::{pki_types::PrivatePkcs8KeyDer, ServerConfig};
use serde_json::Value;
use settings::Request;
use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpListener},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Access {
    weather: Option<weather::Check>,
    weather_salt: [u8; 32],
    pub failed: bool,
    pub initial: bool,
    pub address: String,
    pub pending: Option<Approval>,
    pub fingerprint: String,
}

pub struct Approval {
    pub peer: String,
    pub until: Instant,
    pub reply: mpsc::Sender<bool>,
}
impl Access {
    pub fn approve(&mut self, yes: bool) {
        if let Some(p) = self.pending.take() {
            let _ = p.reply.send(yes && Instant::now() < p.until);
        }
    }
}

pub struct Server {
    #[cfg(test)]
    cert: rustls::pki_types::CertificateDer<'static>,
    locale: Arc<AtomicU8>,
    initial_login: Arc<AtomicBool>,
    approvals: mpsc::Receiver<Approval>,
    incoming: mpsc::Receiver<Request>,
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
        let host = listener.local_addr()?.to_string();
        let key = rcgen::generate_simple_self_signed(vec![ip.to_string()])?;
        let der = key.cert.der().clone();
        let fingerprint = hex(digest::digest(&digest::SHA256, &der).as_ref());
        #[cfg(test)]
        let cert = der.clone();
        // ring supports the station's ARMv7 toolchain and has no post-quantum suites.
        #[allow(deprecated)]
        let tls =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()?
                .with_no_client_auth()
                .with_single_cert(
                    vec![der],
                    PrivatePkcs8KeyDer::from(key.signing_key.serialize_der()).into(),
                )?;
        let (approve, approvals) = mpsc::sync_channel(1);
        let (send, incoming) = mpsc::sync_channel(4);
        let active = Arc::new(AtomicBool::new(true));
        let auth = auth::Auth::load(dir)?;
        let initial = auth.initial();
        let initial_login = Arc::new(AtomicBool::new(initial));
        let locale = Arc::new(AtomicU8::new(nav.screen.prefs.locale as u8));
        let site = Arc::new(http::Site {
            locale: locale.clone(),
            tls: Arc::new(tls),
            host: host.clone(),
            active: active.clone(),
            health,
            send,
            auth: Mutex::new(auth),
            streams: Default::default(),
            initial_login: initial_login.clone(),
            approve,
            dir: dir.to_owned(),
        });
        let worker=thread::Builder::new().name("web-settings".into()).spawn(move || {
            while site.live() {
                // A browser can request many ES modules at once. Let the OS queue
                // them while all four TLS workers are busy instead of resetting sockets.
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
            weather: None,
            weather_salt,
            initial,
            address: format!("https://{host}"),
            pending: None,
            fingerprint,
            failed: false,
        };
        Ok(Self {
            #[cfg(test)]
            cert,
            locale,
            initial_login,
            incoming,
            approvals,
            active,
            worker,
        })
    }

    pub fn finished(&self) -> bool {
        self.worker.is_finished() || !self.active.load(Ordering::Acquire)
    }

    pub fn poll(
        &self,
        nav: &mut Navigation,
        dir: &Path,
        mut save: impl FnMut(&mut Navigation) -> bool,
    ) -> bool {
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
        if nav
            .web
            .pending
            .as_ref()
            .is_some_and(|p| !initial || Instant::now() >= p.until)
        {
            nav.web.approve(false);
            redraw = true;
        }
        if let Ok(p) = self.approvals.try_recv() {
            redraw |= nav.open_web_approval(p);
        }
        if let Ok(request) = self.incoming.try_recv() {
            redraw |= request.apply(nav, dir, &mut save);
            self.locale
                .store(nav.screen.prefs.locale as u8, Ordering::Relaxed);
        }
        redraw
    }
}

pub fn wlan_address() -> io::Result<Ipv4Addr> {
    let output = std::process::Command::new("/bin/busybox")
        .args(["ifconfig", "wlan0"])
        .output()?;
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .find_map(|s| s.strip_prefix("addr:")?.parse::<Ipv4Addr>().ok())
        .filter(Ipv4Addr::is_private)
        .ok_or_else(|| io::Error::other("Wi-Fi offline"))
}

#[cfg(test)]
mod tests;
