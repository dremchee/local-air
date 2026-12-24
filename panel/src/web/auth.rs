use super::{hex, random};
use ring::{digest, pbkdf2};
use std::{
    fs,
    io::{self, Write},
    num::NonZeroU32,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

const ROUNDS: NonZeroU32 = NonZeroU32::new(120_000).unwrap();
const FILE: &str = "web-login.v1";
const DEFAULT: &str = "root";
// A browser tab left open keeps its session through SSE and status reads.
pub(super) const IDLE: Duration = Duration::from_secs(12 * 3600);
pub(super) const LIFETIME: Duration = Duration::from_secs(7 * 24 * 3600);
// Failed attempts are tracked per client address. A small table keeps memory
// bounded. The global ceiling catches a host that rotates through addresses.
const CLIENTS: usize = 16;
const ATTEMPTS: u8 = 5;
const PAUSE: Duration = Duration::from_secs(60);
const LONGEST: Duration = Duration::from_secs(3600);
const GLOBAL: u16 = 64;
const WINDOW: Duration = Duration::from_secs(15 * 60);
// The operator may tap "Deny" by mistake, so the first refusal is free.
const REFUSALS: u8 = 2;
// Addresses that have signed in. Failures elsewhere don't stop them.
const KNOWN: usize = 4;

/// Salt and key copied out of the lock while PBKDF2 runs.
pub(super) type Record = Option<[u8; 48]>;

struct Session {
    id: digest::Digest,
    created: Instant,
    used: Instant,
    active: Arc<AtomicBool>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}

/// Check queued work on the LCD thread without passing it the cookie or
/// taking the authentication lock. A reused session index has a new flag.
#[derive(Clone)]
pub(super) struct Permit {
    active: Arc<AtomicBool>,
    until: Instant,
}

impl Permit {
    pub fn valid(&self, now: Instant) -> bool {
        now < self.until && self.active.load(Ordering::Acquire)
    }
}

struct Client {
    peer: String,
    failures: u8,
    lockouts: u8,
    refusals: u8,
    retry: Instant,
    seen: Instant,
    busy: bool,
}

impl Client {
    fn pause(&mut self, now: Instant) {
        self.failures = 0;
        self.retry = now + backoff(self.lockouts, LONGEST);
        self.lockouts = self.lockouts.saturating_add(1);
    }
}

/// Twice as long after each earlier pause.
fn backoff(earlier: u8, longest: Duration) -> Duration {
    PAUSE.saturating_mul(1 << earlier.min(6)).min(longest)
}

pub(super) struct Auth {
    // Random 128-bit salt followed by a derived SHA256 key.
    record: Record,
    sessions: Vec<Session>,
    clients: Vec<Client>,
    known: Vec<String>,
    failures: u16,
    pauses: u8,
    window: Instant,
    retry: Instant,
}

/// A new record already written and synced next to the live file.
pub(super) struct Staged {
    bytes: [u8; 48],
    tmp: PathBuf,
}
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.tmp);
    }
}

