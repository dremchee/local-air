//! Single-use local UTC requests. Only created after the appliance child arms its private session.
use super::{
    internet::{Client, Status},
    policy, rtc,
};
use super::{Anchor, Archive, Clock, Reference, Stamp};
use air_sensors::archive::CLOCK;
use device_paths::session::{
    CLOCK_OFFER, CLOCK_REQUEST, CLOCK_RESULT, CLOCK_VERSION, SHUTDOWN_REQUEST, SHUTDOWN_TOKEN,
};
use rustix::fs::OFlags;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u8,
    session: String,
    poll: u64,
    utc_s: i64,
}

struct Verification {
    target: Anchor,
    first: Anchor,
    automatic: Option<(Status, u64)>,
}

// A successful clock_settime followed by a bad read is ambiguous. The
// previous and requested timelines remain plausible, an arbitrary offset
// inside the six-second archive window does not.
struct Recheck {
    target: Anchor,
    previous: Option<Anchor>,
}

impl Recheck {
    fn new(target: Anchor) -> Self {
        Self {
            target,
            previous: None,
        }
    }

    fn observe(&mut self, old: Anchor, tick: u64, wall: Option<u64>) -> Option<u64> {
        let reading = wall.filter(|&ms| old.agrees(tick, ms) || self.target.agrees(tick, ms));
        let confirmed = reading.filter(|&ms| self.previous.is_some_and(|p| p.advances(tick, ms)));
        self.previous = reading.map(|ms| Anchor { tick, ms });
        confirmed
    }
}

/// Whether a reading after a change can be a date. The change itself may lead
/// behind the archive.
fn dated(db: &Archive, target: Anchor, ms: u64) -> bool {
    (db.clock_floor_ms().min(target.ms)..CLOCK.end).contains(&ms)
}

pub(in crate::live) struct Recovery<'a> {
    dir: &'a Path,
    uid: u32,
    ticket: String,
    poll: u64,
    offered: Option<Value>,
    verifying: Option<Verification>,
    recheck: Option<Recheck>,
    client: Client,
    offline: bool,
    // Whether the date set last also reached the hardware clock.
    rtc_saved: Option<bool>,
    save: fn(u64) -> bool,
}

#[cfg(all(target_os = "linux", not(test)))]
fn set_utc(ms: u64) -> io::Result<()> {
    use rustix::time::{clock_settime, ClockId, Timespec};
    clock_settime(
        ClockId::Realtime,
        Timespec {
            tv_sec: (ms / 1000) as i64,
            tv_nsec: ((ms % 1000) * 1_000_000) as _,
        },
    )?;
    Ok(())
}

#[cfg(any(not(target_os = "linux"), test))]
fn set_utc(_: u64) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

impl<'a> Recovery<'a> {
    pub(in crate::live) fn start(clock: &Clock, db: &Archive) -> Option<Self> {
        // Session::configured already checked this UUID (including the trailing LF).
        let ticket = std::env::var("LOCAL_AIR_CHILD_TICKET").ok()?;
        Self::new(Path::new("."), 0, ticket, clock, db)
    }

