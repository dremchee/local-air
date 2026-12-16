//! Single-use local UTC requests. Only created after the appliance child arms its private session.
use super::{
    internet::{Client, Status},
    policy, rtc,
};
use super::{Anchor, Archive, Clock, Reference, Stamp};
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
        for name in ["clock.offer", "clock.request", "clock.result", "clock.next"] {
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
        if name == "clock.request" && before.nlink() == 2 {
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
            && self.read("shutdown.token").as_deref() == Some(self.ticket.as_bytes())
            && [
                "station.stop",
                "return.request",
                "shutdown.request",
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
            let offer = json!({"version":1,"poll":self.poll,"min_ms":db.clock_floor_ms()});
            if self.publish("clock.offer", &offer).is_ok() {
                self.offered = Some(offer);
                return;
            }
        }
        let _ = fs::remove_file(self.dir.join("clock.offer"));
    }

    fn reply(&self, poll: u64, status: &str, rtc_saved: Option<bool>) {
        let mut result = json!({"version":1,"poll":poll,"status":status});
        if let Some(saved) = rtc_saved {
            result["rtc_saved"] = saved.into();
        }
        if self.publish("clock.result", &result).is_err() {
            eprintln!("unable to publish clock result");
        }
    }

    fn take(&self, db: &Archive) -> Option<Request> {
        let path = self.dir.join("clock.request");
        if fs::symlink_metadata(&path).is_err() {
            return None;
        }
        let request = self
            .read("clock.request")
            .and_then(|b| serde_json::from_slice::<Request>(&b).ok());
        let current = self
            .offered
            .as_ref()
            .is_some_and(|v| self.read("clock.offer").as_deref() == Some(v.to_string().as_bytes()));
        let withdrawn = fs::remove_file(self.dir.join("clock.offer")).is_ok();
        let consumed = fs::remove_file(path).is_ok();
        if let Some(r) = &request {
            if consumed
                && r.version == 1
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
        let mut network = policy::Network::read(self.local_servers(), resolv)?;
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
        super::SyncReport {
            status: self.sync_status(),
            source: self.client.source_name(),
            error: if self.offline {
                Some("network_pending")
            } else {
                self.client.error()
            },
        }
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
                db.clock_valid(ms) && check.target.agrees(now, ms) && check.first.advances(now, ms)
            });
            if let Some((status, revision)) = check.automatic {
                // A local readback may still confirm the wall clock, but cannot
                // mark a different network synchronized or commit its RTC.
                if self.client.status() != Status::Off && revision == self.client.revision() {
                    let result = match verified {
                        Some(_) if status == Status::Checking => Status::Checking,
                        Some(ms) if allowed && (self.save)(ms) => Status::Synced,
                        _ => Status::Failed,
                    };
                    self.client.finish(result);
                }
            } else if let Some(ms) = verified {
                self.reply(self.poll, "accepted", Some(allowed && (self.save)(ms)));
            } else {
                self.reply(self.poll, "failed", None);
            }
            // Never replace a live anchor with an unconfirmed correction.
            let stamp = if cold {
                clock.finish(now, 0, verified)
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
                if let Some(ms) = wall.filter(|&ms| db.clock_valid(ms) && target.agrees(tick, ms)) {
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
        let _ = fs::remove_file(self.dir.join("clock.offer"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{live::clock::Boot, supervisor::shutdown::fixture};
    use std::os::unix::fs::symlink;

    const T: u64 = 1_797_336_000_000;
    const OLD: u64 = T - 40 * 86_400_000;

    fn run(name: &str, wall: u64, test: impl FnOnce(&mut Recovery, &mut Clock, &mut Archive)) {
        fixture(name, |session, dir| {
            session.arm().unwrap();
            let ticket = fs::read_to_string(dir.join("shutdown.token")).unwrap();
            let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            db.accept(OLD, [Some(630.), None, None, None]).unwrap();
            let mut clock =
                Clock::start(&db, Some(wall), &Boot::Appliance { rtc_failed: true }).unwrap();
            let mut p =
                Recovery::new(dir, fs::metadata(dir).unwrap().uid(), ticket, &clock, &db).unwrap();
            assert_eq!(p.offered, Some(json!({"version":1,"poll":1,"min_ms":OLD})));
            p.save = |_| panic!("unexpected RTC write");
            test(&mut p, &mut clock, &mut db);
        });
    }

    impl Recovery<'_> {
        fn request(&self) -> Value {
            json!({"version":1,"poll":self.poll,"session":self.ticket.trim_end(),"utc_s":T/1000})
        }

        fn result(&self, poll: u64, status: &str) {
            assert_eq!(
                serde_json::from_slice::<Value>(&self.read("clock.result").unwrap()).unwrap(),
                if status == "accepted" {
                    json!({"version":1,"poll":poll,"status":status,"rtc_saved":true})
                } else {
                    json!({"version":1,"poll":poll,"status":status})
                }
            );
        }

        fn observe(&mut self, clock: &mut Clock, db: &Archive, tick: u64, ms: u64) -> Stamp {
            self.cycle(
                clock,
                db,
                None,
                || Ok(false),
                || (tick, Some(ms)),
                |_| panic!("unexpected clock write"),
            )
        }
    }

    #[test]
    fn manual_target_near_rejected_line_needs_two_real_reads_before_retention() {
        run("utc-confirm", T - 2_000 + 250, |p, c, db| {
            let req = p.request();
            p.publish("clock.request", &req).unwrap();
            let mut reads = [(2000, Some(T + 250)), (2002, Some(T + 2))].into_iter();
            let first = p.cycle(
                c,
                db,
                None,
                || Ok(false),
                || reads.next().unwrap(),
                |s| {
                    assert_eq!(s, T);
                    Ok(())
                },
            );
            assert!(!first.trusted);
            assert!(p.read("clock.offer").is_none());
            assert!(p.read("clock.result").is_none());
            assert_eq!(db.clock_floor_ms(), OLD);
            p.publish("clock.request", &req).unwrap();
            p.save = |ms| {
                assert_eq!(ms, T + 2000);
                true
            };
            let second = p.observe(c, db, 4000, T + 2000);
            assert_eq!(second.persisted(), Some(T + 2000));
            p.result(1, "accepted");
            assert!(p.read("clock.offer").is_none());
            db.accept(second.ms, [Some(700.), None, None, None])
                .unwrap();
            db.checkpoint().unwrap();
            let max: u64 = db
                .connection()
                .query_row("SELECT max(observed_ms) FROM readings", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(max, T + 2000);
            assert!(!p.observe(c, db, 6000, 0).trusted);
            assert!(p.read("clock.offer").is_none());
        });
    }

    #[test]
    fn manual_recovery_wins_and_reports_rtc_failure_separately() {
        run("utc-hardware", 0, |p, c, db| {
            p.publish("clock.request", &p.request()).unwrap();
            let mut reads = [(2000, Some(2000)), (2001, Some(T + 1))].into_iter();
            let network = Anchor {
                tick: 1999,
                ms: OLD + 5000,
            };
            let first = p.cycle(
                c,
                db,
                Some(network),
                || Ok(false),
                || reads.next().unwrap(),
                |ms| {
                    assert_eq!(ms, T);
                    Ok(())
                },
            );
            assert!(!first.trusted);
            p.save = |ms| {
                assert_eq!(ms, T + 2000);
                false
            };
            assert!(p.observe(c, db, 4000, T + 2000).trusted);
            let result: Value = serde_json::from_slice(&p.read("clock.result").unwrap()).unwrap();
            assert_eq!(
                result,
                json!({"version":1,"poll":1,"status":"accepted","rtc_saved":false})
            );
            p.save = |_| panic!("second RTC attempt");
            assert!(p.observe(c, db, 6000, T + 4000).trusted);
        });
    }

    #[test]
    fn automatic_boot_corrects_only_near_the_archive_then_verifies_before_saving() {
        run("utc-network", 0, |p, c, db| {
            p.client.finish(Status::Checking);
            for ms in [OLD - 1, T] {
                let stamp = p.cycle(
                    c,
                    db,
                    Some(Anchor { tick: 2000, ms }),
                    || Ok(false),
                    || (2000, Some(2000)),
                    |_| panic!(),
                );
                assert!(!stamp.trusted);
                assert_eq!(p.sync_status(), "conflict");
                assert_eq!(db.clock_floor_ms(), OLD);
            }
            let mut reads = [(22000, Some(22000)), (22001, Some(OLD + 22001))].into_iter();
            let stamp = p.cycle(
                c,
                db,
                Some(Anchor {
                    tick: 21000,
                    ms: OLD + 21000,
                }),
                || Ok(false),
                || reads.next().unwrap(),
                |t| {
                    assert_eq!(t, OLD + 22000);
                    Ok(())
                },
            );
            assert!(!stamp.trusted);
            assert!(p.read("clock.offer").is_none());
            p.save = |ms| {
                assert_eq!(ms, OLD + 24000);
                true
            };
            let next = p.observe(c, db, 24000, OLD + 24000);
            assert!(next.trusted);
            assert_eq!(p.sync_status(), "synced");
            assert!(p.read("clock.result").is_none());
            db.accept(next.ms, [Some(700.), None, None, None]).unwrap();
            db.checkpoint().unwrap();
            assert_eq!(db.clock_floor_ms(), OLD + 24000);
        });
    }

    #[test]
    fn offline_reboot_and_pending_dhcp_preserve_all_96_quarters() {
        use crate::{
            history::Window,
            live::{voc::Progress, Feed},
        };
        fixture("offline-day", |session, dir| {
            session.arm().unwrap();
            let ticket = fs::read_to_string(dir.join("shutdown.token")).unwrap();
            let file = dir.join("history.sqlite3");
            let resolver = dir.join("resolv.test");
            let marker = dir.join("clock.lease");
            let uid = fs::metadata(dir).unwrap().uid();
            const HALF: u64 = 12 * 3600 * 1000;
            const SLOT: u64 = 900_000;
            // Boot once without a link, then restart with an address and
            // stale DNS while the DHCP hook is still awaiting a reply.
            for boot in [0, 1] {
                let mut db = Archive::open(&file).unwrap();
                let start = T + boot * HALF;
                if boot == 1 {
                    assert_eq!(db.clock_floor_ms(), start);
                    fs::write(&resolver, "nameserver 192.168.10.1\n").unwrap();
                    fs::OpenOptions::new()
                        .create_new(true)
                        .write(true)
                        .mode(0o600)
                        .open(&marker)
                        .unwrap();
                }
                let mut clock =
                    Clock::start(&db, Some(start), &Boot::Appliance { rtc_failed: false }).unwrap();
                let mut p = Recovery::new(dir, uid, ticket.clone(), &clock, &db).unwrap();
                p.save = |_| panic!("offline run cannot save RTC");
                let feed = Feed::default();
                let disabled = feed.snapshot().sensors.pm25;
                let net = p.network_from(&resolver);
                assert!(net.is_none());
                for tick in (2000..=HALF).step_by(2000) {
                    let wall = start + tick;
                    let reply = p.poll_network(clock.origin, true, net.as_ref());
                    assert!(reply.is_none());
                    let stamp = p.observe(&mut clock, &db, tick, wall);
                    assert!(stamp.trusted && stamp.ms == wall);
                    let co2 = 600. + ((wall - T) / SLOT) as f32;
                    let values = [Some(co2), Some(23.), Some(45.), Some(71.)];
                    feed.stage(
                        disabled,
                        std::time::Instant::now(),
                        Some(p.sync_report()),
                        None,
                    );
                    feed.push(stamp, values, values, [0; 3], 20, Progress::Ready);
                    let stored = db.accept(stamp.ms, values).unwrap();
                    assert_eq!(stored, tick % SLOT == 0);
                    if stored {
                        let frame = feed.snapshot();
                        assert!(frame.clock_trusted && frame.clock_available);
                        assert_eq!(frame.time_sync, Some("unavailable"));
                        assert_eq!(frame.time_sync_source, None);
                        assert_eq!(frame.time_sync_error, Some("network_pending"));
                        assert_eq!(frame.sensors.co2.sampled_ms, Some(wall));
                        assert_eq!(frame.sensors.co2.value, Some(co2));
                        assert_eq!(frame.sensors.co2.polls, tick / 2000);
                    }
                }
                db.checkpoint().unwrap();
                assert!(!dir.join("clock.offer").exists());
                if boot == 1 {
                    // A fresh lease enters the quiet period, no DNS/UDP I/O.
                    fs::write(&marker, "new.123\n").unwrap();
                    let network = p.network_from(&resolver).unwrap();
                    assert!(p.poll_network(clock.origin, true, Some(&network)).is_none());
                    assert_eq!(p.sync_status(), "checking");
                }
            }
            let db = Archive::read_only(&file).unwrap();
            let now = T + 2 * HALF;
            let response = db
                .display_history_with_offset(now, Window::Day, None)
                .unwrap();
            assert_eq!(response["start_ms"], T + SLOT);
            assert_eq!(response["end_ms"], now);
            let sensors = &response["sensors"];
            for key in ["co2", "temperature", "humidity", "tvoc", "pm25"] {
                assert_eq!(sensors[key].as_array().unwrap().len(), 96);
            }
            for i in 0..96 {
                assert_eq!(sensors["co2"][i].as_f64(), Some(601. + i as f64));
                for (key, value) in [("temperature", 23.), ("humidity", 45.), ("tvoc", 71.)] {
                    assert_eq!(sensors[key][i].as_f64(), Some(value));
                }
                assert!(sensors["pm25"][i].is_null());
            }
        });
    }

    #[test]
    fn panel_swap_keeps_completed_sync_only_on_the_same_lease() {
        run("panel-synced", 0, |p, c, _| {
            let resolver = p.dir.join("resolv.test");
            fs::write(&resolver, "nameserver 192.168.1.1\n").unwrap();
            let mut network = p.network_from(&resolver).unwrap();
            network.lease = Some(b"first".to_vec());
            assert!(p.poll_network(c.origin, true, Some(&network)).is_none());
            p.client.finish(Status::Synced);
            let revision = p.client.revision();
            let stop = p.dir.join("panel.stop");
            fs::write(&stop, "").unwrap();
            assert!(p.station_active(), "the collector keeps its session");
            assert!(!p.active(), "no clock writes during a panel swap");
            assert!(p.poll_network(c.origin, true, Some(&network)).is_none());
            assert_eq!(p.sync_status(), "synced");
            fs::remove_file(&stop).unwrap();
            assert!(p.poll_network(c.origin, true, Some(&network)).is_none());
            assert_eq!(p.sync_status(), "synced");
            assert_eq!(p.client.revision(), revision);

            fs::write(&stop, "").unwrap();
            network.lease = Some(b"second".to_vec());
            assert!(p.poll_network(c.origin, true, Some(&network)).is_none());
            assert_eq!(p.sync_status(), "off");
            fs::remove_file(&stop).unwrap();
            assert!(p.poll_network(c.origin, true, Some(&network)).is_none());
            assert_eq!(p.sync_status(), "checking");
            assert_ne!(p.client.revision(), revision);
            p.client.finish(Status::Synced);
            fs::write(&stop, "").unwrap();
            assert!(p.poll_network(c.origin, true, None).is_none());
            assert_eq!(p.sync_report().error, Some("network_pending"));
            assert!(!p.client.synced_on(&network));
            fs::write(p.dir.join("station.stop"), "").unwrap();
            assert!(!p.station_active());
        });
    }

    #[test]
    fn panel_swap_cancels_pending_sync_and_never_ignores_opt_out() {
        run("panel-pending", 0, |p, c, _| {
            let resolver = p.dir.join("resolv.test");
            fs::write(&resolver, "nameserver 192.168.1.1\n").unwrap();
            let network = p.network_from(&resolver).unwrap();
            let stop = p.dir.join("panel.stop");
            for enabled in [true, false] {
                assert!(p.poll_network(c.origin, true, Some(&network)).is_none());
                assert_eq!(p.sync_status(), "checking");
                if !enabled {
                    p.client.finish(Status::Synced);
                }
                fs::write(&stop, "").unwrap();
                let revision = p.client.revision();
                assert!(p
                    .poll_network(c.origin, enabled, enabled.then_some(&network))
                    .is_none());
                assert_eq!(p.sync_status(), "off");
                assert_ne!(p.client.revision(), revision);
                fs::remove_file(&stop).unwrap();
            }
        });
    }

    #[test]
    fn static_network_resumes_clock_only_after_wifi_reconciliation() {
        run("static-wifi", 0, |p, _, _| {
            let resolver = p.dir.join("resolv.test");
            fs::write(&resolver, "nameserver 192.168.1.1\n").unwrap();
            for name in ["wifi.pending", "wifi.dhcp"] {
                let path = p.dir.join(name);
                fs::write(&path, "renew").unwrap();
                assert!(p.network_from(&resolver).is_none());
                fs::remove_file(path).unwrap();
                assert!(p.network_from(&resolver).is_some());
            }
        });
    }

    #[test]
    fn new_dhcp_lease_between_clock_write_and_readback_does_not_save_old_sync() {
        run("utc-new-lease", 0, |p, c, db| {
            let resolve = p.dir.join("resolv.test");
            let marker = p.dir.join("clock.lease");
            fs::write(&resolve, "nameserver 192.168.1.1\n").unwrap();
            assert!(p.network_from(&resolve).is_some(), "static IPv4");
            let mut receipt = fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&marker)
                .unwrap();
            assert!(p.network_from(&resolve).is_none(), "DHCP in progress");
            receipt.write_all(b"first.123\n").unwrap();
            let first = p.network_from(&resolve).unwrap();
            assert!(p.client.poll(c.origin, Some(first.clone())).is_none());
            let mut reads = [(22000, Some(22000)), (22001, Some(OLD + 22001))].into_iter();
            let stamp = p.cycle(
                c,
                db,
                Some(Anchor {
                    tick: 21000,
                    ms: OLD + 21000,
                }),
                || Ok(false),
                || reads.next().unwrap(),
                |t| {
                    assert_eq!(t, OLD + 22000);
                    Ok(())
                },
            );
            assert!(!stamp.trusted && p.verifying.is_some());
            // Different lease, same DNS servers and no option 42 on either LAN.
            fs::write(&marker, "other.123\n").unwrap();
            let second = p.network_from(&resolve).unwrap();
            assert!(first != second);
            assert!(p.client.poll(c.origin, Some(second)).is_none());
            p.save = |_| panic!("RTC cannot be saved on behalf of the previous network");
            let local = p.observe(c, db, 24000, OLD + 24000);
            assert!(local.trusted);
            assert_eq!(p.sync_status(), "checking");
            assert_eq!(db.clock_floor_ms(), OLD);
            db.accept(local.ms, [Some(630.), None, None, None]).unwrap();
            db.checkpoint().unwrap();
            assert_eq!(db.clock_floor_ms(), OLD + 24000);
        });
    }

    #[test]
    fn normal_network_sync_limits_steps_and_stops_before_an_untrusted_change() {
        run("utc-working", 0, |p, _, db| {
            let mut c = Clock::new(T);
            let mut p = Recovery::new(p.dir, p.uid, p.ticket.clone(), &c, db).unwrap();
            p.save = |_| panic!("no RTC save on partial correction");
            assert!(p.read("clock.offer").is_none());
            for (tick, delta, status) in [(2000, 0, "synced"), (4000, 6001, "conflict")] {
                let stamp = p.cycle(
                    &mut c,
                    db,
                    Some(Anchor {
                        tick,
                        ms: T + tick + delta,
                    }),
                    || Ok(false),
                    || (tick, Some(T + tick)),
                    |_| panic!(),
                );
                assert!(stamp.trusted);
                assert_eq!(p.sync_status(), status);
            }
            let mut reads = [(6000, Some(T + 6000)), (6001, Some(T + 5501))].into_iter();
            let stamp = p.cycle(
                &mut c,
                db,
                Some(Anchor {
                    tick: 6000,
                    ms: T + 4000,
                }),
                || Ok(false),
                || reads.next().unwrap(),
                |t| {
                    assert_eq!(t, T + 5500);
                    Ok(())
                },
            );
            assert_eq!(stamp.persisted(), Some(T + 6000));
            let next = p.observe(&mut c, db, 8000, T + 7500);
            assert!(next.trusted && next.ms > stamp.ms);
            assert_eq!(p.sync_status(), "checking");
            let _ = p.cycle(
                &mut c,
                db,
                Some(Anchor {
                    tick: 10000,
                    ms: T + 10000,
                }),
                || Ok(true),
                || (10000, Some(T + 9500)),
                |_| panic!(),
            );
        });
    }

    #[test]
    fn failed_network_readback_never_uses_the_wider_archive_tolerance() {
        for first_bad in [false, true] {
            for recover_at_target in [false, true] {
                run("utc-bad-step", 0, |p, _, db| {
                    let mut c = Clock::new(T);
                    let mut p = Recovery::new(p.dir, p.uid, p.ticket.clone(), &c, db).unwrap();
                    p.client.finish(Status::Checking);
                    p.save = |_| panic!("unverified time written to RTC");
                    let first = if first_bad { T + 8001 } else { T + 2501 };
                    let mut reads = [(2000, Some(T + 2000)), (2001, Some(first))].into_iter();
                    let before = p.cycle(
                        &mut c,
                        db,
                        Some(Anchor {
                            tick: 2000,
                            ms: T + 2500,
                        }),
                        || Ok(false),
                        || reads.next().unwrap(),
                        |t| {
                            assert_eq!(t, T + 2500);
                            Ok(())
                        },
                    );
                    assert_eq!(before.persisted(), Some(T + 2000));
                    db.accept(before.ms, [Some(630.), None, None, None])
                        .unwrap();
                    db.checkpoint().unwrap();
                    // A wrong correction can continue ticking and stay within
                    // six seconds of the old line. Never use that to re-anchor.
                    for tick in [4000, 6000, 8000] {
                        let stamp = p.observe(&mut c, db, tick, T + tick + 6000);
                        assert_eq!(stamp.persisted(), None);
                        assert_eq!(stamp.ms, T + tick);
                        assert_eq!(p.sync_status(), "failed");
                        assert_eq!(c.confirmed_seconds(), None);
                        assert_eq!(db.clock_floor_ms(), T + 2000);
                    }
                    let offset = if recover_at_target { 500 } else { 0 };
                    let next = p.observe(&mut c, db, 10000, T + 10000 + offset);
                    assert_eq!(next.persisted(), None);
                    let good = p.observe(&mut c, db, 12000, T + 12000 + offset);
                    assert_eq!(good.persisted(), Some(T + 12000 + offset));
                    db.accept(good.ms, [Some(645.), None, None, None]).unwrap();
                    db.checkpoint().unwrap();
                    assert_eq!(db.clock_floor_ms(), good.ms);
                    assert_eq!(p.sync_status(), "failed");
                });
            }
        }
    }

    #[test]
    fn stuck_initial_date_allows_manual_or_automatic_recovery() {
        for manual in [true, false] {
            run("utc-stuck", OLD + 10000, |p, c, db| {
                let frozen = OLD + 10000;
                assert!(!p.observe(c, db, 2000, frozen).trusted);
                assert!(p.read("clock.offer").is_none());
                for tick in (4000..=20000).step_by(2000) {
                    assert!(!p.observe(c, db, tick, frozen).trusted);
                    assert!(p.read("clock.offer").is_some());
                }
                let poll = p.poll;
                let (sample, target) = if manual {
                    p.publish("clock.request", &p.request()).unwrap();
                    (None, T)
                } else {
                    p.client.finish(Status::Checking);
                    (
                        Some(Anchor {
                            tick: 22000,
                            ms: OLD + 22000,
                        }),
                        OLD + 22000,
                    )
                };
                let mut reads = [(22000, Some(frozen)), (22001, Some(target + 1))].into_iter();
                let first = p.cycle(
                    c,
                    db,
                    sample,
                    || Ok(false),
                    || reads.next().unwrap(),
                    |ms| {
                        assert_eq!(ms, target);
                        Ok(())
                    },
                );
                assert!(!first.trusted);
                assert_eq!(db.clock_floor_ms(), OLD);
                assert!(p.read("clock.offer").is_none());
                p.save = |_| true;
                let second = p.observe(c, db, 24000, target + 2000);
                assert_eq!(second.persisted(), Some(target + 2000));
                if manual {
                    p.result(poll, "accepted");
                } else {
                    assert_eq!(p.sync_status(), "synced");
                }
            });
        }
    }

    #[test]
    fn a_recovered_clock_wins_over_the_pending_offer_after_a_freeze() {
        run("utc-thaw", 0, |p, c, db| {
            assert!(!p.observe(c, db, 2000, OLD + 10000).trusted);
            assert!(!p.observe(c, db, 4000, OLD + 10000).trusted);
            let poll = p.poll;
            assert!(p.read("clock.offer").is_some());
            p.publish("clock.request", &p.request()).unwrap();
            assert!(p.observe(c, db, 6000, OLD + 12000).trusted);
            p.result(poll, "invalid");
            assert!(p.read("clock.offer").is_none());
        });
    }

    #[test]
    fn failed_write_and_replayed_poll_cannot_advance_archive() {
        run("utc-fail", 0, |p, c, db| {
            let req = p.request();
            p.publish("clock.request", &req).unwrap();
            assert!(
                !p.cycle(
                    c,
                    db,
                    None,
                    || Ok(false),
                    || (2000, Some(2000)),
                    |_| Err(io::ErrorKind::PermissionDenied.into())
                )
                .trusted
            );
            p.result(1, "failed");
            assert_eq!(p.poll, 2);
            p.publish("clock.request", &req).unwrap();
            assert!(!p.observe(c, db, 4000, 4000).trusted);
            p.result(1, "invalid");
            assert_eq!(db.clock_floor_ms(), OLD);
        });
    }

    #[test]
    fn bad_readback_drift_or_frozen_wall_never_confirms() {
        run("utc-drift", 0, |p, c, db| {
            for (i, (first, second)) in [
                (T + 251, None),
                (T, Some(T)),
                (T, Some(T + 2251)),
                (T + 250, Some(T + 1750)),
            ]
            .into_iter()
            .enumerate()
            {
                let t = (i as u64 + 1) * 4000;
                let poll = p.poll;
                p.publish("clock.request", &p.request()).unwrap();
                let mut reads = [(t, Some(t)), (t, Some(first))].into_iter();
                assert!(
                    !p.cycle(
                        c,
                        db,
                        None,
                        || Ok(false),
                        || reads.next().unwrap(),
                        |_| Ok(())
                    )
                    .trusted
                );
                if let Some(ms) = second {
                    assert!(!p.observe(c, db, t + 2000, ms).trusted);
                }
                p.result(poll, "failed");
                assert!(p.read("clock.offer").is_some());
                assert_eq!(db.clock_floor_ms(), OLD);
            }
        });
    }

    #[test]
    fn external_correction_wins_before_write() {
        run("utc-other", 0, |p, c, db| {
            p.publish("clock.request", &p.request()).unwrap();
            // External recovery is automatic only inside the retention window.
            assert!(!p.observe(c, db, 2000, OLD + 10000).trusted);
            p.result(1, "invalid");
            assert!(p.read("clock.offer").is_none());
            assert!(p.observe(c, db, 4000, OLD + 12000).trusted);
            assert!(p.read("clock.offer").is_none());
        });
    }

    #[test]
    fn prolonged_outage_requires_confirmed_date_before_expiry() {
        run("utc-long", 0, |p, c, db| {
            for tick in [2000, 4000, 6000] {
                assert!(!p.observe(c, db, tick, T + tick).trusted);
                assert!(p.read("clock.offer").is_some());
                assert_eq!(db.clock_floor_ms(), OLD);
            }
            let poll = p.poll;
            p.publish("clock.request", &p.request()).unwrap();
            let mut reads = [(8000, Some(T + 8000)), (8001, Some(T + 1))].into_iter();
            let first = p.cycle(
                c,
                db,
                None,
                || Ok(false),
                || reads.next().unwrap(),
                |ms| {
                    assert_eq!(ms, T);
                    Ok(())
                },
            );
            assert!(!first.trusted);
            assert_eq!(db.clock_floor_ms(), OLD);
            p.save = |_| true;
            let second = p.observe(c, db, 10000, T + 2000);
            assert_eq!(second.persisted(), Some(T + 2000));
            p.result(poll, "accepted");
        });
    }

    #[test]
    fn rejects_foreign_and_malformed_requests_links_and_stop() {
        run("utc-invalid", 0, |p, c, db| {
            for (key, value) in [
                ("session", json!("foreign")),
                ("version", json!(2)),
                ("poll", json!(99)),
                ("utc_s", json!(OLD / 1000 - 1)),
                ("utc_s", json!(4_102_444_800i64)),
                ("utc_s", json!(i64::MAX)),
                ("extra", json!(true)),
            ] {
                let mut request = p.request();
                request[key] = value;
                p.publish("clock.request", &request).unwrap();
                p.observe(c, db, p.poll * 2000, p.poll * 2000);
                p.result(request["poll"].as_u64().unwrap(), "invalid");
            }
            let req = p.dir.join("clock.request");
            for i in 0..5 {
                p.publish("sample", &p.request()).unwrap();
                let sample = p.dir.join("sample");
                match i {
                    0 => symlink(sample, &req).unwrap(),
                    1 => fs::hard_link(sample, &req).unwrap(),
                    2 => p.publish("clock.request", &json!("x".repeat(256))).unwrap(),
                    3 => {
                        fs::rename(sample, &req).unwrap();
                        fs::set_permissions(
                            &req,
                            std::os::unix::fs::PermissionsExt::from_mode(0o644),
                        )
                        .unwrap();
                    }
                    _ => {
                        fs::rename(sample, &req).unwrap();
                        fs::write(p.dir.join("station.stop"), []).unwrap();
                    }
                }
                let n = p.poll;
                p.observe(c, db, n * 2000, n * 2000);
                p.result(n, "invalid");
            }
            assert!(p.read("clock.offer").is_none());
        });
    }
}
