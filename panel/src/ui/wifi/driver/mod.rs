//! CGS1 only. No shell, credential arguments, diagnostic output or SAVE_CONFIG.
//! All calls into the supplicant, DHCP and the filesystem run off the UI thread.
use crate::wifi::{Command, Event, Failure, Network, Security};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    fs::{self, File, OpenOptions},
    io,
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt},
        net::UnixDatagram,
    },
    path::{Path, PathBuf},
    process::{Command as Process, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod link;
use link::bars;
pub use link::{Association, Link, Observation};
mod station;
use station::Station;

type Result<T> = std::result::Result<T, Failure>;
const ROOT: &str = device_paths::CONFIG;
const CONTROL: &str = "/var/run/wpa_supplicant/wlan0";
const TAG: &str = "\"local-air-display\"";
const ACTIVE: &str = "wifi.active"; // private trial directory, survives panel exec
const MAX_PROFILES: usize = 32;

pub struct WifiDriver {
    job: RefCell<Option<JoinHandle<Option<Event>>>>,
    cancelled: Arc<AtomicBool>,
    station: Option<Station>,
    scan_only: bool,
}

impl WifiDriver {
    pub fn new() -> Self {
        Self {
            job: RefCell::new(None),
            cancelled: Arc::default(),
            station: None,
            scan_only: false,
        }
    }

    pub fn scan_only() -> Self {
        Self {
            scan_only: true,
            ..Self::new()
        }
    }

    pub fn station() -> Self {
        match Station::detect(Path::new("."), 0) {
            Some(station) => Self {
                station: Some(station),
                ..Self::new()
            },
            None => Self::scan_only(),
        }
    }

    pub fn read_only(&self) -> bool {
        self.scan_only
    }

    pub fn busy(&self) -> bool {
        self.job.borrow().is_some()
    }

    pub fn send(&self, command: Command) -> bool {
        if self.scan_only {
            if !matches!(command, Command::Scan) {
                return false;
            }
            return self.spawn(|cancelled| {
                let result = Control::open().and_then(|mut ctrl| {
                    ctrl.scan_only = true;
                    ctrl.cancelled = cancelled;
                    ctrl.running()?;
                    ctrl.scan(&[])
                });
                Some(result.unwrap_or_else(Event::Error))
            });
        }
        let station = self.station.clone();
        self.spawn(move |cancelled| {
            Some(execute(command, cancelled, station.as_ref()).unwrap_or_else(Event::Error))
        })
    }

    pub fn resume(&self) -> bool {
        if self.scan_only {
            return false;
        }
        if let Some(station) = self.station.clone() {
            return self.spawn(move |cancelled| {
                let _ = station.resume(&Path::new(ROOT).join("wifi.json"), cancelled);
                None
            });
        }
        self.spawn(|cancelled| {
            let _ = resume(
                &Path::new(ROOT).join("wifi.json"),
                0,
                Control::open,
                cancelled,
            );
            None
        })
    }

    /// Only check private session markers here. All radio work is asynchronous.
    pub fn needs_resume(&self) -> bool {
        !self.busy() && self.station.as_ref().is_some_and(Station::needs_resume)
    }

    pub fn recovering(&self) -> bool {
        self.station
            .as_ref()
            .is_some_and(|s| s.interrupted().unwrap_or(true))
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    fn spawn(&self, f: impl FnOnce(Arc<AtomicBool>) -> Option<Event> + Send + 'static) -> bool {
        if self.busy() {
            return false;
        }
        self.cancelled.store(false, Ordering::Release);
        let cancelled = self.cancelled.clone();
        let worker = thread::Builder::new()
            .name("wifi".into())
            .spawn(move || f(cancelled));
        *self.job.borrow_mut() = worker.ok();
        self.busy()
    }

    pub fn poll(&self) -> Option<Event> {
        let mut job = self.job.borrow_mut();
        if job.as_ref()?.is_finished() {
            return job
                .take()?
                .join()
                .unwrap_or(Some(Event::Error(Failure::Unavailable)));
        }
        None
    }

    /// Call after panel.stop, never for a hot reload. No operation if this
    /// session never activated an application profile.
    pub fn stop(&self) -> bool {
        self.cancel();
        if let Some(job) = self.job.borrow_mut().take() {
            let _ = job.join();
        }
        self.station.is_some() || self.scan_only || !Path::new(ACTIVE).exists() || restore().is_ok()
    }
}

impl Default for WifiDriver {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    ssid: String,
    security: Security,
    hidden: bool,
    psk: Option<String>,
}

fn valid_ssid(s: &str) -> bool {
    (1..=32).contains(&s.len()) && !s.chars().any(char::is_control)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn valid_psk(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Profile {
    fn new(ssid: String, password: String, security: Security, hidden: bool) -> Result<Self> {
        if !valid_ssid(&ssid) || !security.supported() {
            return Err(Failure::Unsupported);
        }
        let mut bytes = password.into_bytes();
        let psk = match security {
            Security::Open if bytes.is_empty() => None,
            Security::Open => return Err(Failure::Password),
            _ if bytes.len() == 64 && bytes.iter().all(u8::is_ascii_hexdigit) => {
                Some(String::from_utf8(bytes.clone()).map_err(|_| Failure::Password)?)
            }
            _ if (8..=63).contains(&bytes.len())
                && bytes.iter().all(|b| (32..=126).contains(b)) =>
            {
                let mut key =
                    pbkdf2::pbkdf2_hmac_array::<sha1::Sha1, 32>(&bytes, ssid.as_bytes(), 4096);
                let key_hex = hex(&key);
                key.fill(0);
                Some(key_hex)
            }
            _ => return Err(Failure::Password),
        };
        bytes.fill(0);
        Ok(Self {
            ssid,
            security,
            hidden,
            psk,
        })
    }

    fn valid(&self) -> bool {
        valid_ssid(&self.ssid)
            && self.security.supported()
            && match (&self.security, &self.psk) {
                (Security::Open, None) => true,
                (Security::Wpa | Security::Wpa2, Some(key)) => valid_psk(key),
                _ => false,
            }
    }
}

fn profiles(path: &Path, uid: u32) -> Result<Vec<Profile>> {
    let dir = fs::symlink_metadata(path.parent().ok_or(Failure::Unavailable)?)
        .map_err(|_| Failure::Unavailable)?;
    if !dir.is_dir() || dir.uid() != uid || dir.mode() & 0o077 != 0 {
        return Err(Failure::Unavailable);
    }
    let file = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(Failure::Unavailable),
    };
    if !file.is_file()
        || file.uid() != uid
        || file.mode() & 0o077 != 0
        || file.nlink() != 1
        || file.len() > 32768
    {
        return Err(Failure::Unavailable);
    }
    let entries: Vec<Profile> =
        serde_json::from_slice(&fs::read(path).map_err(|_| Failure::Unavailable)?)
            .map_err(|_| Failure::Unavailable)?;
    if entries.len() > MAX_PROFILES
        || entries
            .iter()
            .enumerate()
            .any(|(i, p)| !p.valid() || entries[..i].iter().any(|other| other.ssid == p.ssid))
    {
        return Err(Failure::Unavailable);
    }
    Ok(entries)
}

#[cfg(test)]
fn save(path: &Path, entries: &[Profile]) -> Result<()> {
    save_if_active(path, entries, || Ok(()))
}

fn save_if_active(
    path: &Path,
    entries: &[Profile],
    active: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let (temp, mut f) = crate::app::profile::temporary(path).map_err(failure)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer(&mut f, entries).map_err(|_| Failure::Unavailable)?;
        f.sync_all().map_err(failure)?;
        // Writing to flash can outlast the page. Honour cancellation until
        // the commit point, while the old profile is still authoritative.
        active()?;
        fs::rename(&temp, path).map_err(failure)?;
        // Rename commits the visible profile. Never roll back the connection
        // after that point, even when directory sync fails.
        if path
            .parent()
            .is_none_or(|dir| File::open(dir).and_then(|dir| dir.sync_all()).is_err())
        {
            eprintln!("wireless profile directory sync failed");
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

// Handle the escaping used by wpa_ssid_txt without treating non-UTF8 names
// or invisible control characters as aliases for some other network.
fn decode_ssid(input: &str) -> Option<String> {
    let mut chars = input.bytes();
    let mut out = Vec::new();
    while let Some(b) = chars.next() {
        out.push(if b == b'\\' {
            match chars.next()? {
                b'x' => {
                    let hi = char::from(chars.next()?).to_digit(16)?;
                    let lo = char::from(chars.next()?).to_digit(16)?;
                    (hi * 16 + lo) as u8
                }
                escaped @ (b'\\' | b'"') => escaped,
                _ => return None,
            }
        } else {
            b
        });
    }
    String::from_utf8(out).ok().filter(|s| valid_ssid(s))
}

fn security(flags: &str) -> Security {
    if flags.contains("[WPA2-PSK") || flags.contains("[RSN-PSK") {
        Security::Wpa2
    } else if flags.contains("[WPA-PSK") {
        Security::Wpa
    } else if flags.contains("SAE") {
        Security::Wpa3
    } else if flags.contains("[WEP]") {
        Security::Wep
    } else if flags.contains("[ESS]") && flags.split(']').all(|v| matches!(v, "[ESS" | "[WPS" | ""))
    {
        Security::Open
    } else {
        Security::Unsupported
    }
}

fn field<'a>(status: &'a str, name: &str) -> Option<&'a str> {
    status.lines().find_map(|s| s.strip_prefix(name))
}

fn connected(status: &str) -> Option<u32> {
    if field(status, "wpa_state=")? != "COMPLETED" {
        return None;
    }
    field(status, "id=")?.parse().ok()
}

fn current_ssid(status: &str) -> Option<String> {
    connected(status)?;
    decode_ssid(field(status, "ssid=")?)
}

fn scan_results(data: &str, status: &str, saved: &[Profile]) -> Vec<Network> {
    let current = current_ssid(status);
    let mut entries: Vec<Network> = Vec::new();
    for row in data.lines().skip(1) {
        let mut parts = row.splitn(5, '\t');
        let Some(level) = parts.nth(2).and_then(|s| s.parse::<i16>().ok()) else {
            continue;
        };
        let Some(flags) = parts.next() else { continue };
        let Some(ssid) = parts.next().and_then(decode_ssid) else {
            continue;
        };
        let security = security(flags);
        let signal = bars(level);
        if let Some(n) = entries.iter_mut().find(|n| n.ssid == ssid) {
            // Prefer a protected BSS over an open namesake, even if weaker.
            if n.security == security {
                n.signal = n.signal.max(signal);
            } else if n.security == Security::Open || security == Security::Wpa2 {
                n.security = security;
                n.signal = signal;
            }
            continue;
        }
        entries.push(Network {
            ssid,
            signal,
            security,
            saved: false,
            connected: false,
            no_address: false,
        });
    }
    for p in saved {
        if let Some(n) = entries.iter_mut().find(|n| n.ssid == p.ssid) {
            n.saved = true;
            n.security = p.security;
        } else {
            entries.push(Network {
                ssid: p.ssid.clone(),
                security: p.security,
                signal: 1,
                saved: true,
                connected: false,
                no_address: false,
            });
        }
    }
    if let Some(ssid) = current {
        let no_address = !has_ip(status);
        if let Some(n) = entries.iter_mut().find(|n| n.ssid == ssid) {
            n.connected = true;
            n.no_address = no_address;
        } else {
            entries.push(Network {
                ssid,
                security: Security::Unsupported,
                signal: 1,
                saved: false,
                connected: true,
                no_address,
            });
        }
    }
    entries.sort_by_key(|n| (!n.connected, !n.saved, std::cmp::Reverse(n.signal)));
    entries
}

// Private client sockets. Keep unsolicited ATTACH notifications separate
// from command replies. Never pass an SSID or key to a program's argv.
struct Control {
    directory: PathBuf,
    server: PathBuf,
    events: Option<UnixDatagram>,
    command: RefCell<Option<UnixDatagram>>,
    serial: Cell<u32>,
    cancelled: Arc<AtomicBool>,
    scan_only: bool,
}

fn failure(e: io::Error) -> Failure {
    match e.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Failure::Timeout,
        _ => Failure::Unavailable,
    }
}

impl Control {
    fn open() -> Result<Self> {
        let meta = fs::symlink_metadata(CONTROL).map_err(failure)?;
        if !meta.file_type().is_socket() || meta.uid() != 0 || meta.mode() & 0o007 != 0 {
            return Err(Failure::Unavailable);
        }
        Self::at(Path::new(CONTROL))
    }

    fn at(server: &Path) -> Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = PathBuf::from(format!("/tmp/air-wifi-{}-{id}", std::process::id()));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .map_err(failure)?;
        Ok(Self {
            directory,
            server: server.into(),
            events: None,
            command: RefCell::new(None),
            serial: Cell::new(0),
            cancelled: Arc::default(),
            scan_only: false,
        })
    }

    fn running(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire)
            || (self.scan_only && Path::new("panel.stop").exists())
        {
            return Err(Failure::Unavailable);
        }
        if self.scan_only {
            Ok(())
        } else {
            running()
        }
    }

    fn socket(&self, name: &str) -> Result<UnixDatagram> {
        let sock = UnixDatagram::bind(self.directory.join(name)).map_err(failure)?;
        sock.connect(&self.server).map_err(failure)?;
        sock.set_read_timeout(Some(Duration::from_millis(650)))
            .map_err(failure)?;
        sock.set_write_timeout(Some(Duration::from_millis(350)))
            .map_err(failure)?;
        Ok(sock)
    }

    fn request(&self, command: &str) -> Result<String> {
        if self.scan_only && !matches!(command, "STATUS" | "SIGNAL_POLL" | "SCAN" | "SCAN_RESULTS")
        {
            return Err(Failure::Unavailable);
        }
        // Keep one command channel for the session. Repeated disconnects
        // between requests can reset a peer's recvfrom on Darwin.
        let mut channel = self.command.borrow_mut();
        let name = format!("c{}", self.serial.get());
        let response = (|| {
            if channel.is_none() {
                *channel = Some(self.socket(&name)?);
            }
            let sock = channel.as_ref().ok_or(Failure::Unavailable)?;
            sock.send(command.as_bytes()).map_err(failure)?;
            let mut buf = [0; 8192];
            let n = sock.recv(&mut buf).map_err(failure)?;
            if n == buf.len() {
                return Err(Failure::Unavailable);
            }
            Ok(String::from_utf8_lossy(&buf[..n]).into_owned())
        })();
        if response.is_err() {
            // A late reply must never be accepted as the next response.
            *channel = None;
            let _ = fs::remove_file(self.directory.join(name));
            self.serial.set(self.serial.get().wrapping_add(1));
        }
        response
    }

    fn ok(&self, command: &str) -> Result<()> {
        if self.request(command)?.trim() == "OK" {
            Ok(())
        } else {
            Err(Failure::Connection)
        }
    }

    fn watch(&mut self) -> Result<()> {
        let sock = self.socket("e")?;
        sock.send(b"ATTACH").map_err(failure)?;
        let mut buf = [0; 64];
        let n = sock.recv(&mut buf).map_err(failure)?;
        if buf[..n] != *b"OK\n" {
            return Err(Failure::Unavailable);
        }
        sock.set_read_timeout(Some(Duration::from_millis(180)))
            .map_err(failure)?;
        self.events = Some(sock);
        Ok(())
    }

    fn event(&self) -> Result<String> {
        let mut buf = [0; 2048];
        match self
            .events
            .as_ref()
            .ok_or(Failure::Unavailable)?
            .recv(&mut buf)
        {
            Ok(n) => Ok(String::from_utf8_lossy(&buf[..n]).into_owned()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Ok(String::new())
            }
            Err(e) => Err(failure(e)),
        }
    }

    fn scan(&mut self, saved: &[Profile]) -> Result<Event> {
        self.watch()?;
        if !matches!(self.request("SCAN")?.trim(), "OK" | "FAIL-BUSY") {
            return Err(Failure::Unavailable);
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) {
            self.running()?;
            let event = self.event()?;
            if event.contains("CTRL-EVENT-SCAN-FAILED") {
                return Err(Failure::Unavailable);
            }
            if event.contains("CTRL-EVENT-SCAN-RESULTS") {
                let rows = self.request("SCAN_RESULTS")?;
                if !rows.starts_with("bssid") {
                    return Err(Failure::Unavailable);
                }
                let state = self.request("STATUS")?;
                return Ok(Event::Networks(scan_results(&rows, &state, saved)));
            }
        }
        Err(Failure::Timeout)
    }

    fn owned(&self) -> Result<Vec<(u32, String)>> {
        let list = self.request("LIST_NETWORKS")?;
        if !list.starts_with("network id") {
            return Err(Failure::Unavailable);
        }
        let mut profiles = Vec::new();
        for row in list.lines().skip(1) {
            let mut fields = row.split('\t');
            let Some(id) = fields.next().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            // A tagged row may not have an SSID yet if setup was interrupted.
            let ssid = fields.next().and_then(decode_ssid).unwrap_or_default();
            if self.request(&format!("GET_NETWORK {id} id_str"))?.trim() == TAG {
                profiles.push((id, ssid));
            }
        }
        Ok(profiles)
    }

    fn remove(&self, id: u32) -> Result<()> {
        if self.request(&format!("GET_NETWORK {id} id_str"))?.trim() != TAG {
            return Err(Failure::Forget);
        }
        self.ok(&format!("REMOVE_NETWORK {id}"))
    }

    fn configure(&self, id: u32, p: &Profile) -> Result<()> {
        if !p.valid() {
            return Err(Failure::Unsupported);
        }
        let set = |key: &str, value: &str| self.ok(&format!("SET_NETWORK {id} {key} {value}"));
        set("ssid", &hex(p.ssid.as_bytes()))?;
        set("scan_ssid", if p.hidden { "1" } else { "0" })?;
        if let Some(psk) = &p.psk {
            set("key_mgmt", "WPA-PSK")?;
            set(
                "proto",
                if p.security == Security::Wpa2 {
                    "RSN"
                } else {
                    "WPA"
                },
            )?;
            set("psk", psk)?;
        } else {
            set("key_mgmt", "NONE")?;
        }
        set("priority", &(1_000_000 + id.min(1_000_000)).to_string())
    }

    fn associate(&self, id: u32) -> Result<()> {
        // SELECT_NETWORK disables unrelated profiles, including SnowApp's.
        self.ok(&format!("ENABLE_NETWORK {id}"))?;
        self.ok("REASSOCIATE")?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(22) {
            self.running()?;
            if connected(&self.request("STATUS")?) == Some(id) {
                return Ok(());
            }
            let event = self.event()?;
            if event.contains("CTRL-EVENT-SSID-TEMP-DISABLED")
                && event.contains(&format!(" id={id} "))
                && event.contains("reason=WRONG_KEY")
            {
                return Err(Failure::Password);
            }
        }
        Err(Failure::Timeout)
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        if let Some(events) = self.events.take() {
            let _ = events.send(b"DETACH");
        }
        let _ = fs::remove_file(self.directory.join("e"));
        let _ = fs::remove_file(self.directory.join(format!("c{}", self.serial.get())));
        let _ = fs::remove_dir(&self.directory);
    }
}