impl Auth {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let record = match read_private(dir, FILE, 48)? {
            Some(bytes) => Some(bytes.try_into().map_err(|_| io::ErrorKind::InvalidData)?),
            None => None,
        };
        let now = Instant::now();
        Ok(Self {
            record,
            sessions: vec![],
            clients: vec![],
            known: vec![],
            failures: 0,
            pauses: 0,
            window: now,
            retry: now,
        })
    }
    pub fn initial(&self) -> bool {
        self.record.is_none()
    }

    /// Reserves one verification for `peer` and returns the record to check
    /// without holding the lock. Every `Ok` must be followed by `settle`.
    pub fn admit(&mut self, peer: &str, now: Instant) -> Result<Record, u16> {
        if self.retry > now && !self.known.iter().any(|k| k == peer) {
            return Err(429);
        }
        let i = match self.clients.iter().position(|c| c.peer == peer) {
            Some(i) => i,
            None => {
                if self.clients.len() >= CLIENTS {
                    // Forget the least recent idle address. Four workers can't
                    // keep all entries busy.
                    let old = (0..self.clients.len())
                        .filter(|&i| !self.clients[i].busy)
                        .min_by_key(|&i| (self.clients[i].retry > now, self.clients[i].seen))
                        .ok_or(429u16)?;
                    self.clients.swap_remove(old);
                }
                self.clients.push(Client {
                    peer: peer.to_owned(),
                    failures: 0,
                    lockouts: 0,
                    refusals: 0,
                    retry: now,
                    seen: now,
                    busy: false,
                });
                self.clients.len() - 1
            }
        };
        let client = &mut self.clients[i];
        client.seen = now;
        if client.busy || client.retry > now {
            return Err(429);
        }
        client.busy = true;
        Ok(self.record)
    }

    pub fn verify(record: &Record, login: &str, password: &str) -> bool {
        let ok = match record {
            Some(bytes) => pbkdf2::verify(
                pbkdf2::PBKDF2_HMAC_SHA256,
                ROUNDS,
                &bytes[..16],
                password.as_bytes(),
                &bytes[16..],
            )
            .is_ok(),
            None => password == DEFAULT,
        };
        ok && login == "root"
    }

    /// Records the outcome of a verification started with `admit`.
    /// A password changed meanwhile makes the result stale without a penalty.
    pub fn settle(
        &mut self,
        peer: &str,
        checked: &Record,
        ok: bool,
        now: Instant,
    ) -> Result<(), u16> {
        let i = self.clients.iter().position(|c| c.peer == peer);
        if let Some(i) = i {
            self.clients[i].busy = false;
        }
        if *checked != self.record {
            return Err(409);
        }
        if ok {
            // Anyone knows the initial password. The operator decides then.
            if !self.initial() {
                self.approve(peer);
            }
            return Ok(());
        }
        // After a pause the window starts at its end.
        if now.saturating_duration_since(self.window) >= WINDOW {
            self.window = now;
            self.failures = 0;
            self.pauses = 0;
        }
        self.failures += 1;
        if self.failures >= GLOBAL {
            self.failures = 0;
            self.retry = now + backoff(self.pauses, WINDOW);
            self.window = self.retry;
            self.pauses = self.pauses.saturating_add(1);
        }
        let Some(client) = i.map(|i| &mut self.clients[i]) else {
            return Err(401);
        };
        client.failures += 1;
        if client.failures < ATTEMPTS {
            return Err(401);
        }
        client.pause(now);
        Err(429)
    }

    /// `peer` has signed in.
    pub fn approve(&mut self, peer: &str) {
        self.clients.retain(|c| c.peer != peer);
        self.known.retain(|k| k != peer);
        if self.known.len() >= KNOWN {
            self.known.remove(0);
        }
        self.known.push(peer.to_owned());
    }

    /// The operator denied `peer` or did not answer. Without a pause it could
    /// cover the LCD with requests and keep the owner from asking.
    pub fn refuse(&mut self, peer: &str, now: Instant) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.peer == peer) {
            client.refusals = client.refusals.saturating_add(1);
            if client.refusals >= REFUSALS {
                client.pause(now);
            }
        }
    }

    /// Derives and syncs a new record without touching the live file.
    pub fn stage(dir: &Path, new: &str) -> io::Result<Staged> {
        let mut bytes = [0u8; 48];
        let (salt, key) = bytes.split_at_mut(16);
        salt.copy_from_slice(&random::<16>()?);
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ROUNDS,
            salt,
            new.as_bytes(),
            key,
        );
        Ok(Staged {
            tmp: stage_file(dir, &bytes)?,
            bytes,
        })
    }

    /// Replaces the record if it is still `expected`. The caller syncs `dir`.
    pub fn commit(&mut self, dir: &Path, expected: &Record, staged: Staged) -> Result<(), u16> {
        if *expected != self.record {
            return Err(409);
        }
        fs::rename(&staged.tmp, dir.join(FILE)).map_err(|_| 500u16)?;
        self.record = Some(staged.bytes);
        self.sessions.clear();
        Ok(())
    }

    pub fn issue(&mut self) -> io::Result<String> {
        self.issue_at(Instant::now())
    }
    pub fn issue_at(&mut self, now: Instant) -> io::Result<String> {
        let token = hex(&random::<32>()?);
        self.expire(now);
        if self.sessions.len() >= 4 {
            self.sessions.remove(0);
        }
        self.sessions.push(Session {
            id: digest::digest(&digest::SHA256, token.as_bytes()),
            created: now,
            used: now,
            active: Arc::new(AtomicBool::new(true)),
        });
        Ok(token)
    }
    pub fn session(&mut self, token: &str) -> Option<usize> {
        self.session_at(token, Instant::now())
    }
    pub fn session_at(&mut self, token: &str, now: Instant) -> Option<usize> {
        self.expire(now);
        let id = digest::digest(&digest::SHA256, token.as_bytes());
        let i = self
            .sessions
            .iter()
            .position(|s| s.id.as_ref() == id.as_ref())?;
        self.sessions[i].used = now;
        Some(i)
    }
    pub fn permit(&self, index: usize) -> Permit {
        let session = &self.sessions[index];
        Permit {
            active: session.active.clone(),
            until: (session.created + LIFETIME).min(session.used + IDLE),
        }
    }
    fn expire(&mut self, now: Instant) {
        self.sessions.retain(|s| {
            now.duration_since(s.used) < IDLE && now.duration_since(s.created) < LIFETIME
        });
    }
    pub fn logout(&mut self, i: usize) {
        self.sessions.remove(i);
    }
}

/// Reads a private file owned by the directory owner. `None` if it is missing.
/// Anything else than a regular 0600 file of at most `max` bytes is an error.
pub(super) fn read_private(dir: &Path, name: &str, max: u64) -> io::Result<Option<Vec<u8>>> {
    let folder = fs::symlink_metadata(dir)?;
    if !folder.is_dir() || folder.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    match fs::symlink_metadata(dir.join(name)) {
        Ok(m)
            if m.is_file()
                && m.len() <= max
                && m.uid() == folder.uid()
                && m.mode() & 0o077 == 0
                && m.nlink() == 1 =>
        {
            let bytes = fs::read(dir.join(name))?;
            match bytes.len() as u64 <= max {
                true => Ok(Some(bytes)),
                false => Err(io::ErrorKind::InvalidData.into()),
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// Writes and syncs a new 0600 file with a random name in `dir`.
pub(super) fn stage_file(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let tmp = dir.join(format!(".web-{}", hex(&random::<8>()?)));
    let result = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        });
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(tmp)
}

/// Atomically replaces `dir/name` with a private copy of `bytes`.
pub(super) fn write_private(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let tmp = stage_file(dir, bytes)?;
    if let Err(e) = fs::rename(&tmp, dir.join(name)) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    sync(dir)
}

pub(super) fn sync(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}
