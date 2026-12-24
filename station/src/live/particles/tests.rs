use super::*;
use crate::simulation::frames::PM;
use air_offsets::profile::pm25::{LEAD_MS, TAIL_MS};

const HANDOFF: Handoff = Handoff {
    watchdog: 2,
    watchdog_start: 3,
    app: 4,
    app_start: 5,
};

const H: Owner = Owner::Development(HANDOFF);

fn scratch(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("pm25-{}-{name}", std::process::id()))
}

#[test]
fn a_restart_between_worker_polls_retries_a_failed_setup_exactly_once() {
    let dirty = scratch("missed-off");
    let latest = Arc::new(Mutex::new(reading(Status::Disabled)));
    let mut failed = None;
    let mut attempts = Vec::new();
    for run in [5, 5, 6, 6] {
        poll_session(Some(run), true, &mut failed, &latest, &dirty, |id| {
            attempts.push(id);
            Err("occupied UART".into())
        })
        .unwrap();
        let fault = *latest.lock().unwrap();
        assert_eq!(fault.status, Status::Abnormal);
        assert_eq!(fault.pm25_run, Some(run));
        assert!(!fault.powered);
    }
    assert_eq!(attempts, [5, 6]);
}

#[test]
fn late_frames_never_enter_a_disabled_or_restarted_cycle() {
    let mut worker = Worker::start(None, false, false, Instant::now()).unwrap();
    let sample = pm25::decode(&PM).unwrap();
    let frame = |run, tick| Stream::new(run).sample(Duration::from_secs(1), tick, Ok(sample));
    *worker.latest.lock().unwrap() = frame(3, 10_000);
    let stamp = |tick| Stamp::confirmed(1_797_336_000_000 + tick);
    for (request, status, tick) in [
        (None, Status::Disabled, 10_500),
        (Some(4), Status::Preparing, 12_500),
    ] {
        let (current, fresh) = worker.for_cycle(tick, stamp(tick), request).unwrap();
        assert_eq!(current.status, status);
        assert_eq!(current.pm25_run, request);
        assert_eq!(
            (current.value, current.raw, current.sampled_ms, fresh),
            (None, None, None, None)
        );
        assert_eq!(current.fresh_value(current.age_ms), None);
    }
    *worker.latest.lock().unwrap() = frame(4, 14_000);
    let (current, fresh) = worker.for_cycle(14_500, stamp(14_500), Some(4)).unwrap();
    assert_eq!(current.pm25_run, Some(4));
    assert_eq!(current.status, Status::Collecting);
    assert_eq!(current.sampled_ms, Some(stamp(14_000).ms));
    assert_eq!(fresh, Some(sample.corrected_ug_m3));
    assert_eq!(serde_json::to_value(current).unwrap()["pm25_run"], 4);

    // A read from run 4 completes after another quick off/on. Keep the
    // quarter's CO2 but only store PM2.5 from the new run.
    crate::supervisor::shutdown::fixture("pm-restart-quarter", |_, dir| {
        use crate::history::{
            archive::{Archive, STEP as QUARTER},
            Window,
        };
        let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        for (tick, run, request, co2) in [
            (QUARTER - 2_000, 4, None, 770.),
            (QUARTER, 4, Some(5), 780.),
            (2 * QUARTER, 5, Some(5), 790.),
        ] {
            *worker.latest.lock().unwrap() = frame(run, tick - 500);
            let (current, fresh) = worker.for_cycle(tick, stamp(tick), request).unwrap();
            assert_eq!(current.pm25_run, request);
            db.accept_with_pm(stamp(tick).ms, [Some(co2), None, None, None], fresh)
                .unwrap();
        }
        let day = db.history(stamp(2 * QUARTER).ms, Window::Day).unwrap();
        assert!(day["sensors"]["pm25"][94].is_null());
        assert_eq!(day["sensors"]["co2"][94], 780.);
        assert_eq!(
            day["sensors"]["pm25"][95].as_f64(),
            Some(f64::from(sample.corrected_ug_m3))
        );
        assert_eq!(day["sensors"]["co2"][95], 790.);
    });
}