    fn new(dir: &'a Path, uid: u32, ticket: String, clock: &Clock, db: &Archive) -> Option<Self> {
        for name in [CLOCK_OFFER, CLOCK_REQUEST, CLOCK_RESULT, "clock.next"] {
            let _ = fs::remove_file(dir.join(name));
        }
        let mut panel = Self {
            dir,
            uid,
            ticket,
            poll: 0,
            offered: None,
            verifying: None,
            recheck: None,
            client: Client::default(),
            offline: false,
            rtc_saved: None,
            save: rtc::save,
        };
        if !panel.active() {
            return None;
        }
        panel.refresh(clock, db);
        Some(panel)
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let path = self.dir.join(name);
        let before = fs::symlink_metadata(&path).ok()?;
        if !before.is_file() {
            return None;
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
            .open(path)
            .ok()?;
        // The panel publishes with linkat then unlinks its temporary name.
        // Leave that operation a scheduling opportunity, still require one link.
        if name == CLOCK_REQUEST && before.nlink() == 2 {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let m = file.metadata().ok()?;
        if (m.dev(), m.ino()) != (before.dev(), before.ino())
            || !m.is_file()
            || m.uid() != self.uid
            || m.mode() & 0o7777 != 0o600
            || m.nlink() != 1
            || !(1..=256).contains(&m.len())
        {
            return None;
        }
        let mut bytes = vec![];
        file.take(257).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == m.len()).then_some(bytes)
    }

    fn active(&self) -> bool {
        self.station_active() && self.panel_running()
    }

    fn panel_running(&self) -> bool {
        fs::symlink_metadata(self.dir.join("panel.stop"))
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    }

    fn station_active(&self) -> bool {
        fs::symlink_metadata(self.dir)
            .is_ok_and(|m| m.is_dir() && m.uid() == self.uid && m.mode() & 0o7777 == 0o700)
            && self.read(SHUTDOWN_TOKEN).as_deref() == Some(self.ticket.as_bytes())
            && [
                "station.stop",
                "return.request",
                SHUTDOWN_REQUEST,
                "shutdown.done",
                "shutdown.ready",
            ]
            .iter()
            .all(|n| {
                fs::symlink_metadata(self.dir.join(n))
                    .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
            })
    }

    fn publish(&self, name: &str, data: &Value) -> io::Result<()> {
        let tmp = self.dir.join("clock.next");
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = file
            .write_all(data.to_string().as_bytes())
            .and_then(|_| fs::rename(&tmp, self.dir.join(name)));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    fn refresh(&mut self, clock: &Clock, db: &Archive) {
        self.offered = None;
        if clock.can_recover() && self.verifying.is_none() && self.active() {
            self.poll += 1;
            let offer =
                json!({"version":CLOCK_VERSION,"poll":self.poll,"min_ms":db.clock_floor_ms()});
            if self.publish(CLOCK_OFFER, &offer).is_ok() {
                self.offered = Some(offer);
                return;
            }
        }
        let _ = fs::remove_file(self.dir.join(CLOCK_OFFER));
    }

    fn reply(&self, poll: u64, status: &str, rtc_saved: Option<bool>) {
        let mut result = json!({"version":CLOCK_VERSION,"poll":poll,"status":status});
        if let Some(saved) = rtc_saved {
            result["rtc_saved"] = saved.into();
        }
        if self.publish(CLOCK_RESULT, &result).is_err() {
            air_journal::report!("unable to publish clock result");
        }
    }

    fn take(&self, db: &Archive) -> Option<Request> {
        let path = self.dir.join(CLOCK_REQUEST);
        if fs::symlink_metadata(&path).is_err() {
            return None;
        }
        let request = self
            .read(CLOCK_REQUEST)
            .and_then(|b| serde_json::from_slice::<Request>(&b).ok());
        let current = self
            .offered
            .as_ref()
            .is_some_and(|v| self.read(CLOCK_OFFER).as_deref() == Some(v.to_string().as_bytes()));
        let withdrawn = fs::remove_file(self.dir.join(CLOCK_OFFER)).is_ok();
        let consumed = fs::remove_file(path).is_ok();
        if let Some(r) = &request {
            if consumed
                && r.version == CLOCK_VERSION
                && r.poll == self.poll
                && Some(r.session.as_str()) == self.ticket.strip_suffix('\n')
                && u64::try_from(r.utc_s)
                    .ok()
                    .and_then(|s| s.checked_mul(1000))
                    .is_some_and(|ms| db.clock_valid(ms))
                && current
                && withdrawn
            {
                return request;
            }
        }
        self.reply(request.map_or(self.poll, |r| r.poll), "invalid", None);
        None
    }

    fn local_servers(&self) -> Vec<std::net::Ipv4Addr> {
        self.read("clock.dhcp")
            .and_then(|lease| {
                policy::lan_servers(&lease, |ip| std::net::UdpSocket::bind((ip, 0)).is_ok())
            })
            .unwrap_or_default()
    }

    fn current_network(&self) -> Option<policy::Network> {
        if !fs::read_to_string("/sys/class/net/wlan0/operstate").is_ok_and(|s| s.trim() == "up") {
            return None;
        }
        self.network_from(Path::new("/etc/resolv.conf"))
    }

    fn network_from(&self, resolv: &Path) -> Option<policy::Network> {
        if ["wifi.pending", "wifi.dhcp"]
            .iter()
            .any(|name| self.dir.join(name).try_exists().unwrap_or(true))
        {
            return None;
        }
        // Only a hooked DHCP client creates this marker. An empty marker
        // means renewal is still pending, even after delivery of SIGUSR1.
        let lease = || match fs::symlink_metadata(self.dir.join("clock.lease")) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(None),
            Err(_) => None,
            Ok(_) => self
                .read("clock.lease")
                .filter(|v| !v.trim_ascii().is_empty())
                .map(Some),
        };
        let before = lease()?;
        let servers = policy::servers(Path::new(crate::live::profile::DISPLAY), self.uid);
        let mut network = policy::Network::read(self.local_servers(), resolv, servers)?;
        if lease()? != before {
            return None;
        }
        network.lease = before;
        Some(network)
    }

    pub(in crate::live) fn sync_status(&self) -> &'static str {
        if self.offline {
            Status::Unavailable.name()
        } else {
            self.client.status().name()
        }
    }

