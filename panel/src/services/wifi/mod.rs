//! CGS1 only. No shell, credential arguments, diagnostic output or SAVE_CONFIG.
//! All calls into the supplicant, DHCP and the filesystem run off the UI thread.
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
    /// A saved network the last scan did not find.
    pub away: bool,
    /// IPv4 address of the current connection, once the lease arrives.
    pub address: Option<std::net::Ipv4Addr>,
    /// Strongest scanned level in dBm.
    pub level: Option<i16>,
}

pub enum Event {
    Networks(Vec<Network>),
    Connected,
    Forgotten,
    Error(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Password,
    Timeout,
    Unavailable,
    Unsupported,
    Forget,
    Connection,
}

impl Security {
    pub(crate) fn supported(self) -> bool {
        matches!(self, Self::Open | Self::Wpa | Self::Wpa2)
    }
}

mod contract;
use contract::valid_psk;
pub(crate) use contract::{valid_password, valid_ssid};
pub use contract::{Operation, Refusal, PATIENCE};
mod link;
use link::{bars, dbm};
pub use link::{Association, Link, Observation};
mod station;
use station::Station;
mod control;
use control::*;
mod dhcp;
use dhcp::*;
mod profiles;
pub use profiles::observed;
use profiles::*;
mod store;
pub(crate) use store::clear as clear_for_reset;
use store::*;

type Result<T> = std::result::Result<T, Failure>;
const ROOT: &str = device_paths::CONFIG;
/// Saved networks, shared with the stock firmware and the boot restore.
const CONF: &str = "/data/etc/wifi/wpa_supplicant.conf";
const CONTROL: &str = "/var/run/wpa_supplicant/wlan0";
const TAG: &str = "\"air-display\"";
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
        Self::with(None, false)
    }

    pub fn scan_only() -> Self {
        Self::with(None, true)
    }

    pub fn station() -> Self {
        match Station::detect(Path::new("."), 0) {
            Some(station) => Self::with(Some(station), false),
            None => Self::scan_only(),
        }
    }

    fn with(station: Option<Station>, scan_only: bool) -> Self {
        Self {
            job: RefCell::new(None),
            cancelled: Arc::default(),
            station,
            scan_only,
        }
    }

    pub fn read_only(&self) -> bool {
        self.scan_only
    }

    pub fn supports(&self, operation: &Operation) -> bool {
        match operation {
            Operation::Edit(Command::Scan) => true,
            Operation::Edit(_) => !self.scan_only,
            Operation::Reconnect => self.station.is_some(),
        }
    }

    pub fn busy(&self) -> bool {
        self.job.borrow().is_some()
    }

    pub fn send(&self, operation: impl Into<Operation>) -> std::result::Result<(), Refusal> {
        let operation = operation.into();
        if !self.supports(&operation) {
            return Err(Refusal::Unsupported);
        }
        if self.busy() {
            return Err(Refusal::Busy);
        }
        let started = match operation {
            Operation::Edit(command) => self.edit(command),
            Operation::Reconnect => self.reconnect_saved(),
        };
        started.then_some(()).ok_or(Refusal::Unavailable)
    }

    fn edit(&self, command: Command) -> bool {
        if self.scan_only {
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
                let legacy = Path::new(ROOT).join("wifi.json");
                if station
                    .migrate(&legacy, Path::new(CONF), &cancelled)
                    .is_err()
                {
                    air_journal::report!("wireless profiles not migrated");
                }
                let _ = station.resume(Path::new(CONF), cancelled);
                None
            });
        }
        self.spawn(|cancelled| {
            let _ = resume(Path::new(CONF), 0, Control::open, cancelled);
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

/// A lost client cancels its operation. The worker restores the previous
/// network on its own, or `wifi.pending` leaves that to the next panel.
impl Drop for WifiDriver {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Default for WifiDriver {
    fn default() -> Self {
        Self::new()
    }
}

fn execute(cmd: Command, cancelled: Arc<AtomicBool>, station: Option<&Station>) -> Result<Event> {
    let kind = match &cmd {
        Command::Scan => "scan",
        Command::Connect { .. } => "join",
        Command::Saved { .. } => "join saved",
        Command::Forget { .. } => "forget",
    };
    let start = Instant::now();
    let result = execute_inner(cmd, cancelled, station);
    let outcome = match &result {
        Ok(Event::Networks(rows)) => format!("{} networks", rows.len()),
        Ok(Event::Connected) => "connected".into(),
        Ok(Event::Forgotten) => "forgotten".into(),
        Ok(Event::Error(e)) | Err(e) => format!("{e:?}"),
    };
    air_journal::note!("{kind}: {outcome} in {} ms", start.elapsed().as_millis());
    result
}

fn execute_inner(
    cmd: Command,
    cancelled: Arc<AtomicBool>,
    station: Option<&Station>,
) -> Result<Event> {
    running()?;
    let mut ctrl = Control::open()?;
    ctrl.cancelled = cancelled;
    dispatch(cmd, &mut ctrl, Path::new(CONF), 0, station, |ctrl, id| {
        lease(ctrl, id, station)
    })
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
            save_if_active(path, &entries, None, || ctrl.running()).map_err(|_| Failure::Forget)?;
            ctrl.forget_loaded(&ssid).map_err(|_| Failure::Forget)?;
            return Ok(Event::Forgotten);
        }
    };
    let selected = next.ssid.clone();
    entries.push(next);
    activate_with(
        ctrl,
        entries.last().ok_or(Failure::Unavailable)?,
        &marker,
        station,
        acquire,
        |c| save_if_active(path, &entries, Some(&selected), || c.running()),
    )?;
    if station.is_some() && ctrl.enable_saved(&entries, &selected).is_err() {
        air_journal::report!("wireless saved networks not enabled");
    }
    Ok(Event::Connected)
}

/// Only the live panel uses the shared supplicant files. Simulators and
/// previews operate entirely inside their supplied settings directory.
pub(crate) fn reset_networks(
    dir: &Path,
    defaults: &crate::app::preferences::Preferences,
    save: impl FnOnce() -> crate::Result<()>,
) -> crate::Result<()> {
    if dir == Path::new(ROOT) {
        // A hot-loaded panel can be newer than its supervisor. An unconfirmed
        // OTA pair can still revert to a version without boot recovery.
        check_reset_support(
            std::env::var_os("LOCAL_AIR_RESET_MARKER").as_deref(),
            &Path::new(device_paths::ROOT).join("ota"),
        )?;
        let session = Station::detect(Path::new("."), 0).ok_or("Wi-Fi session unavailable")?;
        return session.reset(Path::new(CONF), dir, defaults, save);
    }
    crate::app::reset::execute(dir, None, defaults, save)
}

fn check_reset_support(marker: Option<&std::ffi::OsStr>, ota: &Path) -> io::Result<()> {
    if marker != Some(device_paths::RESET_MARKER.as_ref())
        || ota.join("install").try_exists()?
        || ota.join("trial").try_exists()?
    {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    Ok(())
}

/// Called by the supervisor before the session lock and workers exist.
pub fn recover_settings() -> crate::Result<()> {
    crate::app::reset::recover(Path::new(ROOT), Some(Path::new(CONF)))?;
    Ok(())
}

/// A restarted panel must complete an interrupted commit under the same
/// session lock as the original writer, before loading any preferences.
pub fn recover_session_settings() -> crate::Result<()> {
    let dir = Path::new(ROOT);
    if crate::app::reset::pending(dir)? {
        let session = Station::detect(Path::new("."), 0).ok_or("Wi-Fi session unavailable")?;
        session.recover_reset(dir, Path::new(CONF))?;
    } else if Path::new("wifi.pending").try_exists()? {
        // A previous panel could have died just after unlinking the journal.
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