fn running() -> Result<()> {
    if Path::new("panel.stop").exists() || Path::new("dev.stop").exists() {
        Err(Failure::Unavailable)
    } else {
        Ok(())
    }
}

fn wlan(args: &[u8]) -> bool {
    let args: Vec<_> = args.split(|b| *b == 0).collect();
    args.contains(&b"-iwlan0".as_slice())
        || args
            .windows(2)
            .any(|p| matches!(p[0], b"-i" | b"--interface") && p[1] == b"wlan0")
}

fn dhcp_client() -> Result<Option<u32>> {
    let mut found = None;
    for entry in fs::read_dir("/proc").map_err(failure)? {
        let entry = entry.map_err(failure)?;
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if pid <= 1
            || !fs::read_to_string(entry.path().join("comm")).is_ok_and(|s| s.trim() == "udhcpc")
        {
            continue;
        }
        if wlan(&fs::read(entry.path().join("cmdline")).map_err(failure)?)
            && found.replace(pid).is_some()
        {
            return Err(Failure::Unavailable);
        }
    }
    Ok(found)
}

fn run(name: &str, args: &[&str], timeout: Duration) -> Result<()> {
    let mut process = Process::new(name)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failure)?;
    let start = Instant::now();
    loop {
        if let Some(status) = process.try_wait().map_err(failure)? {
            return if status.success() {
                Ok(())
            } else {
                Err(Failure::Connection)
            };
        }
        if start.elapsed() >= timeout || running().is_err() && name != "/bin/kill" {
            let _ = process.kill();
            let _ = process.wait();
            return Err(Failure::Timeout);
        }
        thread::sleep(Duration::from_millis(40));
    }
}