    pub(in crate::live) fn sync_report(&self) -> super::SyncReport {
        let report = super::SyncReport {
            status: self.sync_status(),
            source: self.client.source_name(),
            error: if self.offline {
                Some("network_pending")
            } else {
                self.client.error()
            },
            rtc_saved: self.rtc_saved,
        };
        static SEEN: std::sync::Mutex<Option<(&str, Option<&str>)>> = std::sync::Mutex::new(None);
        let state = Some((report.status, report.error));
        if let Ok(mut seen) = SEEN.lock() {
            if *seen != state {
                air_journal::note!(
                    "time sync {} {}",
                    report.status,
                    report.error.unwrap_or("ok")
                );
                *seen = state;
            }
        }
        report
    }

    fn poll_network(
        &mut self,
        origin: std::time::Instant,
        automatic: bool,
        network: Option<&policy::Network>,
    ) -> Option<Anchor> {
        self.offline = automatic && network.is_none();
        if !self.panel_running() {
            // A UI reload must not restart the one-hour interval. Hold only a
            // completed sync on an unchanged network. Never poll or accept a
            // partial pair while the panel is stopped.
            if automatic && network.is_some_and(|n| self.client.synced_on(n)) {
                return None;
            }
            return self.client.poll(origin, None);
        }
        self.client.poll(origin, network.cloned())
    }

    pub(in crate::live) fn sample(
        &mut self,
        clock: &mut Clock,
        db: &Archive,
        snapshot: Option<&[u8]>,
        stopped: impl Fn() -> io::Result<bool>,
    ) -> Stamp {
        let origin = clock.origin;
        let prefs = Path::new(crate::live::profile::DISPLAY);
        let automatic = policy::automatic_in(snapshot)
            && self.station_active()
            && matches!(stopped(), Ok(false));
        let network = automatic.then(|| self.current_network()).flatten();
        let sample = self
            .poll_network(origin, automatic, network.as_ref())
            .filter(|_| {
                network.is_some()
                    && policy::automatic(prefs, self.uid)
                    && self.current_network() == network
            });
        self.cycle(
            clock,
            db,
            sample,
            stopped,
            || {
                (
                    origin.elapsed().as_millis() as u64,
                    crate::live::direct::now_ms().ok(),
                )
            },
            set_utc,
        )
    }

