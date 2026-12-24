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
        assert_eq!(p.sync_report().rtc_saved, Some(false));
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

/// A running clock that is wrong by `offset`, and the network that knows it.
struct Wrong<'a, 'b> {
    p: Recovery<'a>,
    c: Clock,
    db: &'b mut Archive,
    /// What Linux says beyond the tick.
    wall: u64,
}

impl Wrong<'_, '_> {
    /// One cycle, with a pair of replies when `network` names a time.
    fn cycle(&mut self, tick: u64, network: Option<u64>) -> Stamp {
        let set = std::cell::Cell::new(self.wall);
        let stamp = self.p.cycle(
            &mut self.c,
            self.db,
            network.map(|ms| Anchor { tick, ms }),
            || Ok(false),
            || (tick, Some(set.get() + tick)),
            |ms| {
                set.set(ms - tick);
                Ok(())
            },
        );
        self.wall = set.get();
        stamp
    }
}

impl Wrong<'_, '_> {
    /// A cycle that also goes to the archive. Returns its trusted time.
    fn store(&mut self, tick: u64, network: Option<u64>) -> u64 {
        let ms = self.cycle(tick, network).persisted().unwrap();
        if self.db.is_behind(ms) {
            self.db.set_back(ms);
            self.db.checkpoint().unwrap();
        } else {
            self.db.accept(ms, [Some(700.), None, None, None]).unwrap();
        }
        ms
    }
}

fn wrong(name: &str, test: impl FnOnce(&mut Wrong)) {
    run(name, 0, |p, _, db| {
        let c = Clock::new(T);
        db.accept(T, [Some(630.), None, None, None]).unwrap();
        let mut p = Recovery::new(p.dir, p.uid, p.ticket.clone(), &c, db).unwrap();
        p.client.finish(Status::Checking);
        p.save = |_| true;
        let wall = T;
        test(&mut Wrong { p, c, db, wall });
    });
}

#[test]
fn a_slow_clock_is_corrected_once_two_pairs_agree() {
    // The owner chose a minute, so the seconds are missing.
    const LATE: u64 = 50_000;
    wrong("utc-late", |w| {
        assert!(w.cycle(2000, Some(T + 2000 + LATE)).trusted);
        assert_eq!(w.p.sync_status(), "conflict");
        assert_eq!(w.wall, T);
        // Another time is no confirmation, it has to be confirmed itself.
        assert!(w.cycle(60_000, Some(T + 60_000 + 3 * LATE)).trusted);
        assert_eq!(w.wall, T);
        assert!(w.cycle(120_000, Some(T + 120_000 + LATE)).trusted);
        assert_eq!(w.wall, T);
        assert!(w.cycle(180_000, Some(T + 180_300 + LATE)).trusted);
        assert_eq!(w.wall, T + 300 + LATE);
        // Read back in the next cycle, without a gap in the history.
        let next = w.cycle(182_000, None);
        assert_eq!(next.persisted(), Some(T + 182_300 + LATE));
        assert_eq!(w.p.sync_status(), "synced");
        assert!(w.cycle(184_000, None).trusted);
        assert_eq!(w.p.sync_status(), "synced");
    });
}

#[test]
fn a_clock_is_never_moved_by_more_than_a_day() {
    const DAY: u64 = 86_400_000;
    for (name, time) in [("utc-day", T + DAY + 1000), ("utc-behind", T - DAY - 1000)] {
        wrong(name, |w| {
            for tick in [2000, 40_000, 80_000] {
                assert!(w.cycle(tick, Some(time + tick)).trusted);
                assert_eq!(w.p.sync_status(), "conflict");
                assert_eq!(w.wall, T);
            }
        });
    }
}

#[test]
fn a_fast_clock_is_right_at_once_and_history_goes_on_after_its_last_sample() {
    // Less and much more than the age of the last quarter.
    for early in [50_000, 3 * 3_600_000] {
        wrong("utc-early", |w| {
            for tick in [60_000, 120_000] {
                w.store(tick, Some(T + tick - early));
            }
            assert_eq!(w.wall, T - early);
            let resumed = 120_000 + early;
            let step = early / 25;
            for tick in (122_000..resumed + 2 * step).step_by(step as usize) {
                assert_eq!(w.store(tick, None), T + tick - early);
                assert_eq!(w.db.is_behind(T + tick - early), tick < resumed);
                assert!(w.db.clock_valid(T + tick - early));
            }
            // What the fast clock dated is still there.
            w.db.checkpoint().unwrap();
            let kept = "SELECT count(*) FROM readings WHERE observed_ms=?";
            let count = |at: u64| {
                let row = w.db.connection().query_row(kept, [at], |r| r.get(0));
                row.unwrap_or(0)
            };
            assert_eq!(count(T), 1);
            assert_eq!(w.db.get("clock_floor").unwrap(), None);
        });
    }
}

#[test]
fn a_restart_while_history_waits_knows_the_clock() {
    const EARLY: u64 = 3 * 3_600_000;
    wrong("utc-restart", |w| {
        for tick in [60_000, 120_000, 122_000] {
            w.store(tick, (tick < 122_000).then_some(T + tick - EARLY));
        }
        let now = T + 200_000 - EARLY;
        let db = Archive::open(&w.p.dir.join("history.sqlite3")).unwrap();
        let mode = Boot::Appliance { rtc_failed: false };
        let boots = |ms| Clock::start(&db, Some(ms), &mode).unwrap().trusted;
        assert!(db.is_behind(now) && boots(now));
        // A clock that lost its time is still told apart.
        assert!(!boots(T - EARLY));
    });
}

#[test]
fn a_start_with_a_clock_behind_the_archive_needs_two_pairs() {
    // An earlier start had a fast clock, and this one has none.
    const EARLY: u64 = 3 * 3_600_000;
    run("utc-cold-early", 0, |p, c, db| {
        p.client.finish(Status::Checking);
        p.save = |_| true;
        let set = std::cell::Cell::new(0);
        let mut cycle = |tick, network: Option<u64>| {
            p.cycle(
                c,
                db,
                network.map(|ms| Anchor { tick, ms }),
                || Ok(false),
                || (tick, Some(set.get() + tick)),
                |ms| {
                    set.set(ms - tick);
                    Ok(())
                },
            )
        };
        let time = OLD - EARLY;
        cycle(2000, Some(time + 2000));
        cycle(40_000, Some(time - 60_000));
        assert_eq!(set.get(), 0);
        cycle(80_000, Some(time - 20_000));
        assert_eq!(set.get(), time - 100_000);
        let next = cycle(82_000, None);
        assert_eq!(next.persisted(), Some(time - 18_000));
        assert!(db.is_behind(next.ms));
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
                    fs::set_permissions(&req, std::os::unix::fs::PermissionsExt::from_mode(0o644))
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
