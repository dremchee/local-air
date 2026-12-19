//! Opt-in release channel. Off until the owner enables it in the web panel.
//! At most one HTTPS request a day: the signed header of the published
//! package decides whether the rest is read. Downloads only stage a release.
//! Installation always requires explicit approval on the LCD.
pub(crate) mod lcd;
use super::{
    ota::{Fetched, Store, BUSY},
    package,
};
use serde_json::{json, Value};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// GitHub serves the newest non-prerelease asset at this fixed address.
pub const URL: &str =
    "https://github.com/dremchee/local-air/releases/latest/download/local-air-cgs1.lair";
/// Leave time for Wi-Fi, the clock and the station after a boot.
const FIRST: Duration = Duration::from_secs(15 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(60 * 60);
/// About 10 MiB over slow Wi-Fi, including redirects to the asset host.
const TIMEOUT: Duration = Duration::from_secs(15 * 60);

static REQUESTED: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Report>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Report {
    at: u64,
    result: Result<Fetched, Failure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Busy,
    Network,
    Invalid,
    Storage,
}

impl Failure {
    fn of(e: &io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::WouldBlock => Self::Busy,
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => Self::Invalid,
            io::ErrorKind::StorageFull => Self::Storage,
            _ => Self::Network,
        }
    }
}

/// Ask the background loop for one check, even with the daily check off.
pub(super) fn request() {
    REQUESTED.store(true, Ordering::Release);
}

pub(super) fn report(dir: &Path) -> Value {
    let enabled = Store::open(dir).is_ok_and(|s| s.online());
    let last = LAST.lock().ok().and_then(|last| *last);
    let (result, sequence) = match last.map(|r| r.result) {
        None => ("", 0),
        Some(Ok(Fetched::Current(n))) => ("current", n),
        Some(Ok(Fetched::Staged(n))) => ("staged", n),
        Some(Ok(Fetched::Downloaded(n))) => ("downloaded", n),
        Some(Err(Failure::Busy)) => ("busy", 0),
        Some(Err(Failure::Network)) => ("network", 0),
        Some(Err(Failure::Invalid)) => ("invalid", 0),
        Some(Err(Failure::Storage)) => ("storage", 0),
    };
    json!({
        "enabled": enabled,
        "checking": REQUESTED.load(Ordering::Acquire),
        "checked": last.map_or(0, |r| r.at),
        "result": result,
        "sequence": sequence,
    })
}

struct Claim;
impl Claim {
    fn take() -> io::Result<Self> {
        BUSY.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| io::ErrorKind::WouldBlock.into())
    }
}
impl Drop for Claim {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

fn download(store: &Store) -> io::Result<Fetched> {
    let _claim = Claim::take()?;
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .https_only(true)
        .max_redirects(4)
        .timeout_global(Some(TIMEOUT))
        .user_agent("Local-Air-CGS1")
        .build()
        .new_agent();
    let mut response = agent.get(URL).call().map_err(io::Error::other)?;
    let mut body = response
        .body_mut()
        .with_config()
        .limit(package::MAX_BYTES as u64)
        .reader();
    store.fetch(&mut body)
}

fn check(dir: &Path) -> Report {
    let result = Store::open(dir).and_then(|store| download(&store));
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    Report {
        at,
        result: result.map_err(|e| Failure::of(&e)),
    }
}

/// Polled from the render loop. Owns at most one worker thread.
#[derive(Default)]
pub struct Channel {
    next: Option<Instant>,
    job: Option<JoinHandle<Report>>,
}

impl Channel {
    pub fn poll(&mut self, dir: &Path, now: Instant) {
        if self.job.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(report) = self.job.take().and_then(|job| job.join().ok()) {
                let failed = report.result.is_err();
                if let Ok(mut last) = LAST.lock() {
                    *last = Some(report);
                }
                self.next = Some(now + if failed { RETRY } else { DAY });
            }
            REQUESTED.store(false, Ordering::Release);
        }
        if self.job.is_some() {
            return;
        }
        let next = *self.next.get_or_insert(now + FIRST);
        let asked = REQUESTED.load(Ordering::Acquire);
        if !asked && now < next {
            return;
        }
        // Reading the flag touches storage, so only do it when a check is due.
        if !asked && !Store::open(dir).is_ok_and(|s| s.online()) {
            self.next = Some(now + DAY);
            return;
        }
        let dir: PathBuf = dir.into();
        REQUESTED.store(true, Ordering::Release);
        self.job = thread::Builder::new()
            .name("ota-online".into())
            .stack_size(512 * 1024)
            .spawn(move || check(&dir))
            .ok();
        if self.job.is_none() {
            if let Ok(mut last) = LAST.lock() {
                *last = Some(Report {
                    at: 0,
                    result: Err(Failure::Busy),
                });
            }
            REQUESTED.store(false, Ordering::Release);
            self.next = Some(now + RETRY);
        }
    }
}