    fn cycle(
        &mut self,
        clock: &mut Clock,
        db: &Archive,
        sample: Option<Anchor>,
        stopped: impl Fn() -> io::Result<bool>,
        mut read: impl FnMut() -> (u64, Option<u64>),
        set: impl FnOnce(u64) -> io::Result<()>,
    ) -> Stamp {
        let cold = matches!(clock.reference, Reference::Waiting { .. });
        let request = if cold { self.take(db) } else { None };
        let allowed = (request.is_some() || sample.is_some() || self.verifying.is_some())
            && self.active()
            && matches!(stopped(), Ok(false));
        // A first external candidate or a confirmed manual request wins.
        let (now, wall) = read();
        if let Some(check) = self.verifying.take() {
            let verified = wall.filter(|&ms| {
                dated(db, check.target, ms)
                    && check.target.agrees(now, ms)
                    && check.first.advances(now, ms)
            });
            let mut confirmed = None;
            if let Some((status, revision)) = check.automatic {
                // A local readback may still confirm the wall clock, but cannot
                // mark a different network synchronized or commit its RTC.
                if self.client.status() != Status::Off && revision == self.client.revision() {
                    confirmed = verified;
                    let result = match verified {
                        Some(_) if status == Status::Checking => Status::Checking,
                        Some(ms) if allowed && (self.save)(ms) => {
                            self.rtc_saved = Some(true);
                            Status::Synced
                        }
                        _ => Status::Failed,
                    };
                    self.client.finish(result);
                }
            } else if let Some(ms) = verified {
                let saved = allowed && (self.save)(ms);
                self.rtc_saved = Some(saved);
                self.reply(self.poll, "accepted", Some(saved));
            } else {
                self.reply(self.poll, "failed", None);
            }
            // Never replace a live anchor with an unconfirmed correction.
            let stamp = if cold {
                clock.finish(now, 0, verified)
            } else if let Some(stamp) = confirmed.and_then(|ms| clock.corrected(now, ms)) {
                stamp
            } else {
                self.recheck = verified.is_none().then(|| Recheck::new(check.target));
                clock.sample(db, now, verified)
            };
            if cold {
                self.refresh(clock, db);
            }
            return stamp;
        }
        let wall = match (&mut self.recheck, &clock.reference) {
            (Some(recheck), Reference::Known(old)) => {
                recheck.observe(*old, now, wall.filter(|&ms| db.clock_valid(ms)))
            }
            _ => wall,
        };
        let stamp = clock.sample(db, now, wall);
        if stamp.trusted {
            self.recheck = None;
        } else {
            self.client.lost_clock();
        }
        let action = if let Some(r) = request {
            if allowed && clock.can_recover() {
                Some((r.utc_s as u64 * 1000, None))
            } else {
                self.reply(r.poll, "invalid", None);
                None
            }
        } else if let Some(candidate) = sample.filter(|_| allowed && !(cold && stamp.trusted)) {
            match policy::target(clock, db, candidate, now) {
                Ok((ms, status)) => Some((ms, Some(status))),
                Err(status) => {
                    self.client.finish(status);
                    None
                }
            }
        } else {
            None
        };
        if let Some((ms, automatic)) = action {
            let target = Anchor { ms, tick: now };
            if set(ms).is_ok() {
                let (tick, wall) = read();
                if let Some(ms) =
                    wall.filter(|&ms| dated(db, target, ms) && target.agrees(tick, ms))
                {
                    self.verifying = Some(Verification {
                        target,
                        first: Anchor { ms, tick },
                        automatic: automatic.map(|status| (status, self.client.revision())),
                    });
                } else if !cold {
                    self.recheck = Some(Recheck::new(target));
                }
            }
            if self.verifying.is_none() {
                if automatic.is_some() {
                    self.client.finish(Status::Failed);
                } else {
                    self.reply(self.poll, "failed", None);
                }
            }
        }
        if cold {
            self.refresh(clock, db);
        }
        stamp
    }
}

impl Drop for Recovery<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.dir.join(CLOCK_OFFER));
    }
}

#[cfg(test)]
mod tests;