#[test]
fn invalid_calibration_blocks_pm_until_disabled_and_reenabled() {
    let dir = scratch("calibration");
    fs::create_dir(&dir).unwrap();
    let config = dir.join("pm25_calibrate");
    let dirty = dir.join(DIRTY);
    assert_eq!(calibration(&config).unwrap(), pm25::Calibration::default());
    fs::create_dir(&config).unwrap();
    assert!(calibration(&config).is_err());
    fs::remove_dir(&config).unwrap();
    fs::write(&config, "2.5\n").unwrap();

    let latest = Arc::new(Mutex::new(reading(Status::Disabled)));
    let mut failed = None;
    let mut powered = Vec::new();
    {
        let mut poll = |enabled: bool| {
            poll_session(
                enabled.then_some(0),
                true,
                &mut failed,
                &latest,
                &dirty,
                |run| {
                    let factor = calibration(&config)?;
                    with_power(
                        &dirty,
                        H,
                        |on| {
                            powered.push(on);
                            Ok(())
                        },
                        || true,
                        || {
                            let sample = factor.decode(&PM).map_err(uart::Error::Particle);
                            *latest.lock().unwrap() =
                                Stream::new(run).sample(Duration::from_secs(1), 1000, sample);
                            Ok(())
                        },
                    )
                },
            )
            .unwrap();
            *latest.lock().unwrap()
        };
        let fault = poll(true);
        assert_eq!(fault.status, Status::Abnormal);
        assert_eq!(fault.error, Some("pm25_unavailable"));
        assert!(!fault.powered);
        assert_eq!(
            (fault.raw, fault.value, fault.sampled_ms),
            (None, None, None)
        );
        assert!(!dirty.exists());

        fs::write(&config, "2\n").unwrap();
        assert_eq!(poll(true).status, Status::Abnormal);
        assert_eq!(poll(false).status, Status::Disabled);
        let recovered = poll(true);
        assert_eq!(recovered.status, Status::Collecting);
        assert_eq!(recovered.error, None);
        assert_eq!(recovered.raw, Some(6.0));
        assert!((recovered.value.unwrap() - 16.9752).abs() < 0.0001);
    }
    assert_eq!(powered, [false, true, false]);
    assert!(!dirty.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn appliance_recovery_requires_private_current_session_and_matching_ticket() {
    use std::os::unix::fs::{symlink, DirBuilderExt, PermissionsExt};
    let base = scratch("owner");
    let dir = base.join("air-station.D0r2k9");
    let active = base.join("session");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .unwrap();
    let uid = fs::metadata(&dir).unwrap().uid();
    fs::write(&active, format!("{}\n", dir.display())).unwrap();
    let check = || session_inode(&dir, &active, uid);
    assert!(check().is_err());
    let marker = dir.join(ARMED);
    symlink(&active, &marker).unwrap();
    assert!(check().is_err());
    fs::remove_file(&marker).unwrap();
    File::create(&marker).unwrap();
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
    let ino = check().unwrap();
    let pm = Owner::Appliance(ino, Co2::S8);
    let path = dir.join(DIRTY);
    arm(&path, pm).unwrap();
    assert!(ticket(&path, H, Duration::ZERO).is_err());
    assert!(ticket(&path, Owner::Appliance(ino + 1, Co2::S8), Duration::ZERO).is_err());
    let early = Owner::Appliance(ino, Co2::Scd30);
    assert!(ticket(&path, early, Duration::ZERO).is_err());
    ticket(&path, pm, Duration::ZERO).unwrap();
    fs::remove_file(&path).unwrap();
    arm(&path, early).unwrap();
    assert!(ticket(&path, pm, Duration::ZERO).is_err());
    ticket(&path, early, Duration::ZERO).unwrap();
    fs::remove_file(&path).unwrap();
    let mut actions = vec![];
    with_power(
        &path,
        pm,
        |on| {
            let _lock = ticket(&path, pm, Duration::ZERO)?;
            actions.push(on);
            Ok(())
        },
        || true,
        || Ok(()),
    )
    .unwrap();
    assert_eq!(actions, [false, true, false]);
    assert!(!path.exists());
    fs::write(&active, "/tmp/air-station.other1\n").unwrap();
    assert!(check().is_err());
    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn only_explicit_profile_enables_pm() {
    assert_eq!(requested(None), None);
    for json in [
        "{",
        "{}",
        r#"{"version":1,"pm25_enabled":"true"}"#,
        r#"{"version":1,"pm25_enabled":false}"#,
        r#"{"version":2,"pm25_enabled":true}"#,
        r#"{"version":1,"pm25_enabled":false,"pm25_enabled":true}"#,
    ] {
        assert_eq!(requested(Some(json.as_bytes())), None);
    }
    assert_eq!(
        requested(Some(br#"{"version":1,"manual":640,"pm25_enabled":true}"#)),
        Some(0)
    );
    assert_eq!(
        requested(Some(br#"{"version":1,"pm25_enabled":true,"pm25_run":3}"#)),
        Some(3)
    );
    assert_eq!(
        requested(Some(br#"{"version":1,"pm25_enabled":true,"pm25_run":-1}"#)),
        None
    );
    for (h, dev) in [(None, false), (None, true), (Some(HANDOFF), false)] {
        let w = Worker::start(h, dev, false, Instant::now()).unwrap();
        assert!(w.handle.is_none());
        assert_eq!(w.snapshot(1000).unwrap().status, Status::Disabled);
    }
}

#[test]
fn off_on_off_and_partial_failures_keep_a_recoverable_ticket() {
    for failure in 0..=4 {
        let path = scratch("power");
        let mut steps = Vec::new();
        let result = with_power(
            &path,
            H,
            |on| {
                let _lock = ticket(&path, H, Duration::ZERO)?;
                steps.push(on);
                if steps.len() == failure {
                    return Err("failed operation".into());
                }
                Ok(())
            },
            || true,
            || {
                if failure == 4 {
                    Err("read error".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result.is_err(), failure != 0);
        if failure == 1 {
            assert_eq!(steps, [false, false]);
        } else {
            assert_eq!(steps, [false, true, false]);
        }
        assert_eq!(path.exists(), failure == 3);
        if failure == 3 {
            ticket(&path, H, Duration::ZERO).unwrap();
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn cancelled_power_up_skips_uart_and_pins() {
    let path = scratch("cancel");
    with_power(
        &path,
        H,
        |on| {
            assert!(!on);
            Ok(())
        },
        || false,
        || panic!("cancelled"),
    )
    .unwrap();
    assert!(!path.exists());
}

#[test]
fn recovery_never_races_a_helper_or_reuses_another_handoff() {
    let path = scratch("ticket");
    arm(&path, H).unwrap();
    assert!(arm(&path, H).is_err());
    let other = Owner::Development(Handoff {
        app_start: 6,
        ..HANDOFF
    });
    assert!(ticket(&path, other, Duration::ZERO).is_err());
    let inherited = ticket(&path, H, Duration::ZERO)
        .unwrap()
        .try_clone()
        .unwrap();
    assert!(ticket(&path, H, Duration::ZERO).is_err());
    drop(inherited);
    ticket(&path, H, Duration::ZERO).unwrap();
    fs::remove_file(path).unwrap();
}

#[test]
fn errors_do_not_extend_freshness_or_duplicate_history() {
    let mut w = Worker::start(None, false, false, Instant::now()).unwrap();
    let mut s = Stream::new(0);
    let bad = || Err(uart::Error::Particle(pm25::Error::Checksum));
    let t = Duration::from_secs;
    assert_eq!(s.sample(t(29), 29_000, bad()).status, Status::Preparing);
    assert_eq!(s.sample(t(30), 30_000, bad()).status, Status::Abnormal);
    let sample = pm25::decode(&PM).unwrap();
    let r = s.sample(t(31), 31_000, Ok(sample));
    assert_eq!(r.raw, Some(sample.raw_ug_m3));
    *w.latest.lock().unwrap() = r;
    let (first, value) = w
        .for_cycle(31_000, Stamp::confirmed(51_000), Some(0))
        .unwrap();
    assert_eq!(value, Some(sample.corrected_ug_m3));
    assert_eq!(first.sampled_ms, Some(51_000));
    let r = s.sample(t(32), 32_000, bad());
    assert_eq!(r.error, Some("checksum"));
    assert_eq!(r.sampled_ms, Some(31_000));
    *w.latest.lock().unwrap() = r;
    let (same, value) = w
        .for_cycle(32_000, Stamp::confirmed(52_002), Some(0))
        .unwrap();
    assert!(value.is_none());
    assert_eq!(same.sampled_ms, first.sampled_ms);
    assert_eq!(w.snapshot(30_999).unwrap().value, None);
    assert_eq!(w.snapshot(36_999).unwrap().age_ms, Some(5999));
    let stale = w.snapshot(37_000).unwrap();
    assert_eq!(
        (stale.status, stale.value, stale.raw),
        (Status::Stale, None, None)
    );
    for n in 33..=37 {
        s.sample(t(n), n * 1000, bad());
    }
    assert_eq!(s.current.status, Status::Abnormal);
    assert_eq!(
        s.sample(t(38), 38_000, Ok(sample)).status,
        Status::Collecting
    );
    *w.latest.lock().unwrap() = s.current;
    let invalid = Stamp {
        ms: 58_000,
        trusted: false,
    };
    for (tick, stamp) in [(38_000, invalid), (39_000, Stamp::confirmed(59_000))] {
        let (undated, fresh) = w.for_cycle(tick, stamp, Some(0)).unwrap();
        assert!(undated.sampled_ms.is_none() && fresh.is_none());
        assert_eq!(undated.value, Some(sample.corrected_ug_m3));
    }
    *w.latest.lock().unwrap() = s.sample(t(40), 40_000, Ok(sample));
    let (_, fresh) = w
        .for_cycle(40_000, Stamp::confirmed(60_000), Some(0))
        .unwrap();
    assert_eq!(fresh, Some(sample.corrected_ug_m3));
}

#[test]
fn new_frames_require_increasing_utc_even_after_an_undated_frame() {
    let mut w = Worker::start(None, false, false, Instant::now()).unwrap();
    let mut s = Stream::new(0);
    let sample = pm25::decode(&PM).unwrap();
    let mut frame = |ms| s.sample(Duration::from_millis(ms), ms, Ok(sample));
    *w.latest.lock().unwrap() = frame(31_000);
    let (first, _) = w
        .for_cycle(31_000, Stamp::confirmed(51_000), Some(0))
        .unwrap();
    assert_eq!(first.sampled_ms, Some(51_000));

    // The station progresses, but the two new frames would be dated
    // 50_100 and 51_000. A later poll must not re-date the second frame.
    for (sampled, tick, utc) in [(32_000, 33_000, 51_100), (34_000, 35_000, 52_000)] {
        *w.latest.lock().unwrap() = frame(sampled);
        let (r, fresh) = w.for_cycle(tick, Stamp::confirmed(utc), Some(0)).unwrap();
        assert_eq!((r.sampled_ms, fresh), (None, None));
        assert_eq!(r.value, Some(sample.corrected_ug_m3));
        assert_eq!(r.age_ms, Some(1_000));
    }
    let (same, fresh) = w
        .for_cycle(37_000, Stamp::confirmed(57_000), Some(0))
        .unwrap();
    assert_eq!((same.sampled_ms, fresh), (None, None));
    *w.latest.lock().unwrap() = frame(38_000);
    let (next, fresh) = w
        .for_cycle(39_000, Stamp::confirmed(59_000), Some(0))
        .unwrap();
    assert_eq!(next.sampled_ms, Some(58_000));
    assert_eq!(fresh, Some(sample.corrected_ug_m3));
}

#[test]
fn recovery_waits_for_a_frame_after_the_first_trusted_poll() {
    let mut w = Worker::start(None, false, false, Instant::now()).unwrap();
    let mut s = Stream::new(0);
    let sample = pm25::decode(&PM).unwrap();
    let mut frame = |ms| s.sample(Duration::from_millis(ms), ms, Ok(sample));
    *w.latest.lock().unwrap() = frame(31_000);
    w.for_cycle(31_000, Stamp::confirmed(51_000), Some(0))
        .unwrap();
    let bad = Stamp {
        ms: 53_000,
        trusted: false,
    };
    let (held, fresh) = w.for_cycle(33_000, bad, Some(0)).unwrap();
    assert_eq!((held.sampled_ms, fresh), (None, None));

    // This frame first becomes visible when UTC returns. It belongs
    // to the gap even if the UART and recovery have the same tick.
    for (sampled, tick) in [(34_000, 35_000), (35_000, 37_000)] {
        *w.latest.lock().unwrap() = frame(sampled);
        let (r, fresh) = w
            .for_cycle(tick, Stamp::confirmed(tick + 20_000), Some(0))
            .unwrap();
        assert_eq!((r.sampled_ms, fresh), (None, None));
        assert_eq!(r.status, Status::Collecting);
        assert_eq!(r.value, Some(sample.corrected_ug_m3));
        assert_eq!(r.age_ms, Some(tick - sampled));
    }
    *w.latest.lock().unwrap() = frame(38_000);
    let (r, fresh) = w
        .for_cycle(39_000, Stamp::confirmed(59_000), Some(0))
        .unwrap();
    assert_eq!(r.sampled_ms, Some(58_000));
    assert_eq!(fresh, Some(sample.corrected_ug_m3));
}

#[test]
fn read_only_uart_releases_the_port_for_the_next_session() {
    use rustix::pty::{self, OpenptFlags};
    let master = pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    pty::grantpt(&master).unwrap();
    pty::unlockpt(&master).unwrap();
    let name = pty::ptsname(&master, Vec::new()).unwrap();
    let mut writer = File::from(master);
    for run in 1..=2 {
        let slave = open(
            name.as_c_str(),
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY,
            Mode::empty(),
        )
        .unwrap();
        let mut reader = uart::Particles::new(slave.into()).unwrap();
        let mut stream = Stream::new(run);
        let start = Instant::now();
        writer.write_all(&PM).unwrap();
        if run == 1 {
            assert!(stream
                .read_current(&mut reader, start, start, || false)
                .is_none());
            assert_eq!(stream.current.polls, 0);
            assert_eq!(stream.current.status, Status::Preparing);
        } else {
            let reading = stream
                .read_current(&mut reader, start, start, || true)
                .unwrap();
            assert_eq!(reading.pm25_run, Some(run));
            assert_eq!(reading.polls, 1);
            assert_eq!(
                reading.value,
                Some(pm25::decode(&PM).unwrap().corrected_ug_m3)
            );
        }
    }
}

#[test]
fn stop_interrupts_an_idle_reader() {
    let mut worker = Worker::start(None, false, false, Instant::now()).unwrap();
    let (tx, rx) = mpsc::channel();
    worker.stop = Some(tx);
    worker.handle = Some(thread::spawn(move || {
        rx.recv_timeout(Duration::from_secs(10)) == Err(mpsc::RecvTimeoutError::Disconnected)
    }));
    worker.stop().unwrap();
}

fn night(mode: &str) -> Request {
    let json = format!(
        r#"{{"version":1,"pm25_enabled":true,"pm25_run":2,"pm25_night":"{mode}",
        "from":1380,"to":420,"clock":{{"automatic":true,"h24":true,"zone":42,"offset_min":180}}}}"#
    );
    request(Some(json.as_bytes())).unwrap()
}

/// UTC milliseconds of a local time in the +03:00 zone of `night`.
fn local(hour: u64, minute: u64, second: u64) -> u64 {
    let day = 20_000 * 86_400_000;
    day + ((hour + 24 - 3) % 24 * 3600 + minute * 60 + second) * 1000
}

#[test]
fn night_schedule_follows_the_screen_window_in_local_time() {
    let paused = night("paused");
    assert_eq!(paused.run, 2);
    assert!(paused.active(Some(local(22, 59, 59))));
    assert!(!paused.active(Some(local(23, 0, 0))));
    assert!(!paused.active(Some(local(3, 14, 0))));
    assert!(!paused.active(Some(local(6, 59, 59))));
    assert!(paused.active(Some(local(7, 0, 0))));
    // No trusted date: the window cannot be placed.
    assert!(paused.active(None));
    for t in [local(1, 0, 0), local(12, 0, 0)] {
        assert!(night("continuous").active(Some(t)));
        assert!(night("hourly").active(Some(t)), "unknown names run");
    }
    // An empty window, as the panel's at_night.
    let json = br#"{"version":1,"pm25_enabled":true,"pm25_night":"paused","from":600,"to":600}"#;
    assert!(request(Some(json)).unwrap().active(Some(local(13, 0, 0))));
    let json = br#"{"version":1,"pm25_enabled":false,"pm25_night":"paused"}"#;
    assert_eq!(request(Some(json)), None);
}

#[test]
fn own_night_window_replaces_the_screen_window() {
    let own = |on: bool| {
        let json = format!(
            r#"{{"version":1,"pm25_enabled":true,"pm25_night":"paused","from":1380,"to":420,
            "pm25_own_night":{on},"pm25_from":60,"pm25_to":300,"clock":{{"offset_min":180}}}}"#
        );
        request(Some(json.as_bytes())).unwrap()
    };
    let (screen, pm) = (own(false), own(true));
    assert!(!screen.active(Some(local(23, 30, 0))));
    assert!(pm.active(Some(local(23, 30, 0))));
    assert!(!pm.active(Some(local(1, 0, 0))));
    assert!(!pm.active(Some(local(4, 59, 59))));
    assert!(pm.active(Some(local(5, 0, 0))));
}

#[test]
fn quarterly_runs_surround_each_history_boundary() {
    let q = night("quarterly");
    let s = |m, s| q.active(Some(local(2, m, s)));
    assert!(!s(0, 15));
    assert!(!s(13, 44));
    assert!(s(13, 45), "{LEAD_MS} ms before the boundary");
    assert!(s(15, 0));
    assert!(s(15, 14));
    assert!(!s(15, 15), "{TAIL_MS} ms after it");
    assert!(s(59, 0));
    // Outside the window the sensor runs all the time.
    assert!(q.active(Some(local(12, 5, 0))));
    let runs = (0..900)
        .filter(|&s| q.active(Some(local(3, 0, 0) + s * 1000)))
        .count();
    assert_eq!(runs as u64 * 1000, LEAD_MS + TAIL_MS);
}

#[test]
fn longer_intervals_run_on_local_half_hours_and_hours() {
    let at = |minutes: u16, offset: i16| {
        let json = format!(
            r#"{{"version":1,"pm25_enabled":true,"pm25_night":"quarterly","pm25_night_minutes":{minutes},
            "from":0,"to":1439,"clock":{{"offset_min":{offset}}}}}"#
        );
        request(Some(json.as_bytes())).unwrap()
    };
    let day = 20_000 * 86_400_000;
    let utc = |h: u64, m: u64, s: u64| day + (h * 3600 + m * 60 + s) * 1000;
    let hourly = at(60, 330);
    // 03:00 local in +05:30 is 21:30 UTC the day before.
    assert!(hourly.active(Some(utc(21, 30, 0) - 86_400_000)));
    assert!(!hourly.active(Some(utc(21, 45, 0) - 86_400_000)));
    assert!(!hourly.active(Some(utc(22, 0, 0) - 86_400_000)));
    let half = at(30, 0);
    assert!(half.active(Some(utc(2, 30, 0))));
    assert!(!half.active(Some(utc(2, 45, 0))));
    for bad in [0, 20, 45, 90] {
        let q = at(bad, 0);
        assert!(q.active(Some(utc(2, 45, 0))), "{bad} reads as 15");
    }
    let count = |r: Request| {
        (0..3600)
            .filter(|&s| r.active(Some(utc(2, 0, 0) + s * 1000)))
            .count() as u64
    };
    assert_eq!(count(at(60, 0)) * 1000, LEAD_MS + TAIL_MS);
    assert_eq!(count(at(30, 0)) * 1000, 2 * (LEAD_MS + TAIL_MS));
}

#[test]
fn a_paused_schedule_never_powers_or_clears_a_failure() {
    let dirty = scratch("paused");
    let latest = Arc::new(Mutex::new(reading(Status::Disabled)));
    let mut failed = None;
    let mut attempts = Vec::new();
    let mut poll = |active, failed: &mut Option<u64>| {
        poll_session(Some(4), active, failed, &latest, &dirty, |run| {
            attempts.push(run);
            Err("occupied UART".into())
        })
        .unwrap();
        *latest.lock().unwrap()
    };
    let r = poll(false, &mut failed);
    assert_eq!(
        (r.status, r.pm25_run, r.pm25_paused, r.powered),
        (Status::Disabled, Some(4), true, false)
    );
    assert_eq!(for_request(r, Some(4)), r);
    let r = poll(true, &mut failed);
    assert_eq!(
        (r.status, r.error),
        (Status::Abnormal, Some("pm25_unavailable"))
    );
    // A night pause and the next morning keep the latched fault.
    let r = poll(false, &mut failed);
    assert_eq!(r.status, Status::Abnormal);
    let r = poll(true, &mut failed);
    assert_eq!(r.status, Status::Abnormal);
    drop(poll);
    assert_eq!(attempts, [4]);
}

#[test]
fn legacy_pin_requires_the_matching_device_tree_and_free_uart_pins() {
    crate::supervisor::shutdown::fixture("pm-wiring", |_, dt| {
        let node = |name: &str, data: &[u8]| {
            let path = dt.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        };
        let cells = |name: &str, data: &[u32]| {
            node(
                name,
                &data
                    .iter()
                    .flat_map(|x| x.to_be_bytes())
                    .collect::<Vec<_>>(),
            );
        };
        node("compatible", b"rockchip,rk3128\0");
        node("rksdmmc@10214000/status", b"disabled\0");
        cells("pm25/rockchip,serial-id", &[2]);
        cells("pm25/pinctrl-0", &[0x5a, 0xc7, 0xc8]);
        cells("pinctrl@20008000/gpio1_uart2/uart2-xfer/phandle", &[0x5a]);
        cells(
            "pinctrl@20008000/gpio1_uart2/uart2-xfer/rockchip,pins",
            &[0x1c32, 0x1c22],
        );
        cells("pwm-sensor/pm25_rst_power_gpio", &[0x78, 0x14, 0]);
        cells("pwm-sensor/pm25_tx_power_gpio", &[0x78, 0x12, 0]);
        cells("pwm-sensor/pm25_rx_power_gpio", &[0x78, 0x13, 0]);
        cells("pwm-pm25/PM25_power_gpio", &[0x7b, 0x11, 1]);
        assert!(board(dt, Co2::S8).is_ok());
        assert!(board(dt, Co2::Scd30).is_err());
        let pin = "pwm-sensor/sensor_power_gpio";
        for wrong in [[0x78, 0x14, 0], [0x7b, 0x15, 0], [0x78, 0x15, 1]] {
            cells(pin, &wrong);
            assert!(board(dt, Co2::Scd30).is_err());
        }
        cells(pin, &[0x78, 0x15, 0]);
        assert!(board(dt, Co2::Scd30).is_ok());
        node("rksdmmc@10214000/status", b"okay\0");
        for kind in [Co2::S8, Co2::Scd30] {
            assert!(board(dt, kind).is_err());
        }
    });
}

#[test]
fn normal_stop_and_recovery_follow_the_factory_pin_order() {
    use Step::{Mux, Write};
    let common = [Write(POWER), Write(RESET), Mux];
    for on in [true, false] {
        assert_eq!(sequence(Co2::S8, on), common);
    }
    let enable = [Write(SENSOR), Write(POWER), Write(RESET), Mux];
    let disable = [Write(POWER), Write(RESET), Mux, Write(SENSOR)];
    assert_eq!(sequence(Co2::Scd30, true), enable);
    assert_eq!(sequence(Co2::Scd30, false), disable);
    crate::supervisor::shutdown::fixture("pm-legacy", |_, dir| {
        let path = dir.join(DIRTY);
        let owner = Owner::Appliance(123, Co2::Scd30);
        // A failure anywhere in the on sequence still runs a full off.
        for fail in 0..=enable.len() {
            let mut events = Vec::new();
            let result = with_power(
                &path,
                owner,
                |on| {
                    let _lock = ticket(&path, owner, Duration::ZERO)?;
                    for (i, &step) in sequence(owner.kind(), on).iter().enumerate() {
                        if on && i == fail {
                            return Err("interrupted enable".into());
                        }
                        events.push((on, step));
                    }
                    Ok(())
                },
                || true,
                || Ok(()),
            );
            assert_eq!(result.is_ok(), fail == enable.len());
            let off = disable.map(|op| (false, op));
            assert_eq!(
                events,
                [
                    &off[..],
                    &enable[..fail]
                        .iter()
                        .map(|&op| (true, op))
                        .collect::<Vec<_>>(),
                    &off
                ]
                .concat()
            );
            assert!(!path.exists());
        }
    });
}

/// The device stream and the simulated channel share the monitor. Switching
/// PM2.5 off forgets the sample, and a late frame cannot bring it back.
#[test]
fn simulated_pm25_follows_the_device_stream_through_faults_and_a_switch() {
    use crate::simulation::{Channel, Sample};
    let good = pm25::decode(&PM).unwrap();
    let recorded = || Sample {
        raw: good.raw_ug_m3,
        value: good.corrected_ug_m3,
    };
    let mut stream = Stream::new(1);
    // The device allows 6 s for a 1 s stream. Use the same limit here.
    let mut simulated = Channel::new(air_sensors::Sensor::Pm25, 2000, 0);
    let mut last = reading(Status::Preparing);
    for second in 1..=20 {
        let at = second * 1000;
        let ok = matches!(second, 3..=5 | 18..);
        let result = if ok {
            Ok(good)
        } else {
            Err(uart::Error::Particle(pm25::Error::Checksum))
        };
        last = stream.sample(Duration::from_millis(at), at, result);
        simulated.record(at, if ok { Ok(recorded()) } else { Err("checksum") });
        let r = simulated.reading(at, at);
        assert_eq!(
            (last.status, last.value, last.raw, last.sampled_ms),
            (r.status, r.value, r.raw, r.sampled_ms),
            "{second} s"
        );
        assert_eq!(
            (last.unit, last.polls, last.failures, last.error),
            (r.unit, r.polls, r.failures, r.error)
        );
    }
    let off = for_request(last, None);
    simulated.disable();
    simulated.record(21_000, Ok(recorded()));
    let r = simulated.reading(21_000, 21_000);
    for r in [off, r] {
        assert_eq!((r.status, r.powered), (Status::Disabled, false));
        assert_eq!((r.value, r.raw, r.sampled_ms), (None, None, None));
    }
}

#[test]
fn a_clock_set_back_dates_the_next_frame_again() {
    let mut w = Worker::start(None, false, false, Instant::now()).unwrap();
    let mut s = Stream::new(0);
    let sample = pm25::decode(&PM).unwrap();
    let mut dated = |second: u64, at: u64| {
        let ms = second * 1000;
        *w.latest.lock().unwrap() = s.sample(Duration::from_secs(second), ms, Ok(sample));
        let stamp = Stamp::confirmed(at);
        w.for_cycle(ms + 500, stamp, Some(0)).unwrap().0.sampled_ms
    };
    assert_eq!(dated(31, 10_000_500), Some(10_000_000));
    // The frame came before the correction, its date is unknown.
    assert_eq!(dated(33, 5_002_500), None);
    assert_eq!(dated(35, 5_004_500), Some(5_004_000));
}