fn signal(pid: u32, action: &str) -> Result<()> {
    if dhcp_client()? != Some(pid) {
        return Err(Failure::Unavailable);
    }
    run(
        "/bin/kill",
        &[action, &pid.to_string()],
        Duration::from_millis(500),
    )
}

fn has_ip(status: &str) -> bool {
    field(status, "ip_address=")
        .and_then(|s| s.parse::<std::net::Ipv4Addr>().ok())
        .is_some_and(|ip| {
            (1..224).contains(&ip.octets()[0]) && !ip.is_loopback() && !ip.is_link_local()
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dhcp {
    Release(u32),
    Renew(u32),
    Start,
}

// Only the appliance supervisor publishes this script, after checking support
// for option 42. A development panel or an older supervisor keeps the defaults.
fn station_hook(station: &Station) -> Option<String> {
    let dir = std::env::current_dir().ok()?;
    let suffix = dir.to_str()?.strip_prefix("/tmp/air-station.")?;
    if suffix.len() != 6
        || !suffix.bytes().all(|c| c.is_ascii_alphanumeric())
        || std::env::var_os("LOCAL_AIR_SHUTDOWN_DIR").as_deref() != Some(dir.as_os_str())
        || station.dir.canonicalize().ok()? != dir
    {
        return None;
    }
    private_hook(&dir, 0)
}

fn private_hook(dir: &Path, uid: u32) -> Option<String> {
    let parent = fs::symlink_metadata(dir).ok()?;
    let script = dir.join("wifi.udhcpc");
    let file = fs::symlink_metadata(&script).ok()?;
    if parent.is_dir()
        && parent.uid() == uid
        && parent.mode() & 0o7777 == 0o700
        && file.is_file()
        && file.uid() == uid
        && file.nlink() == 1
        && file.mode() & 0o7777 == 0o700
        && rustix::fs::access(&script, rustix::fs::Access::EXEC_OK).is_ok()
    {
        script.into_os_string().into_string().ok()
    } else {
        None
    }
}

fn lease(ctrl: &Control, id: u32, station: Option<&Station>) -> Result<()> {
    lease_with(ctrl, id, dhcp_client()?, station, |action| match action {
        Dhcp::Release(pid) => signal(pid, "-USR2"),
        Dhcp::Renew(pid) => signal(pid, "-USR1"),
        Dhcp::Start => {
            let mut args = vec!["-i", "wlan0", "-R", "-b", "-t", "2", "-T", "2"];
            let hook = station.and_then(station_hook);
            if let Some(script) = &hook {
                args.extend(["-O", "42", "-s", script.as_str()]);
            }
            run("/sbin/udhcpc", &args, Duration::from_secs(6))
        }
    })
}

fn lease_with(
    ctrl: &Control,
    id: u32,
    client: Option<u32>,
    station: Option<&Station>,
    mut act: impl FnMut(Dhcp) -> Result<()>,
) -> Result<()> {
    ctrl.running()?;
    let status = ctrl.request("STATUS")?;
    if connected(&status) != Some(id) {
        return Err(Failure::Connection);
    }
    if let Some(pid) = client {
        // Do not mistake an address still assigned by the previous AP for
        // a successful lease on the new association.
        if has_ip(&status) {
            act(Dhcp::Release(pid))?;
            let start = Instant::now();
            loop {
                ctrl.running()?;
                let state = ctrl.request("STATUS")?;
                if connected(&state) != Some(id) {
                    return Err(Failure::Connection);
                }
                if !has_ip(&state) {
                    break;
                }
                if start.elapsed() >= Duration::from_secs(3) {
                    return Err(Failure::Timeout);
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        ctrl.running()?;
        act(Dhcp::Renew(pid))?;
    } else {
        // An existing static address is not ours to replace.
        if has_ip(&status) {
            return Err(Failure::Unavailable);
        }
        ctrl.running()?;
        act(Dhcp::Start)?;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        ctrl.running()?;
        let status = ctrl.request("STATUS")?;
        if connected(&status) != Some(id) {
            return Err(Failure::Connection);
        }
        if has_ip(&status) && station.is_none_or(Station::lease_ready) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150));
    }
    Err(Failure::Timeout)
}

fn reconnect(ctrl: &Control) -> Result<()> {
    ctrl.ok("REASSOCIATE")?;
    if let Some(pid) = dhcp_client()? {
        signal(pid, "-USR1")?;
    }
    Ok(())
}

fn restore() -> Result<()> {
    let ctrl = Control::open()?;
    let owned = ctrl.owned()?;
    let current = connected(&ctrl.request("STATUS")?);
    let was_active = !owned.is_empty()
        && (current.is_none() || owned.iter().any(|(id, _)| Some(*id) == current));
    for (id, _) in owned {
        ctrl.remove(id)?;
    }
    if was_active {
        reconnect(&ctrl)?;
    }
    fs::remove_file(ACTIVE).map_err(failure)
}

fn activate(
    ctrl: &mut Control,
    profile: &Profile,
    marker: &Path,
    persist: impl FnOnce() -> Result<()>,
) -> Result<()> {
    activate_with(
        ctrl,
        profile,
        marker,
        None,
        |ctrl, id| lease(ctrl, id, None),
        |_| persist(),
    )
}

fn activate_with(
    ctrl: &mut Control,
    profile: &Profile,
    marker: &Path,
    station: Option<&Station>,
    acquire: impl FnOnce(&Control, u32) -> Result<()>,
    persist: impl FnOnce(&Control) -> Result<()>,
) -> Result<()> {
    let owned = ctrl.owned()?;
    let state = ctrl.request("STATUS")?;
    let previous = connected(&state);
    let old_marker = marker.exists();
    // Only the session's own marker permits changing existing runtime entries.
    if !old_marker && !owned.is_empty() {
        return Err(Failure::Unavailable);
    }
    ctrl.watch()?;
    ctrl.running()?;
    if let Some(s) = station {
        s.begin(if old_marker { "switch" } else { "first" })?;
    }
    if !old_marker {
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(marker)
            .map_err(failure)?;
    }
    let mut created = None;
    let mut switched = false;
    let mut renewing = false;
    let result = (|| {
        let id = ctrl
            .request("ADD_NETWORK")?
            .trim()
            .parse::<u32>()
            .map_err(|_| Failure::Connection)?;
        if let Err(e) = ctrl.ok(&format!("SET_NETWORK {id} id_str {TAG}")) {
            let _ = ctrl.ok(&format!("REMOVE_NETWORK {id}"));
            return Err(e);
        }
        created = Some(id);
        ctrl.configure(id, profile)?;
        ctrl.running()?;
        switched = true;
        ctrl.associate(id)?;
        renewing = true;
        if let Some(s) = station {
            s.receipt("renew")?;
            let _ = fs::remove_file(s.dir.join("clock.dhcp"));
        }
        acquire(ctrl, id)?;
        ctrl.running()?;
        persist(ctrl)
    })();
    if let Err(e) = result {
        if let Some(id) = created {
            ctrl.remove(id)?;
        }
        if renewing && station.is_none() {
            reconnect(ctrl)?;
        } else if renewing || (switched && previous.is_some()) {
            ctrl.ok("REASSOCIATE")?;
        }
        if !old_marker {
            let _ = fs::remove_file(marker);
        }
        if let Some(s) = station {
            s.finish()?;
        }
        return Err(e);
    }
    // Superseded local profiles stay in wifi.json only. Never remove by SSID.
    if let (Some(s), Some(id)) = (station, created) {
        // Post-commit errors must not report a rejected password or undo a
        // successful connection. Keep the pending marker for reconciliation.
        if s.mark_local().is_err()
            || s.receipt(&id.to_string()).is_err()
            || owned.iter().any(|(old, _)| ctrl.remove(*old).is_err())
            || s.finish().is_err()
        {
            eprintln!("wireless cleanup pending");
        }
    } else {
        for (old, _) in owned {
            ctrl.remove(old)?;
        }
    }
    Ok(())
}

fn resume(
    path: &Path,
    uid: u32,
    open: impl FnOnce() -> Result<Control>,
    cancelled: Arc<AtomicBool>,
) -> Result<()> {
    let profiles = profiles(path, uid)?;
    let Some(profile) = profiles.last() else {
        return Ok(());
    };
    let mut ctrl = open()?;
    ctrl.cancelled = cancelled;
    ctrl.running()?;
    let status = ctrl.request("STATUS")?;
    if connected(&status).is_some() {
        return Ok(());
    }
    if Path::new(ACTIVE).exists() && ctrl.owned()?.iter().any(|(_, ssid)| ssid == &profile.ssid) {
        // exec preserves the running supplicant. Leave retries to that daemon.
        return Ok(());
    }
    activate(&mut ctrl, profile, Path::new(ACTIVE), || Ok(()))
}

fn execute(cmd: Command, cancelled: Arc<AtomicBool>, station: Option<&Station>) -> Result<Event> {
    running()?;
    let mut ctrl = Control::open()?;
    ctrl.cancelled = cancelled;
    dispatch(
        cmd,
        &mut ctrl,
        &Path::new(ROOT).join("wifi.json"),
        0,
        station,
        |ctrl, id| lease(ctrl, id, station),
    )
}

fn dispatch(
    cmd: Command,
    ctrl: &mut Control,
    path: &Path,
    uid: u32,
    station: Option<&Station>,
    acquire: impl FnOnce(&Control, u32) -> Result<()>,
) -> Result<Event> {
    ctrl.running()?;
    let marker = station.map_or_else(|| PathBuf::from(ACTIVE), |s| s.dir.join(ACTIVE));
    let _guard = if let Some(s) = station {
        if matches!(cmd, Command::Scan) && !s.interrupted()? {
            None
        } else {
            let guard = s.lock(&ctrl.cancelled)?;
            s.recover(ctrl, path)?;
            Some(guard)
        }
    } else {
        None
    };
    let mut entries = profiles(path, uid)?;
    let next = match cmd {
        Command::Scan => {
            let mut event = ctrl.scan(&entries)?;
            if let Event::Networks(rows) = &mut event {
                if station.is_some_and(|s| !s.lease_ready()) {
                    for row in rows.iter_mut().filter(|n| n.connected) {
                        row.no_address = true;
                    }
                }
            }
            return Ok(event);
        }
        Command::Connect {
            ssid,
            password,
            security,
            hidden,
        } => {
            entries.retain(|p| p.ssid != ssid);
            if entries.len() >= MAX_PROFILES {
                return Err(Failure::Unavailable);
            }
            Profile::new(ssid, password, security, hidden)?
        }
        Command::Saved { ssid } => {
            let index = entries
                .iter()
                .position(|p| p.ssid == ssid)
                .ok_or(Failure::Unavailable)?;
            let profile = entries.remove(index);
            if marker.exists() {
                let status = ctrl.request("STATUS")?;
                if has_ip(&status)
                    && ctrl
                        .owned()?
                        .iter()
                        .any(|(id, name)| name == &ssid && Some(*id) == connected(&status))
                {
                    if station.is_some_and(|s| !s.lease_ready()) {
                        return Err(Failure::Unavailable);
                    }
                    return Ok(Event::Connected);
                }
            }
            profile
        }
        Command::Forget { ssid } => {
            let index = entries
                .iter()
                .position(|p| p.ssid == ssid)
                .ok_or(Failure::Forget)?;
            if let Some(s) = station {
                entries.remove(index);
                s.forget(ctrl, path, &entries, &ssid)
                    .map_err(|_| Failure::Forget)?;
                return Ok(Event::Forgotten);
            }
            if marker.exists() && ctrl.owned()?.iter().any(|(_, name)| name == &ssid) {
                restore().map_err(|_| Failure::Forget)?;
            }
            entries.remove(index);
            save_if_active(path, &entries, || ctrl.running()).map_err(|_| Failure::Forget)?;
            return Ok(Event::Forgotten);
        }
    };
    entries.push(next);
    activate_with(
        ctrl,
        entries.last().ok_or(Failure::Unavailable)?,
        &marker,
        station,
        acquire,
        |c| save_if_active(path, &entries, || c.running()),
    )?;
    Ok(Event::Connected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn scan_only_rejects_profile_and_association_commands_before_io() {
        let driver = WifiDriver::scan_only();
        assert!(!driver.resume());
        assert!(!driver.send(Command::Connect {
            ssid: "test".into(),
            password: String::new(),
            security: Security::Open,
            hidden: false,
        }));
        assert!(!driver.send(Command::Saved {
            ssid: "test".into()
        }));
        assert!(!driver.send(Command::Forget {
            ssid: "test".into()
        }));
        assert!(!driver.busy());

        let mut ctrl = Control::at(Path::new("/nonexistent")).ok().unwrap();
        ctrl.scan_only = true;
        assert!(matches!(
            ctrl.request("REASSOCIATE"),
            Err(Failure::Unavailable)
        ));
        assert!(ctrl.command.borrow().is_none());
    }

    fn scratch(label: &str) -> PathBuf {
        let path = PathBuf::from(format!("/tmp/test-air-wifi-{}-{label}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        path
    }

    fn sample() -> Profile {
        // Public IEEE 802.11i test vector, never a real network.
        Profile::new("IEEE".into(), "password".into(), Security::Wpa2, true)
            .ok()
            .unwrap()
    }

    #[test]
    fn psk_is_bound_to_the_ssid_and_only_valid_credentials_are_accepted() {
        let p = sample();
        assert!(
            p.psk.as_deref()
                == Some("f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e")
        );
        assert!(!serde_json::to_string(&p).unwrap().contains("password"));
        for bad in [
            "",
            "1234567",
            "bad\nline",
            "非ASCII12345678",
            &"x".repeat(64),
        ] {
            assert!(matches!(
                Profile::new("test".into(), bad.into(), Security::Wpa, false),
                Err(Failure::Password)
            ));
        }
        let raw = "a".repeat(64);
        let direct = Profile::new("test".into(), raw.clone(), Security::Wpa, false)
            .ok()
            .unwrap();
        assert!(direct.psk == Some(raw));
        assert!(Profile::new("test".into(), "".into(), Security::Open, false).is_ok());
        assert!(Profile::new("test".into(), "".into(), Security::Wep, false).is_err());
        assert!(Profile::new("a".repeat(33), "".into(), Security::Open, false).is_err());
    }

    #[test]
    fn startup_without_profiles_never_opens_the_control_socket() {
        let dir = scratch("no-profiles");
        let path = dir.join("wifi.json");
        let uid = fs::metadata(&dir).unwrap().uid();
        let open = || panic!("unexpected supplicant access");
        assert!(resume(&path, uid, open, Arc::default()).is_ok());
        assert!(!path.exists());
        assert!(save(&path, &[]).is_ok());
        assert!(resume(&path, uid, open, Arc::default()).is_ok());
        fs::write(&path, b"invalid").unwrap();
        assert!(resume(&path, uid, open, Arc::default()).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn profile_file_is_private_and_rejects_malformed_and_linked_data() {
        let dir = scratch("storage");
        let uid = fs::metadata(&dir).unwrap().uid();
        let file = dir.join("wifi.json");
        assert!(profiles(&file, uid).is_ok_and(|v| v.is_empty()));
        assert!(save(&file, &[sample()]).is_ok());
        assert_eq!(fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
        assert!(profiles(&file, uid).is_ok_and(|v| v.len() == 1));
        assert!(profiles(&file, uid + 1).is_err());
        let alias = dir.join("alias");
        symlink(&file, &alias).unwrap();
        assert!(profiles(&alias, uid).is_err());
        fs::remove_file(&alias).unwrap();
        fs::hard_link(&file, &alias).unwrap();
        assert!(profiles(&file, uid).is_err());
        fs::remove_file(&alias).unwrap();
        let mut bad = sample();
        bad.psk = Some("00\nbad".into());
        fs::write(&file, serde_json::to_vec(&[bad]).unwrap()).unwrap();
        assert!(profiles(&file, uid).is_err());
        assert!(save(&file, &[]).is_ok());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(profiles(&file, uid).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scan_decodes_names_without_downgrading_protected_networks() {
        let rows = "bssid / frequency / signal level / flags / ssid\n\
            1\t2412\t-42\t[ESS]\t\\xd0\\x90\n\
            2\t2412\t-73\t[WPA2-PSK-CCMP][ESS]\t\\xd0\\x90\n\
            3\t2412\t-90\t[WPA2-PSK-CCMP][ESS]\t\\xd0\\x90\n\
            4\t2412\t-78\t[WPA2-EAP-CCMP][ESS]\tExample\n\
            5\t2412\t-30\t[ESS]\t\n\
            6\t2412\t-30\t[ESS]\tbad\\x00\n";
        let networks = scan_results(
            rows,
            "id=1\nssid=\\xd0\\x90\nwpa_state=COMPLETED\n",
            &[sample()],
        );
        assert_eq!(networks.len(), 3);
        assert!(networks[0].ssid == "А" && networks[0].connected && !networks[0].saved);
        assert!(networks[0].no_address);
        assert!(!networks[1].no_address);
        assert!(networks[0].security == Security::Wpa2);
        assert_eq!(networks[0].signal, 3);
        assert!(networks[1].saved && !networks[1].connected);
        assert!(networks[2].security == Security::Unsupported);
        assert!(security("[WPA2-SAE-CCMP][ESS]") == Security::Wpa3);
        assert!(security("[WPA-PSK-TKIP][ESS]") == Security::Wpa);
        assert!(security("[WPS][ESS]") == Security::Open);
        assert!(security("[OWE][ESS]") == Security::Unsupported);
        assert!(decode_ssid(" a\\\\b\\\" ").as_deref() == Some(" a\\b\" "));
        assert!(decode_ssid("\\xff").is_none());
    }

    #[test]
    fn scan_keeps_current_network_without_ipv4_even_if_missing_from_scan_rows() {
        for (fields, no_address) in [
            ("", true),
            ("ip_address=169.254.1.1", true),
            ("ip_address=192.168.1.2", false),
        ] {
            let status = format!("wpa_state=COMPLETED\nid=1\nssid=test\n{fields}");
            let networks = scan_results("", &status, &[]);
            assert_eq!(networks.len(), 1);
            assert!(networks[0].connected);
            assert_eq!(networks[0].no_address, no_address);
        }
        let status = "wpa_state=DISCONNECTED\nid=1\nssid=test";
        assert!(scan_results("", status, &[]).is_empty());
    }

    #[test]
    fn dhcp_hook_must_be_an_executable_private_file_in_the_session() {
        let dir = scratch("hook");
        let uid = fs::metadata(&dir).unwrap().uid();
        let path = dir.join("wifi.udhcpc");
        assert!(private_hook(&dir, uid).is_none());
        fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(private_hook(&dir, uid).as_deref(), path.to_str());
        assert!(private_hook(&dir, uid ^ 1).is_none());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(private_hook(&dir, uid).is_none());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        fs::rename(&path, dir.join("other")).unwrap();
        symlink("other", &path).unwrap();
        assert!(private_hook(&dir, uid).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn dhcp_needs_an_unambiguous_interface_and_a_usable_new_address() {
        assert!(wlan(b"udhcpc\0-i\0wlan0\0"));
        assert!(wlan(b"udhcpc\0-iwlan0\0"));
        assert!(!wlan(b"udhcpc\0-i\0wlan01\0"));
        assert!(!wlan(b"udhcpc\0-i\0eth0\0-x\0wlan0\0"));
        assert!(!has_ip("ip_address=255.255.255.255\n"));
        assert!(!has_ip("ip_address=224.0.0.1\n"));
        assert!(!has_ip("ip_address=0.0.0.0\n"));
        assert!(!has_ip("ip_address=169.254.1.1\n"));
        assert!(has_ip("ip_address=192.0.2.1\n"));
        assert!(connected("id=2\nwpa_state=ASSOCIATING").is_none());
    }

    #[test]
    fn fake_dhcp_requires_the_old_address_to_clear_and_a_matching_profile() {
        let dir = scratch("dhcp");
        let path = dir.join("test");
        let server = UnixDatagram::bind(&path).unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let worker = thread::spawn(move || {
            let old = "id=2\nwpa_state=COMPLETED\nip_address=192.0.2.1\n";
            let empty = "id=2\nwpa_state=COMPLETED\n";
            let new = "id=2\nwpa_state=COMPLETED\nip_address=192.0.2.2\n";
            for status in [old, old, empty, new, old, empty, new, new] {
                let mut buf = [0; 64];
                let (n, sender) = server.recv_from(&mut buf).unwrap();
                assert!(&buf[..n] == b"STATUS");
                server
                    .send_to(status.as_bytes(), sender.as_pathname().unwrap())
                    .unwrap();
            }
        });
        let ctrl = Control::at(&path).ok().unwrap();
        let mut actions = Vec::new();
        let mut record = |a| {
            actions.push(a);
            Ok(())
        };
        assert!(lease_with(&ctrl, 2, Some(12), None, &mut record).is_ok());
        assert!(matches!(
            lease_with(&ctrl, 2, None, None, &mut record),
            Err(Failure::Unavailable)
        ));
        assert!(lease_with(&ctrl, 2, None, None, &mut record).is_ok());
        assert!(matches!(
            lease_with(&ctrl, 3, Some(12), None, &mut record),
            Err(Failure::Connection)
        ));
        assert!(actions == [Dhcp::Release(12), Dhcp::Renew(12), Dhcp::Start]);
        worker.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_the_owned_id_is_removable_on_a_fake_control_socket() {
        let dir = scratch("control");
        let path = dir.join("test");
        let server = UnixDatagram::bind(&path).unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let worker = thread::spawn(move || {
            for (command, response) in [
                (
                    "LIST_NETWORKS",
                    "network id / ssid / bssid / flags\n1\tIEEE\tany\t[CURRENT]\n2\tIEEE\tany\t\n",
                ),
                ("GET_NETWORK 1 id_str", "FAIL\n"),
                ("GET_NETWORK 2 id_str", TAG),
                ("GET_NETWORK 1 id_str", "FAIL\n"),
                ("GET_NETWORK 2 id_str", TAG),
                ("REMOVE_NETWORK 2", "OK\n"),
            ] {
                let mut buf = [0; 512];
                let (n, sender) = server.recv_from(&mut buf).unwrap();
                assert!(&buf[..n] == command.as_bytes());
                server
                    .send_to(response.as_bytes(), sender.as_pathname().unwrap())
                    .unwrap();
            }
        });
        let ctrl = Control::at(&path).ok().unwrap();
        let matches = ctrl.owned().ok().unwrap();
        assert!(matches.len() == 1 && matches[0].0 == 2);
        assert!(matches!(ctrl.remove(1), Err(Failure::Forget)));
        assert!(ctrl.remove(2).is_ok());
        worker.join().unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancellation_and_bad_key_restore_the_previous_profile_without_saving() {
        for cancel in [false, true] {
            let dir = scratch("rollback");
            let path = dir.join("test");
            let marker = dir.join("active");
            let server = UnixDatagram::bind(&path).unwrap();
            server
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let profile = sample();
            let worker = WifiDriver::new();
            let active = marker.clone();
            assert!(worker.spawn(move |cancelled| {
                let mut ctrl = Control::at(&path).ok().unwrap();
                ctrl.cancelled = cancelled;
                let outcome = activate(&mut ctrl, &profile, &active, || panic!("must not persist"));
                Some(Event::Error(outcome.err().unwrap()))
            }));
            let mut monitor = None;
            let mut restored = false;
            let mut removed = false;
            loop {
                let mut buf = [0; 512];
                let (n, sender) = server.recv_from(&mut buf).unwrap();
                let request = std::str::from_utf8(&buf[..n]).unwrap();
                assert!(!request.contains("password") && !request.contains("IEEE"));
                let response = match request {
                    "LIST_NETWORKS" => {
                        "network id / ssid / bssid / flags\n1\texample\tany\t[CURRENT]\n"
                    }
                    "GET_NETWORK 1 id_str" => "FAIL\n",
                    "STATUS" => "wpa_state=COMPLETED\nid=1\n",
                    "ATTACH" => {
                        monitor = Some(sender.as_pathname().unwrap().to_path_buf());
                        "OK\n"
                    }
                    "ADD_NETWORK" => "2\n",
                    "ENABLE_NETWORK 2" => "OK\n",
                    "REASSOCIATE" if removed => {
                        restored = true;
                        "OK\n"
                    }
                    "REASSOCIATE" if cancel => {
                        worker.cancel();
                        "OK\n"
                    }
                    "REASSOCIATE" => {
                        server
                            .send_to(
                                b"<3>CTRL-EVENT-SSID-TEMP-DISABLED id=2 reason=WRONG_KEY",
                                monitor.as_ref().unwrap(),
                            )
                            .unwrap();
                        "OK\n"
                    }
                    "GET_NETWORK 2 id_str" => TAG,
                    "REMOVE_NETWORK 2" => {
                        removed = true;
                        "OK\n"
                    }
                    "DETACH" => break,
                    _ if request.starts_with("SET_NETWORK 2 ") => "OK\n",
                    _ => panic!("unexpected command"),
                };
                server
                    .send_to(response.as_bytes(), sender.as_pathname().unwrap())
                    .unwrap();
            }
            assert!(removed && restored && !marker.exists());
            let start = Instant::now();
            let result = loop {
                if let Some(event) = worker.poll() {
                    break event;
                }
                assert!(start.elapsed() < Duration::from_secs(2));
                thread::sleep(Duration::from_millis(5));
            };
            assert!(matches!(
                (cancel, result),
                (true, Event::Error(Failure::Unavailable))
                    | (false, Event::Error(Failure::Password))
            ));
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn fake_scan_waits_for_the_monitor_and_keeps_ui_responsive() {
        let dir = scratch("scan");
        let path = dir.join("test");
        let server = UnixDatagram::bind(&path).unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let worker = WifiDriver::new();
        assert!(worker.spawn(move |_| Some(
            Control::at(&path)
                .and_then(|mut ctrl| ctrl.scan(&[]))
                .unwrap_or_else(Event::Error)
        )));
        assert!(worker.busy());
        assert!(!worker.send(Command::Scan));
        let mut buf = [0; 256];
        let (n, monitor) = server.recv_from(&mut buf).unwrap();
        assert!(&buf[..n] == b"ATTACH");
        assert!(worker.poll().is_none());
        server
            .send_to(b"OK\n", monitor.as_pathname().unwrap())
            .unwrap();
        for (command, response) in [
            ("SCAN", "OK\n"),
            (
                "SCAN_RESULTS",
                "bssid / frequency / signal level / flags / ssid\n0\t2412\t-51\t[ESS]\ttest\n",
            ),
            ("STATUS", "wpa_state=DISCONNECTED\n"),
        ] {
            let (n, sender) = server.recv_from(&mut buf).unwrap();
            assert!(&buf[..n] == command.as_bytes());
            if command == "SCAN" {
                server
                    .send_to(
                        b"<3>CTRL-EVENT-SCAN-RESULTS",
                        monitor.as_pathname().unwrap(),
                    )
                    .unwrap();
            }
            server
                .send_to(response.as_bytes(), sender.as_pathname().unwrap())
                .unwrap();
        }
        let (n, _) = server.recv_from(&mut buf).unwrap();
        assert!(&buf[..n] == b"DETACH");
        let start = Instant::now();
        let event = loop {
            if let Some(event) = worker.poll() {
                break event;
            }
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(5));
        };
        assert!(matches!(event,Event::Networks(v) if v.len()==1));
        assert!(!worker.busy() && worker.poll().is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
