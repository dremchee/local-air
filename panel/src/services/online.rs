//! Both scheduled and manual checks read only the signed release header.
//! A download requires a separate request. Installation still requires LCD approval.
pub(crate) mod lcd;
use super::{
    ota::{Fetched, Slot, Stage, Store, BUSY},
    package::{self, Release},
};
pub use lcd::Firmware;
#[cfg(not(target_arch = "arm"))]
pub use lcd::Simulated;
use serde_json::{json, Value};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Mutex,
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

#[derive(Clone, Debug)]
enum Request {
    Check,
    Download(Release),
}

#[derive(Default)]
struct State {
    pending: Option<Request>,
    last: Option<Report>,
}

static STATE: Mutex<State> = Mutex::new(State {
    pending: None,
    last: None,
});

struct Report {
    at: u64,
    request: Request,
    result: Result<Fetched, Failure>,
}

impl Report {
    fn offer(&self) -> Option<&Release> {
        match (&self.request, &self.result) {
            (_, Ok(Fetched::Available(r)))
            | (Request::Download(r), Err(Failure::Busy | Failure::Network | Failure::Storage)) => {
                Some(r)
            }
            _ => None,
        }
    }
}

impl State {
    fn request(&mut self, sequence: Option<u32>) -> bool {
        if self.pending.is_some() {
            return false;
        }
        self.pending = Some(match sequence {
            None => Request::Check,
            Some(n) => {
                let Some(r) = self
                    .last
                    .as_ref()
                    .and_then(Report::offer)
                    .filter(|r| r.sequence == n)
                else {
                    return false;
                };
                Request::Download(r.clone())
            }
        });
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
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

pub(crate) fn request(sequence: Option<u32>) -> bool {
    STATE.lock().unwrap().request(sequence)
}

pub(crate) fn report(dir: &Path) -> Value {
    let enabled = Store::open(dir).is_ok_and(|s| s.online());
    let state = STATE.lock().unwrap();
    let last = state.last.as_ref();
    let offer = last.and_then(Report::offer);
    let (result, sequence) = match last.map(|r| &r.result) {
        None => ("", 0),
        Some(Ok(Fetched::Available(r))) => ("available", r.sequence),
        Some(Ok(Fetched::Current(n))) => ("current", *n),
        Some(Ok(Fetched::Staged(n))) => ("staged", *n),
        Some(Ok(Fetched::Downloaded(n))) => ("downloaded", *n),
        Some(Err(Failure::Busy)) => ("busy", 0),
        Some(Err(Failure::Network)) => ("network", 0),
        Some(Err(Failure::Invalid)) => ("invalid", 0),
        Some(Err(Failure::Storage)) => ("storage", 0),
    };
    json!({
        "enabled": enabled,
        "checking": matches!(state.pending, Some(Request::Check)),
        "downloading": matches!(state.pending, Some(Request::Download(_))),
        "downloadFailed": last.is_some_and(|r| matches!(r.request, Request::Download(_)) && r.result.is_err()),
        "checked": last.map_or(0, |r| r.at),
        "result": result,
        "sequence": sequence,
        "offer": offer.map(|r| json!({"sequence":r.sequence,"version":r.version,"notes":r.notes})),
    })
}

fn fetch(store: &Store, request: &Request) -> io::Result<Fetched> {
    let _claim = Slot::claim(&BUSY).ok_or(io::ErrorKind::WouldBlock)?;
    let agent = ureq::Agent::config_builder()
        .proxy(None)
        .https_only(true)
        .max_redirects(4)
        .timeout_global(Some(TIMEOUT))
        .user_agent("Local-Air-CGS1")
        .build()
        .new_agent();
    let mut get = agent.get(URL);
    let expected = match request {
        Request::Check => {
            // Servers may ignore Range. Store::fetch still stops at the signature.
            get = get.header("Range", format!("bytes=0-{}", package::HEADER + 75));
            None
        }
        Request::Download(release) => Some(release),
    };
    let mut response = get.call().map_err(io::Error::other)?;
    let mut body = response
        .body_mut()
        .with_config()
        .limit(package::MAX_BYTES as u64)
        .reader();
    store.fetch(&mut body, expected)
}

fn run(dir: &Path, request: Request) -> Report {
    let result = Store::open(dir).and_then(|store| fetch(&store, &request));
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    Report {
        at,
        request,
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
        if let Some(job) = &self.job {
            if !job.is_finished() {
                return;
            }
            let report = self.job.take().unwrap().join().ok();
            self.finish(now, report);
            return;
        }
        let next = *self.next.get_or_insert(now + FIRST);
        let mut state = STATE.lock().unwrap();
        if state.pending.is_none() {
            if now < next {
                return;
            }
            if !Store::open(dir).is_ok_and(|s| s.online()) {
                self.next = Some(now + DAY);
                return;
            }
            state.request(None);
        }
        let request = state.pending.clone().unwrap();
        drop(state);
        let dir: PathBuf = dir.into();
        self.job = thread::Builder::new()
            .name("ota-online".into())
            .stack_size(512 * 1024)
            .spawn(move || run(&dir, request))
            .ok();
        if self.job.is_none() {
            self.finish(now, None);
        }
    }

    fn finish(&mut self, now: Instant, report: Option<Report>) {
        let mut state = STATE.lock().unwrap();
        let request = state.pending.take().unwrap();
        let report = report.unwrap_or(Report {
            at: 0,
            request,
            result: Err(Failure::Busy),
        });
        self.next = Some(now + if report.result.is_err() { RETRY } else { DAY });
        state.last = Some(report);
    }
}
