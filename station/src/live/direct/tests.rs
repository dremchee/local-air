use super::publisher::{publish_cycle, Cycled};
use super::session::{finish_station, pipe_closed, Appliance};
use super::*;
use crate::live::clock::Boot;
use std::{fs, os::unix::fs::symlink, path::PathBuf};

fn appliance_proc(dir: &Path) -> PathBuf {
    let root = dir.join("proc");
    fs::create_dir_all(root.join("self")).unwrap();
    fs::create_dir(root.join("42")).unwrap();
    fs::write(root.join("self/status"), "Name:\tair-service\nPPid:\t42\n").unwrap();
    fs::write(root.join("42/cmdline"), b"air-service\0--appliance\0").unwrap();
    symlink(device_paths::STATION, root.join("42/exe")).unwrap();
    root
}

#[test]
fn appliance_tracks_the_original_parent() {
    crate::supervisor::shutdown::fixture("appliance-parent", |_, dir| {
        let root = appliance_proc(dir);
        let appliance = Appliance::new(dir.into(), &root).unwrap();
        assert!(!appliance.stopped(&root).unwrap());

        fs::write(root.join("42/cmdline"), b"air-service\0--supervise\0").unwrap();
        assert!(Appliance::new(dir.into(), &root).is_err());
        fs::write(root.join("42/cmdline"), b"air-service\0--appliance\0").unwrap();
        fs::remove_file(root.join("42/exe")).unwrap();
        symlink("/tmp/air-service", root.join("42/exe")).unwrap();
        assert!(Appliance::new(dir.into(), &root).is_err());

        fs::write(root.join("self/status"), "PPid:\t1\n").unwrap();
        assert!(appliance.stopped(&root).unwrap());
        assert!(Appliance::new(dir.into(), &root)
            .unwrap()
            .stopped(&root)
            .unwrap());
    });
}

#[test]
fn appliance_stop_checkpoints_without_acknowledging_shutdown() {
    for (name, marker) in [("appliance-stop", true), ("appliance-orphan", false)] {
        crate::supervisor::shutdown::fixture(name, |session, dir| {
            let root = appliance_proc(dir);
            let appliance = Appliance::new(dir.into(), &root).unwrap();
            let path = dir.join("history.sqlite3");
            let mut archive = Archive::open(&path).unwrap();
            archive
                .accept(1_797_336_001_234, [Some(630.), None, None, None])
                .unwrap();
            session.arm().unwrap();
            if marker {
                fs::write(dir.join("station.stop"), "").unwrap();
            } else {
                fs::write(root.join("self/status"), "PPid:\t1\n").unwrap();
            }
            assert!(appliance.stopped(&root).unwrap());
            finish_station(archive, None, true).unwrap();
            assert!(!dir.join("shutdown.done").exists());
            assert!(!dir.join("shutdown.ready").exists());
            let saved = Archive::read_only(&path).unwrap();
            assert_eq!(
                number(
                    saved.connection(),
                    "SELECT count(*) FROM readings WHERE co2=630"
                ),
                1
            );
            assert!(saved.get("heat").unwrap().is_none());
        });
    }
}

#[test]
fn closed_heartbeat_requests_a_checkpoint_only_in_appliance_mode() {
    assert!(pipe_closed(Err(io::ErrorKind::BrokenPipe.into()), true).unwrap());
    assert!(pipe_closed(Err(io::ErrorKind::BrokenPipe.into()), false).is_err());
    assert!(pipe_closed(Err(io::ErrorKind::PermissionDenied.into()), true).is_err());
    assert!(!pipe_closed(Ok(()), true).unwrap());
}

fn cycle(at: u64) -> Cycle {
    Cycle {
        at,
        climate: Ok((
            trh::decode("25111,29458").unwrap(),
            trh::DeviceState {
                wifi: true,
                screen_on: true,
                brightness: 100,
                cpu_load: 0,
                charging: true,
                current_ma: 4100,
            },
        )),
        voc: tvoc::Correction::default().decode("tvoc 518\n"),
        co2: Ok(s8::Reading {
            raw_ppm: 849,
            ppm: 849.0,
        }),
    }
}

fn fixture(name: &str, test: impl FnOnce(&mut Connection, &mut Recorder)) {
    let path = std::env::temp_dir().join(format!("direct-{}-{name}.sqlite3", std::process::id()));
    let mut db = create(&path).unwrap();
    prepare(&db, 1000, 180).unwrap();
    let mut recorder = Recorder::new(trh::Heat::default());
    test(&mut db, &mut recorder);
    drop(db);
    let db =
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(
            number(
                &db,
                "SELECT count(*) FROM capture WHERE period_ms=2000 AND source='direct' AND finished_ms IS NULL"
            ),
            1
        );
    assert_eq!(
        number(&db, "SELECT count(*) FROM observations WHERE sensor='pm25'"),
        0
    );
    drop(db);
    fs::remove_file(path).unwrap();
}

fn number(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn edit_during_sensor_read_cannot_relabel_the_previous_quarter() {
    use crate::history::Window;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    crate::supervisor::shutdown::fixture("quarter-edit", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        let file = dir.join("history.sqlite3");
        let mut db = Archive::open(&file).unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        let path = dir.join("display.json");
        let profile = Some((path.as_path(), fs::metadata(dir).unwrap().uid()));
        let publish = |milli| {
            let mut offsets = air_offsets::Offsets::default();
            offsets.0[air_offsets::CO2].milli = milli;
            let data = crate::live::profile::fixture(offsets);
            let tmp = dir.join("next");
            fs::write(&tmp, data.to_string()).unwrap();
            fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).unwrap();
            fs::rename(tmp, &path).unwrap();
        };
        let values = [Some(800.), None, None, None];
        publish(10_000);
        let start = recorder.begin_observation(profile, |_| Stamp::confirmed(T - 500));
        // The slower sensor finishes after the user saves at T + 100 ms.
        publish(-20_000);
        assert!(!recorder
            .store_station(&mut db, start, values, None)
            .unwrap());
        let after = recorder.begin_observation(profile, |_| Stamp::confirmed(T + 1500));
        assert_eq!(recorder.offsets, air_offsets::Offsets::default());
        assert!(recorder
            .store_station(&mut db, after, values, None)
            .unwrap());
        let end = T + 900_000;
        let exact = recorder.begin_observation(profile, |bytes| {
            assert!(bytes.is_some());
            publish(0);
            Stamp::confirmed(end)
        });
        assert!(recorder
            .store_station(&mut db, exact, values, None)
            .unwrap());
        drop(db);
        let reader = Archive::read_only(&file).unwrap();
        let display = reader
            .display_history_with_offset(end, Window::Day, None)
            .unwrap();
        let original = reader.history(end, Window::Day).unwrap();
        assert_eq!(display["sensors"]["co2"][94], 810.);
        assert_eq!(display["sensors"]["co2"][95], 780.);
        for i in [94, 95] {
            assert_eq!(original["sensors"]["co2"][i], 800.);
        }
        assert_eq!(display["indices"], original["indices"]);
        let month = reader
            .display_history_with_offset(end, Window::Month, None)
            .unwrap();
        assert_eq!(month["sensors"]["co2"][29]["min"], 780.);
        assert_eq!(month["sensors"]["co2"][29]["max"], 810.);
    });
}

#[test]
fn warm_restart_does_not_invent_probes_or_fill_the_history_gap() {
    crate::supervisor::shutdown::fixture("heat-gap", |_, dir| {
        let path = dir.join("history.sqlite3");
        let quarter = 1_797_336_000_000;
        let at = quarter - 1_200_000;
        let mut db = Archive::open(&path).unwrap();
        let heat = trh::Heat {
            basic: 0.5,
            ..Default::default()
        };
        db.accept_station(
            at,
            [Some(620.), Some(21.), Some(40.), None],
            None,
            Default::default(),
            Some(heat),
        )
        .unwrap();
        finish_station(db, None, true).unwrap();

        let mut db = Archive::open(&path).unwrap();
        let saved = db.get("heat").unwrap().unwrap();
        let mut seed = crate::live::station::restored_heat(Some(&saved), quarter / 1000 - 40);
        let mut recorder = Recorder::new(trh::Heat::default());
        for i in 0..=20 {
            let stamp = Stamp::confirmed(quarter - 40_000 + i * 2000);
            let mut c = cycle(i * 2000);
            if i == 0 {
                c.climate = Err(io::Error::other("not ready"));
            }
            let values = recorder
                .station_cycle(&mut seed, stamp, c, Progress::Ready)
                .unwrap();
            assert_eq!(recorder.climate_run, u32::try_from(i).unwrap());
            assert_eq!(recorder.heat_restored_after_s, (i > 0).then_some(1162));
            assert_eq!(values[1].is_some(), i == 20);
            assert_eq!(values[2].is_some(), i == 20);
            if i == 1 {
                // The initial error did not consume the seed. Compare to
                // the OEM loop at first success, 1162 seconds after save.
                let (sample, state) = cycle(0).climate.unwrap();
                let mut reference = trh::Filter::new(heat);
                for _ in 0..=1162 {
                    reference.update(sample, state);
                }
                assert_eq!(recorder.filter.heat().basic, reference.heat().basic);
            }
            recorder
                .store_station(&mut db, stamp, values, None)
                .unwrap();
        }
        finish_station(db, None, true).unwrap();
        let db = Archive::read_only(&path).unwrap();
        assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 1);
        assert_eq!(
            number(db.connection(), "SELECT observed_ms FROM quarters"),
            quarter as i64
        );
        assert_eq!(
            number(db.connection(), "SELECT count(temperature) FROM quarters"),
            1
        );
    });
}

#[test]
fn battery_checkpoints_keep_real_quarters_and_previous_pm_readings() {
    crate::supervisor::shutdown::fixture("battery", |_, dir| {
        let path = dir.join("history.sqlite3");
        let mut archive = Archive::open(&path).unwrap();
        let quarter = 1_797_336_000_000;
        let values = |n| [Some(n), None, None, None];
        archive
            .accept_with_pm(quarter, values(602.), Some(8.))
            .unwrap();
        for (offset, ppm) in [(839_000, 610.), (899_000, 620.)] {
            assert!(!archive.accept(quarter + offset, values(ppm)).unwrap());
            archive.checkpoint().unwrap();
            archive.checkpoint().unwrap();
        }
        // The samples straddling a boundary still qualify after a save.
        assert!(archive.accept(quarter + 901_000, values(630.)).unwrap());
        archive.checkpoint().unwrap();
        archive
            .accept_station(
                quarter + 909_000,
                values(640.),
                None,
                Default::default(),
                Some(trh::Heat::default()),
            )
            .unwrap();
        finish_station(archive, None, false).unwrap();
        let db = Archive::read_only(&path).unwrap();
        let sql = |query| number(db.connection(), query);
        assert_eq!(sql("SELECT count(*) FROM quarters"), 2);
        assert_eq!(sql("SELECT max(co2)=620 FROM quarters"), 1);
        assert_eq!(sql("SELECT count(*) FROM readings WHERE is_quarter=0"), 2);
        assert_eq!(
            sql("SELECT max(co2)=640 FROM readings WHERE is_quarter=0"),
            1
        );
        assert_eq!(
            sql("SELECT count(*) FROM particles WHERE is_quarter=1 AND value=8"),
            1
        );
        assert!(db.get("heat").unwrap().is_some());
    });
}

#[test]
fn supervised_shutdown_flushes_deferred_quarter_and_latest_sample_before_done() {
    crate::supervisor::shutdown::fixture("stop-deferred", |session, dir| {
        const T: u64 = 1_797_336_000_000;
        let path = dir.join("history.sqlite3");
        let mut db = Archive::open(&path).unwrap();
        db.connection().busy_timeout(Duration::ZERO).unwrap();
        db.accept(T - 110, [Some(932.), None, None, None]).unwrap();
        let reader = Connection::open(&path).unwrap();
        reader
            .execute_batch("BEGIN; SELECT count(*) FROM readings;")
            .unwrap();
        db.accept(T + 1000, [Some(945.), None, None, None]).unwrap();
        assert!(db.quarter_pending());
        session.arm().unwrap();
        fs::copy(dir.join("shutdown.token"), dir.join("shutdown.request")).unwrap();
        assert!(session.requested().unwrap());
        assert!(!dir.join("shutdown.done").exists());
        drop(reader);
        finish_station(db, Some(session), true).unwrap();
        assert!(dir.join("shutdown.done").is_file());
        assert!(!dir.join("shutdown.ready").exists());
        let db = Archive::read_only(&path).unwrap();
        for (quarter, co2, observed) in [(1, 932, T - 110), (0, 945, T + 1000)] {
            assert_eq!(
                    number(db.connection(), &format!(
                        "SELECT observed_ms FROM readings WHERE slot_ms={T} AND is_quarter={quarter} AND co2={co2}"
                    )),
                    observed as i64
                );
        }
    });
}

#[test]
fn shutdown_saves_last_cycle_and_heat_before_acknowledgement() {
    crate::supervisor::shutdown::fixture("archive", |session, dir| {
        let path = dir.join("history.sqlite3");
        let mut archive = Archive::open(&path).unwrap();
        let at = 1_797_336_001_234;
        let heat = trh::Heat {
            brightness: 0.21,
            ..Default::default()
        };
        archive
            .accept_station(
                at,
                [Some(630.), None, None, None],
                None,
                Default::default(),
                Some(heat),
            )
            .unwrap();
        session.arm().unwrap();
        let token = fs::read(dir.join("shutdown.token")).unwrap();
        fs::copy(dir.join("shutdown.token"), dir.join("shutdown.request")).unwrap();
        assert!(session.requested().unwrap());
        assert!(!dir.join("shutdown.ready").exists());
        finish_station(archive, Some(session), false).unwrap();
        assert_eq!(fs::read(dir.join("shutdown.ready")).unwrap(), token);
        let db = Archive::read_only(&path).unwrap();
        assert_eq!(
            number(
                db.connection(),
                "SELECT observed_ms FROM readings WHERE is_quarter=0 AND co2=630"
            ),
            at as i64
        );
        let (saved, restored): (u64, trh::Heat) =
            serde_json::from_str(&db.get("heat").unwrap().unwrap()).unwrap();
        assert_eq!(saved, at / 1000);
        assert_eq!(restored.brightness, heat.brightness);
    });
}

#[test]
fn heat_and_measurement_survive_only_as_a_pair_across_a_boundary() {
    crate::supervisor::shutdown::fixture("heat-pair", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        let path = dir.join("history.sqlite3");
        let mut db = Archive::open(&path).unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        let before = recorder.process(None, cycle(2000), true).unwrap();
        recorder
            .archive_cycle(&mut db, T - 1000, before, Some(21.))
            .unwrap();
        let first = serde_json::to_string(&((T - 1000) / 1000, recorder.filter.heat())).unwrap();
        assert!(db.get("heat").unwrap().is_none());
        let after = recorder.process(None, cycle(4000), true).unwrap();
        let second = serde_json::to_string(&((T + 1000) / 1000, recorder.filter.heat())).unwrap();
        assert!(recorder
            .archive_cycle(&mut db, T + 1000, after, Some(34.))
            .unwrap());
        let snapshot = Archive::read_only(&path).unwrap();
        assert_eq!(snapshot.clock_floor_ms(), T - 1000);
        assert_eq!(snapshot.get("heat").unwrap(), Some(first));
        assert_eq!(
            number(snapshot.connection(), "SELECT value=21 FROM particles"),
            1
        );
        drop(snapshot);
        db.checkpoint().unwrap();
        drop(db);
        let reopened = Archive::open(&path).unwrap();
        assert_eq!(reopened.clock_floor_ms(), T + 1000);
        assert_eq!(reopened.get("heat").unwrap(), Some(second));
        assert_eq!(
            number(
                reopened.connection(),
                "SELECT value=34 FROM particles WHERE is_quarter=0"
            ),
            1
        );
    });
}

#[test]
fn rejected_heat_write_rolls_back_the_sample_and_allows_retry() {
    crate::supervisor::shutdown::fixture("heat-rollback", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        let path = dir.join("history.sqlite3");
        let mut db = Archive::open(&path).unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        let before = recorder.process(None, cycle(2000), true).unwrap();
        recorder
            .archive_cycle(&mut db, T - 2000, before, Some(17.))
            .unwrap();
        db.connection()
            .execute_batch(
                "CREATE TEMP TRIGGER fail_heat BEFORE INSERT ON state
                WHEN NEW.key='heat' BEGIN SELECT RAISE(ABORT,'heat save failed'); END;",
            )
            .unwrap();
        let floor = db.clock_floor_ms();
        assert!(db.checkpoint().is_err());
        let after = recorder.process(None, cycle(4000), true).unwrap();
        assert!(recorder
            .archive_cycle(&mut db, T, after, Some(19.))
            .is_err());
        assert_eq!(db.clock_floor_ms(), floor);
        assert_eq!(number(db.connection(), "SELECT count(*) FROM readings"), 0);
        assert_eq!(number(db.connection(), "SELECT count(*) FROM particles"), 0);
        assert!(db.get("heat").unwrap().is_none());
        db.connection()
            .execute_batch("DROP TRIGGER fail_heat")
            .unwrap();
        db.checkpoint().unwrap();
        assert_eq!(db.clock_floor_ms(), T);
        assert_eq!(
            number(
                db.connection(),
                "SELECT value=19 FROM particles WHERE is_quarter=1"
            ),
            1
        );
        assert!(recorder
            .archive_cycle(&mut db, T, after, Some(19.))
            .unwrap());
        drop(db);
        let reopened = Archive::open(&path).unwrap();
        assert_eq!(reopened.clock_floor_ms(), T);
        assert_eq!(
            number(
                reopened.connection(),
                "SELECT value=19 FROM particles WHERE is_quarter=1"
            ),
            1
        );
        let saved = serde_json::to_string(&(T / 1000, recorder.filter.heat())).unwrap();
        assert_eq!(reopened.get("heat").unwrap(), Some(saved));
    });
}

#[test]
fn failed_climate_reads_never_refresh_a_stored_heat_estimate() {
    crate::supervisor::shutdown::fixture("heat-age", |_, dir| {
        let path = dir.join("history.sqlite3");
        let mut db = Archive::open(&path).unwrap();
        let at = 1_797_336_001_234;
        let mut recorder = Recorder::new(trh::Heat::default());
        for offset in [0, 2000, 1800000] {
            let mut sample = cycle(at + offset);
            if offset > 0 {
                sample.climate = Err(io::Error::other("SHT3x unavailable"));
            }
            let values = recorder.process(None, sample, true).unwrap();
            recorder
                .archive_cycle(&mut db, at + offset, values, None)
                .unwrap();
        }
        finish_station(db, None, true).unwrap();
        let mut db = Archive::open(&path).unwrap();
        let original = db.get("heat").unwrap().unwrap();
        let (time, seed): (u64, trh::Heat) = serde_json::from_str(&original).unwrap();
        assert_eq!(time, at / 1000);
        let mut restarted = Recorder::new(seed);
        let mut sample = cycle(at + 1802000);
        sample.climate = Err(io::Error::other("still not ready"));
        let values = restarted.process(None, sample, true).unwrap();
        restarted
            .archive_cycle(&mut db, at + 1802000, values, None)
            .unwrap();
        finish_station(db, None, true).unwrap();
        let reopened = Archive::read_only(&path).unwrap();
        assert_eq!(reopened.get("heat").unwrap(), Some(original));
    });
}

#[test]
fn a_stop_without_shutdown_still_reports_an_unsaved_history() {
    crate::supervisor::shutdown::fixture("stop-failure", |_, dir| {
        let mut archive = Archive::open(&dir.join("history.sqlite3")).unwrap();
        archive
            .accept(1_797_336_001_234, [Some(630.), None, None, None])
            .unwrap();
        archive
            .connection()
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        assert!(finish_station(archive, None, true).is_err());
    });
}

#[test]
fn history_that_cannot_be_saved_does_not_block_shutdown() {
    crate::supervisor::shutdown::fixture("failure", |session, dir| {
        let mut archive = Archive::open(&dir.join("history.sqlite3")).unwrap();
        archive
            .accept(1_797_336_001_234, [Some(630.), None, None, None])
            .unwrap();
        archive
            .connection()
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        finish_station(archive, Some(session), true).unwrap();
        assert!(dir.join("shutdown.done").exists());
    });
}

#[test]
fn runners_publish_each_sensor_on_arrival_and_one_failure_blocks_no_other() {
    use crate::{
        lifecycle::TvocStart,
        live::{
            feed,
            hardware::VOC,
            station::HeatSeed,
            voc::{Humidity, Sensor},
            Feed,
        },
        model::Status,
    };
    use runner::{Probe, Station};
    crate::supervisor::shutdown::fixture("runners", |_, dir| {
        let node = dir.join(VOC);
        fs::create_dir(&node).unwrap();
        fs::write(node.join("featureset_version"), "32").unwrap();
        let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let start = Instant::now() - Duration::from_secs(120);
        let gas = Sensor::new(dir, TvocStart::Prepare(Duration::ZERO));
        let mut air = Station::new(
            Recorder::new(trh::Heat::default()),
            gas,
            HeatSeed::default(),
            start,
        );
        let feed = Feed::default();
        let checksum = || Err(uart::Error::Protocol(s8::Error::Checksum));
        for i in 0..20u64 {
            let at = start + Duration::from_millis(2000 * i + 300);
            air.handle(&feed, &db, Probe::Climate(at, cycle(0).climate));
            let co2 = if i % 2 == 0 { cycle(0).co2 } else { checksum() };
            air.handle(&feed, &db, Probe::Co2(at + Duration::from_millis(900), co2));
            let warm = i == 19;
            assert_eq!(air.recorder.climate_run, i as u32 + 1);
            assert_eq!(air.gas.target().is_some(), warm);
            let values = feed.values_at(at);
            assert_eq!(values[feed::TEMPERATURE].is_some(), warm);
            assert_eq!(values[feed::HUMIDITY].is_some(), warm);
            assert_eq!(air.failures, [0, 0, (i % 2) as u8]);
            // The failed S8 read keeps the sample it measured 2 s earlier.
            let co2 = feed.values_at(at + Duration::from_millis(900))[feed::CO2];
            assert_eq!(co2, Some(849.));
        }
        // TVOC arrives on its own schedule with the runner's humidity write.
        let at = start + Duration::from_millis(40_100);
        let voc = tvoc::Correction::default().decode("tvoc 518\n");
        air.handle(&feed, &db, Probe::Tvoc(at, Some((9010, Ok(()))), voc));
        assert_eq!(air.gas.humidity, Humidity::Written(9010));
        assert!(feed.values_at(at)[feed::TVOC].is_some());
        air.handle(
            &feed,
            &db,
            Probe::Tvoc(
                at + Duration::from_secs(2),
                Some((9010, Err("busy".into()))),
                Err(io::Error::other("gone")),
            ),
        );
        assert_eq!(air.gas.humidity, Humidity::WriteFailed(9010));
        assert_eq!(air.failures, [0, 1, 1]);
        // A pause of the climate runner restarts the heat warm-up only.
        let late = start + Duration::from_millis(50_000);
        air.handle(&feed, &db, Probe::Climate(late, cycle(0).climate));
        assert_eq!(air.recorder.climate_run, 1);
        let s = feed.snapshot().sensors;
        assert_eq!(s.temperature.value, None);
        assert_eq!(s.co2.polls, 20);
        assert_eq!(s.tvoc.polls, 2);
        assert_eq!(s.temperature.polls, 21);
        assert_eq!(air.last_probe, late);
        assert!(matches!(
            s.humidity.status,
            Status::Preparing | Status::Stale
        ));
    });
}

/// Stand scenario for independent polling: real runner threads, scripted
/// sensors, the station's own publish_cycle and a real SQLite archive.
/// Runners start 0.5 s after the cycle timer, so no attempt races a tick.
#[test]
#[ignore = "stand: about 35 s of real time, run with --ignored --nocapture"]
fn stand_independent_runners_delays_hangs_and_quarter_boundary() {
    use crate::{
        lifecycle::TvocStart,
        live::{station::HeatSeed, voc::Sensor, Feed},
        model::Status,
    };
    use runner::{Probe, Runners, Station, RUNNERS_SILENCE};
    use std::sync::mpsc;
    const Q: u64 = 1_797_336_000_000;
    crate::supervisor::shutdown::fixture("stand-runners", |_, dir| {
        let path = dir.join("history.sqlite3");
        let mut archive = Archive::open(&path).unwrap();
        let start = Instant::now();
        let first = start + Duration::from_millis(500);
        let at = move || start.elapsed().as_secs_f64();
        // Hold an attempt that starts inside [from, to) until `to`.
        let hold = move |t: f64, from: f64, to: f64| {
            if (from..to).contains(&t) {
                thread::sleep(Duration::from_secs_f64(to - t));
            }
        };
        let feed = Feed::default();
        let mut air = Station::new(
            Recorder::new(trh::Heat::default()),
            Sensor::new(dir, TvocStart::Prepare(Duration::ZERO)),
            HeatSeed::default(),
            start,
        );
        // Skip the 40 s heat warm-up: the next climate sample is usable.
        air.recorder.climate_run = 19;
        let (tx, rx) = mpsc::channel();
        let mut runners = Runners::idle();
        runners
            .spawn("co2", first, &tx, move || {
                let t = at();
                let k = (t / 2.).floor() as u64;
                hold(t, 0., 5.); // S8 is late at start
                hold(t, 21., 33.); // all runners stop
                let r = match k {
                    3 => Err(uart::Error::Protocol(s8::Error::Checksum)),
                    5 => {
                        // Answer arrives after the boundary cycle at 12 s.
                        thread::sleep(Duration::from_millis(2000));
                        Ok(s8::Reading {
                            raw_ppm: 410,
                            ppm: 410.,
                        })
                    }
                    _ => {
                        let ppm = 400 + 2 * k as u16;
                        Ok(s8::Reading {
                            raw_ppm: ppm,
                            ppm: ppm.into(),
                        })
                    }
                };
                Probe::Co2(Instant::now(), r)
            })
            .unwrap();
        runners
            .spawn("trh", first, &tx, move || {
                hold(at(), 21., 33.);
                Probe::Climate(Instant::now(), cycle(0).climate)
            })
            .unwrap();
        runners
            .spawn("tvoc", first, &tx, move || {
                hold(at(), 13., 33.);
                let r = tvoc::Correction::default().decode("tvoc 518\n");
                Probe::Tvoc(Instant::now(), None, r)
            })
            .unwrap();
        drop(tx);
        let pm = Feed::default().snapshot().sensors.pm25;
        let mut co2_sampled = None;
        for k in 0..=17u64 {
            let t = k * 2;
            air.pump(
                &feed,
                &archive,
                &rx,
                &runners,
                start + Duration::from_secs(t),
            );
            let observed = Instant::now();
            let elapsed = observed.duration_since(start).as_millis() as u64;
            let stamp = Stamp::confirmed(Q - 13_000 + elapsed);
            let (values, boundary) = publish_cycle(
                &feed,
                &mut air.recorder,
                &mut archive,
                Cycled {
                    stamp,
                    observed,
                    particle: pm,
                    pm_value: None,
                    time_sync: None,
                },
            )
            .unwrap();
            let s = feed.snapshot();
            let n = s.sensors;
            let stalled = observed.saturating_duration_since(air.last_probe) >= RUNNERS_SILENCE;
            println!(
                    "t={t:>2}s cycle={} co2={:?}/{:?}/{:?}ms temp={:?} tvoc={:?}/{:?}ms history={values:?} boundary={boundary} stalled={stalled}",
                    s.cycle, n.co2.status, n.co2.value, n.co2.age_ms, n.temperature.status,
                    n.tvoc.status, n.tvoc.age_ms
                );
            assert_eq!(s.cycle, k + 1);
            assert_eq!(stalled, t == 32, "t={t}");
            let collecting = |r: &crate::model::Reading| r.status == Status::Collecting;
            match t {
                2 | 4 => {
                    // S8 is late at start, the other channels do not wait.
                    assert_eq!((n.co2.polls, n.co2.value), (0, None));
                    assert!(collecting(&n.temperature) && collecting(&n.tvoc));
                    assert!(values[1].is_some() && values[3].is_some());
                }
                6 => {
                    assert_eq!(n.co2.value, Some(400.));
                    let age = n.co2.age_ms.unwrap();
                    assert!((900..2000).contains(&age), "{age}");
                    co2_sampled = n.co2.sampled_ms;
                }
                8 => {
                    // One failed read keeps the sample and its own time.
                    assert_eq!(
                        (n.co2.status, n.co2.value),
                        (Status::Collecting, Some(400.))
                    );
                    assert_eq!((n.co2.failures, n.co2.error), (1, Some("sensor_read")));
                    assert_eq!(n.co2.sampled_ms, co2_sampled);
                }
                10 => assert_eq!(n.co2.value, Some(408.)),
                12 => {
                    assert_eq!(values[0], Some(408.));
                    assert!(values.iter().all(Option::is_some));
                }
                14 => assert_eq!(n.co2.value, Some(410.)),
                18 => {
                    let age = n.tvoc.age_ms.unwrap();
                    assert!(collecting(&n.tvoc) && age < 6000, "{age}");
                }
                20 => {
                    // Only the stalled TVOC runner is hidden.
                    assert_eq!((n.tvoc.status, n.tvoc.value), (Status::Stale, None));
                    assert_eq!(n.tvoc.error, Some("poll_stalled"));
                    assert!(collecting(&n.co2) && collecting(&n.temperature));
                    assert!(values[0].is_some() && values[3].is_none());
                }
                28 | 30 | 32 => {
                    for r in [n.co2, n.temperature, n.humidity, n.tvoc] {
                        assert_eq!((r.status, r.value), (Status::Stale, None));
                    }
                    assert_eq!(values, [None; 4]);
                }
                34 => {
                    // Released runners resume without a restart. The
                    // 12 s climate pause restarts only the heat warm-up.
                    assert!([n.co2, n.tvoc].iter().all(collecting));
                    assert_eq!(n.co2.value, Some(422.));
                    assert_eq!(n.temperature.status, Status::Preparing);
                    assert!((36_000..38_000).contains(&n.temperature.remaining_ms));
                    assert_eq!(values, [Some(422.), None, None, Some(287.88885)]);
                }
                _ => {}
            }
        }
        runners.stop();
        finish_station(archive, None, true).unwrap();
        let db = Archive::read_only(&path).unwrap();
        assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 1);
        assert_eq!(
            number(db.connection(), "SELECT slot_ms FROM quarters"),
            Q as i64
        );
        // The 12 s cycle, about 1 s before the boundary, fills slot Q.
        let observed = number(db.connection(), "SELECT observed_ms FROM quarters");
        assert!(
            (Q as i64 - 6000..Q as i64).contains(&observed),
            "{observed}"
        );
        // The boundary cycle wrote the last S8 sample, not the late answer.
        assert_eq!(
            number(db.connection(), "SELECT CAST(co2 AS INTEGER) FROM quarters"),
            408
        );
        assert_eq!(
            number(db.connection(), "SELECT count(tvoc) FROM quarters"),
            1
        );
    });
}

#[test]
fn a_hung_runner_does_not_delay_the_others() {
    use runner::{Probe, Runners};
    use std::sync::mpsc;
    let (tx, rx) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let mut runners = Runners::idle();
    let start = Instant::now();
    runners
        .spawn("hung", start, &tx, move || {
            let _ = held.recv();
            Probe::Co2(
                Instant::now(),
                Err(uart::Error::Protocol(s8::Error::Checksum)),
            )
        })
        .unwrap();
    runners
        .spawn("trh", start, &tx, || {
            Probe::Climate(Instant::now(), cycle(0).climate)
        })
        .unwrap();
    drop(tx);
    let mut climate = 0;
    while climate < 2 {
        match rx.recv_timeout(Duration::from_secs(3)).unwrap() {
            Probe::Climate(..) => climate += 1,
            _ => panic!("the hung runner reported"),
        }
    }
    assert!(start.elapsed() < Duration::from_millis(2500));
    drop(release);
    let stopping = Instant::now();
    runners.stop();
    assert!(stopping.elapsed() < Duration::from_secs(1));
}

/// The production runners on a virtual early board, with real driver files.
#[test]
fn production_runners_isolate_driver_faults_and_recover() {
    use crate::live::calibration::{Phase, Request};
    use crate::live::{calibration::Control, co2, hardware::tests::board};
    use runner::{Probe, Runners};
    use std::fs;
    crate::supervisor::shutdown::fixture("driver-faults", |_, dir| {
        let board = board(dir, co2::Co2::Scd30);
        let bus = board.bus();
        let driver = co2::Co2::driver(&bus);
        let climate = bus.join("3-0044/temper_humidy");
        let voc = bus.join("3-0058/iaq_measure");
        let humidity = bus.join("3-0058/absolute_humidity");
        let ready = driver.join("scd30_ready_status");
        let reference = driver.join("scd30_set_recalibration");
        fs::write(&climate, "25111,29458\n").unwrap();
        fs::write(&voc, "tvoc 518\n").unwrap();
        fs::write(&humidity, "").unwrap();
        fs::write(&ready, "1\n").unwrap();
        fs::write(&reference, "").unwrap();
        fs::write(driver.join("scd30_co2"), "0x441d0000\n").unwrap();
        for (node, value) in [
            ("class/backlight/rk28_bl/actual_brightness", "5"),
            ("class/power_supply/battery/status", "Full"),
            ("class/power_supply/battery/voltage_now", "4200000"),
        ] {
            let path = board.sys().join(node);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value).unwrap();
        }
        let control = Control::new();
        let sensor = co2::Sensor::Scd30(co2::Scd30::open(driver).unwrap());
        let (runners, probes) =
            Runners::start(sensor, control.clone(), &board, Instant::now()).unwrap();
        // Read until each of CO2, climate and TVOC has reported as wanted.
        let wait = |wanted: [Option<bool>; 3], seen: &mut dyn FnMut(&Probe)| {
            let mut left = wanted;
            let until = Instant::now() + Duration::from_secs(20);
            while left.iter().any(Option::is_some) {
                assert!(Instant::now() < until, "still waiting: {left:?}");
                let probe = probes.recv_timeout(Duration::from_secs(20)).unwrap();
                seen(&probe);
                let (channel, ok) = match &probe {
                    Probe::Co2(_, r) => (0, r.is_ok()),
                    Probe::Climate(_, r) => (1, r.is_ok()),
                    Probe::Tvoc(_, _, r) => (2, r.is_ok()),
                };
                if left[channel] == Some(ok) {
                    left[channel] = None;
                }
            }
        };
        wait([Some(true); 3], &mut |probe| match probe {
            Probe::Co2(_, r) => assert_eq!(r.as_ref().unwrap().raw_ppm, 628),
            Probe::Climate(_, r) => assert_eq!(r.as_ref().unwrap().0.milli_celsius, 25111),
            Probe::Tvoc(_, written, r) => {
                assert!(written.is_none());
                assert_eq!(r.as_ref().unwrap().raw_ppb, 518.);
            }
        });
        // No display profile yet, so the calibration service stays silent.
        assert!(control.report().is_none());

        // TVOC hangs inside the driver. Climate is damaged, CO2 never gets ready.
        let blocked = bus.join("3-0058/fifo");
        assert!(std::process::Command::new("mkfifo")
            .arg(&blocked)
            .status()
            .unwrap()
            .success());
        runners.set_humidity(Some(9010));
        control.set_request(Request {
            calibrate: Some(3),
            abc: None,
        });
        fs::rename(&blocked, &voc).unwrap();
        fs::write(&climate, "damaged").unwrap();
        fs::write(&ready, "0").unwrap();
        wait([Some(false), Some(false), None], &mut |probe| match probe {
            Probe::Co2(_, Err(uart::Error::Port(e))) => {
                assert_eq!(e.kind(), io::ErrorKind::TimedOut)
            }
            Probe::Climate(_, Err(e)) => assert_eq!(e.kind(), io::ErrorKind::InvalidData),
            _ => {}
        });
        // A run saved before the station started is adopted, never written.
        let report = control.report().unwrap();
        assert_eq!((report.phase, report.run), (Phase::Idle, Some(3)));
        assert_eq!(fs::read_to_string(&reference).unwrap(), "");

        // The other channels recover while TVOC is still blocked.
        fs::write(&climate, "25111,29458\n").unwrap();
        fs::write(&ready, "1\n").unwrap();
        let mut voc_reports = 0;
        wait([Some(true), Some(true), None], &mut |probe| {
            voc_reports += usize::from(matches!(probe, Probe::Tvoc(..)));
        });
        assert_eq!(voc_reports, 0);
        // The humidity write comes before the blocked measurement.
        assert_eq!(fs::read_to_string(&humidity).unwrap(), "9010\n");
        // Later reads find a regular file. A writer that stays for a moment
        // releases this one: macOS can miss a writer that closes at once.
        fs::rename(&voc, &blocked).unwrap();
        fs::write(&voc, "tvoc 518\n").unwrap();
        let writer = fs::OpenOptions::new().write(true).open(&blocked).unwrap();
        thread::sleep(Duration::from_millis(200));
        drop(writer);
        wait([None, None, Some(true)], &mut |probe| {
            if let Probe::Tvoc(_, written, _) = probe {
                assert_eq!(written, &Some((9010, Ok(()))));
            }
        });
        let stopping = Instant::now();
        runners.stop();
        assert!(stopping.elapsed() < Duration::from_secs(5));
    });
}

#[test]
fn cold_tvoc_waits_for_driver_retry_while_co2_keeps_its_quarters() {
    use crate::{
        lifecycle::TvocStart,
        live::{hardware::VOC, voc::Sensor, Feed},
        model::Status,
    };
    crate::supervisor::shutdown::fixture("voc-retry", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        let file = dir.join("history.sqlite3");
        let mut db = Archive::open(&file).unwrap();
        let node = dir.join(VOC);
        fs::create_dir(&node).unwrap();
        let mut seed = crate::live::station::HeatSeed::default();
        let mut gas = Sensor::new(dir, TvocStart::Initialize);
        let feed = Feed::default();
        let mut recorder = Recorder::new(trh::Heat::default());
        for seconds in [
            13_680, 14_400, 15_300, 16_200, 17_100, 17_998, 18_000, 21_600,
        ] {
            let elapsed = Duration::from_secs(seconds);
            let tick = seconds * 1000;
            let stamp = Stamp::confirmed(T + tick);
            let sample = cycle(tick);
            let valid = (15_300..=18_000).contains(&seconds);
            fs::write(
                node.join("iaq_baseline"),
                if valid { "1234abcd" } else { "ffffffff" },
            )
            .unwrap();
            let result = gas.check_baseline(&db, stamp.persisted(), elapsed, sample.voc.is_ok());
            assert_eq!(result.is_err(), matches!(seconds, 14_400 | 21_600));
            let progress = gas.progress(elapsed);
            let values = recorder
                .station_cycle(&mut seed, stamp, sample, progress)
                .unwrap();
            feed.push(
                stamp,
                values,
                recorder.raw,
                recorder.failures,
                recorder.climate_run,
                progress,
            );
            recorder
                .store_station(&mut db, stamp, values, None)
                .unwrap();
            let snapshot = feed.snapshot();
            let frame = crate::mqtt::Frame::from(snapshot);
            let voc = frame.sensors.tvoc;
            let state = serde_json::to_value(snapshot).unwrap();
            assert_eq!(
                state["sensors"]["tvoc"]
                    .get("startup_ms")
                    .and_then(|v| v.as_u64()),
                (seconds < 18_000).then_some(14_400_000),
            );
            assert_eq!(frame.sensors.co2.value, Some(849.));
            if seconds < 18_000 {
                assert_eq!(voc.status, Status::Initializing);
                assert!(voc.raw.is_none() && voc.value.is_none() && voc.sampled_ms.is_none());
                if seconds >= 14_400 {
                    assert_eq!(voc.remaining_ms, 0);
                }
                assert!(db.get("baseline").unwrap().is_none());
            } else {
                assert_eq!(voc.status, Status::Collecting);
                assert!(voc.value.is_some());
                assert_eq!(voc.sampled_ms, Some(T + tick));
                assert!(db.get("baseline").unwrap().unwrap().contains("1234abcd"));
            }
        }
        drop(db);
        let db = Archive::open(&file).unwrap();
        assert_eq!(
            number(
                db.connection(),
                "SELECT count(*) FROM quarters WHERE co2=849 AND tvoc IS NULL"
            ),
            4
        );
        assert_eq!(
            number(db.connection(), "SELECT count(tvoc) FROM quarters"),
            2
        );
        assert_eq!(
            number(
                db.connection(),
                "SELECT min(observed_ms) FROM readings WHERE tvoc IS NOT NULL"
            ),
            (T + 18_000_000) as i64
        );
    });
}

#[test]
fn cold_clock_recovery_keeps_live_readings_and_resumes_only_with_new_samples() {
    use crate::live::{clock::Clock, Feed};
    crate::supervisor::shutdown::fixture("rtc-gap", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        let file = dir.join("history.sqlite3");
        let mut db = Archive::open(&file).unwrap();
        db.accept_with_pm(T - 900_000, [Some(630.), None, None, None], Some(7.))
            .unwrap();
        // A cold boot reopens the file without the previous process's pending cycle.
        drop(db);
        let mut db = Archive::open(&file).unwrap();
        let mut clock = Clock::start(&db, Some(0), &Boot::Appliance { rtc_failed: false }).unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        let feed = Feed::default();
        let spike = T + 40 * 86_400_000;
        let mut tick = 0;
        for wall in (1..=20).map(|i| Some(i * 2000)).chain([
            Some(spike),
            None,
            Some(T - 5000),
            Some(T - 5000),
            Some(T - 2000),
            Some(spike),
            Some(T - 2000),
        ]) {
            tick += 2000;
            let stamp = clock.sample(&db, tick, wall);
            let values = recorder.process(None, cycle(tick), false).unwrap();
            feed.push(
                stamp,
                values,
                recorder.raw,
                recorder.failures,
                recorder.climate_run,
                Progress::Initializing(Duration::from_secs(14400)),
            );
            assert!(!recorder
                .store_station(&mut db, stamp, values, Some(9.))
                .unwrap());
            let state = feed.snapshot();
            assert!(!state.clock_available && !state.clock_trusted);
            assert_eq!(state.now_ms, 0);
            assert_eq!(state.sensors.co2.polls, tick / 2000);
            assert!(state.sensors.co2.value.is_some() && state.sensors.co2.age_ms.is_some());
            assert_eq!(state.sensors.co2.sampled_ms, None);
            assert!(state.sensors.tvoc.value.is_none());
            assert_eq!(number(db.connection(), "SELECT count(*) FROM readings"), 1);
            assert_eq!(db.get("heat").unwrap(), None);
        }
        tick += 2000;
        let stamp = clock.sample(&db, tick, Some(T));
        let values = recorder.process(None, cycle(tick), false).unwrap();
        feed.push(
            stamp,
            values,
            recorder.raw,
            recorder.failures,
            recorder.climate_run,
            Progress::Initializing(Duration::from_secs(14340)),
        );
        assert!(recorder
            .store_station(&mut db, stamp, values, None)
            .unwrap());
        let state = feed.snapshot();
        assert!(state.clock_available && state.clock_trusted);
        assert_eq!(state.sensors.temperature.sampled_ms, Some(T));
        assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 2);
        assert_eq!(number(db.connection(), "SELECT count(*) FROM particles"), 1);
        assert_eq!(
            number(db.connection(), "SELECT min(observed_ms) FROM readings"),
            (T - 900_000) as i64
        );
    });
}

#[test]
fn clock_loss_keeps_live_readings_but_never_dates_a_gap_or_expires_history() {
    use crate::live::{clock::Clock, Feed};
    use crate::model::Status;
    crate::supervisor::shutdown::fixture("station-clock", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        let file = dir.join("history.sqlite3");
        let mut db = Archive::open(&file).unwrap();
        let old = T - 900_000;
        db.accept_with_pm(old, [Some(630.), None, None, None], Some(7.))
            .unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        let mut clock = Clock::new(T - 42_000);
        let feed = Feed::default();
        let run = |recorder: &mut Recorder, db: &mut Archive, stamp: Stamp, tick| {
            let v = recorder.process(None, cycle(tick), true).unwrap();
            feed.push(
                stamp,
                v,
                recorder.raw,
                recorder.failures,
                recorder.climate_run,
                Progress::Ready,
            );
            let boundary = recorder.store_station(db, stamp, v, Some(8.)).unwrap();
            (feed.snapshot(), boundary)
        };
        for i in 1..=20 {
            let tick = i * 2_000;
            let stamp = clock.sample(&db, tick, Some(T - 42_000 + tick));
            let (s, _) = run(&mut recorder, &mut db, stamp, tick);
            assert!(s.clock_trusted);
        }
        // The missed quarter must stay empty even when both good
        // neighbours are inside its usual six-second acceptance window.
        let stamp = clock.sample(&db, 42_000, Some(T - 2_000));
        assert!(!stamp.trusted);
        run(&mut recorder, &mut db, stamp, 42_000);
        let heat = db.get("heat").unwrap().unwrap();
        let (time, _): (u64, trh::Heat) = serde_json::from_str(&heat).unwrap();
        assert_eq!(time, (T - 2_000) / 1000);
        let stamp = clock.sample(&db, 44_000, Some(T + 2_000));
        let (s, boundary) = run(&mut recorder, &mut db, stamp, 44_000);
        assert!(s.clock_trusted && !boundary);
        assert_eq!(s.sensors.co2.sampled_ms, Some(T + 2_000));

        let bad = [
            Some(T + 1_999),
            None,
            Some(0),
            Some(T + 40 * 86_400_000),
            Some(u64::MAX),
        ];
        for (i, wall) in bad.into_iter().enumerate() {
            let tick = 46_000 + 2_000 * i as u64;
            let stamp = clock.sample(&db, tick, wall);
            let (s, boundary) = run(&mut recorder, &mut db, stamp, tick);
            assert!(!boundary && !s.clock_trusted);
            assert_eq!(stamp.ms, T - 42_000 + tick);
            assert_eq!(s.sensors.co2.polls, 23 + i as u64);
            for r in [
                s.sensors.temperature,
                s.sensors.humidity,
                s.sensors.tvoc,
                s.sensors.co2,
            ] {
                assert_eq!(r.status, Status::Collecting);
                assert!(r.value.is_some() && r.age_ms.is_some());
                assert!(r.sampled_ms.is_none());
            }
            assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 1);
            assert_eq!(
                number(db.connection(), "SELECT max(observed_ms) FROM readings"),
                (T + 2000) as i64
            );
        }
        let stamp = clock.sample(&db, 56_000, Some(T + 14_000));
        let (s, _) = run(&mut recorder, &mut db, stamp, 56_000);
        assert!(s.clock_trusted && s.sensors.humidity.value.is_some());
        assert_eq!(s.sensors.co2.sampled_ms, Some(T + 14_000));
        let stamp = clock.sample(&db, 942_000, Some(T + 900_000));
        assert!(run(&mut recorder, &mut db, stamp, 942_000).1);
        drop(db);
        let db = Archive::read_only(&file).unwrap();
        assert_eq!(number(db.connection(), "SELECT count(*) FROM quarters"), 2);
        assert_eq!(
            number(
                db.connection(),
                "SELECT count(*) FROM particles WHERE is_quarter=1"
            ),
            2
        );
        assert_eq!(
            number(db.connection(), "SELECT min(slot_ms) FROM quarters"),
            old as i64
        );
    });
}

#[test]
fn a_failing_checkpoint_is_tried_once_a_minute() {
    crate::supervisor::shutdown::fixture("checkpoint-full", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        db.accept(T + 2000, [Some(730.), None, None, None]).unwrap();
        db.connection()
            .execute_batch(
                "CREATE TEMP TRIGGER full BEFORE INSERT ON readings
                BEGIN SELECT RAISE(ABORT,'full'); END;",
            )
            .unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        // Ten minutes, first with a trusted clock, then without one.
        let mut attempts = 0;
        for cycle in 0..300 {
            let paused = recorder.checkpoint_pause > 0;
            if cycle < 150 {
                recorder
                    .checkpoint_cycle(&mut db, true, cycle == 0)
                    .unwrap();
            } else {
                let stamp = Stamp {
                    ms: 0,
                    trusted: false,
                };
                recorder
                    .store_station(&mut db, stamp, [None; 4], None)
                    .unwrap();
            }
            attempts += u32::from(!paused);
            assert!(recorder.checkpoint_due);
        }
        assert_eq!(attempts, CHECKPOINT_RETRIES + 10);
        assert!(recorder.checkpoint_failing());
        assert_eq!(number(db.connection(), "SELECT count(*) FROM readings"), 0);
        db.connection().execute_batch("DROP TRIGGER full").unwrap();
        for _ in 0..CHECKPOINT_PAUSE {
            recorder.checkpoint_cycle(&mut db, true, false).unwrap();
        }
        assert!(!recorder.checkpoint_due && !recorder.checkpoint_failing());
        assert_eq!(
            number(db.connection(), "SELECT observed_ms FROM readings"),
            T as i64 + 2000
        );
    });
}

#[test]
fn busy_checkpoint_retries_on_a_trusted_cycle_without_a_second_request() {
    crate::supervisor::shutdown::fixture("checkpoint-busy", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        let path = dir.join("history.sqlite3");
        let mut db = Archive::open(&path).unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        let timeout = number(db.connection(), "PRAGMA busy_timeout");
        db.set_sampling(true).unwrap();
        assert!(number(db.connection(), "PRAGMA busy_timeout") < 200);
        let reader = Connection::open(&path).unwrap();
        reader
            .execute_batch("BEGIN; SELECT count(*) FROM readings")
            .unwrap();
        db.accept(T + 2000, [Some(730.), None, None, None]).unwrap();
        recorder.checkpoint_cycle(&mut db, true, true).unwrap();
        assert!(recorder.checkpoint_due);
        assert_eq!(number(&reader, "SELECT count(*) FROM readings"), 0);
        drop(reader);
        recorder.checkpoint_cycle(&mut db, false, false).unwrap();
        assert!(recorder.checkpoint_due);
        db.accept(T + 6000, [Some(750.), None, None, None]).unwrap();
        recorder.checkpoint_cycle(&mut db, true, false).unwrap();
        assert!(!recorder.checkpoint_due);
        assert_eq!(
            number(
                db.connection(),
                "SELECT observed_ms FROM readings WHERE is_quarter=0"
            ),
            T as i64 + 6000
        );
        db.accept(T + 8000, [Some(760.), None, None, None]).unwrap();
        recorder.checkpoint_cycle(&mut db, true, false).unwrap();
        assert_eq!(
            number(db.connection(), "SELECT observed_ms FROM readings"),
            T as i64 + 6000
        );
        db.set_sampling(false).unwrap();
        assert_eq!(number(db.connection(), "PRAGMA busy_timeout"), timeout);
    });
}

#[test]
fn only_storage_errors_are_postponed() {
    let failure = |code| -> Result<()> {
        Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None).into())
    };
    for code in [rusqlite::ffi::SQLITE_BUSY, rusqlite::ffi::SQLITE_LOCKED] {
        assert!(soft_storage(failure(code), "test").unwrap().is_none());
    }
    assert!(soft_storage(failure(rusqlite::ffi::SQLITE_FULL), "test")
        .unwrap()
        .is_none());
    assert!(soft_storage(Err::<(), _>("untrusted device clock".into()), "test").is_err());
    assert_eq!(soft_storage(Ok(true), "test").unwrap(), Some(true));
}

#[test]
fn clock_loss_keeps_the_last_sample_when_storage_fails() {
    crate::supervisor::shutdown::fixture("clock-io", |_, dir| {
        let mut db = Archive::open(&dir.join("history.sqlite3")).unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        let at = 1_797_336_001_000;
        let values = [Some(610.), None, None, None];
        recorder
            .store_station(&mut db, Stamp::confirmed(at), values, None)
            .unwrap();
        db.connection()
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        let gap = Stamp {
            ms: at + 2000,
            trusted: false,
        };
        assert!(!recorder.store_station(&mut db, gap, values, None).unwrap());
        db.connection()
            .execute_batch("PRAGMA query_only=OFF")
            .unwrap();
        finish_station(db, None, true).unwrap();
        let db = Archive::read_only(&dir.join("history.sqlite3")).unwrap();
        assert_eq!(
            number(db.connection(), "SELECT observed_ms FROM readings"),
            at as i64
        );
    });
}

#[test]
fn independent_station_masks_warmup_and_recovers_per_channel() {
    let mut recorder = Recorder::new(trh::Heat::default());
    for i in 0..21 {
        let mut c = cycle(1000 + i * 2000);
        if i < 7 {
            c.co2 = Err(uart::Error::Protocol(s8::Error::Checksum));
        }
        let row = recorder.process(None, c, i >= 20).unwrap();
        assert_eq!(row[0].is_some(), i >= 7);
        assert_eq!(row[1].is_some(), i >= 19);
        assert_eq!(row[2].is_some(), i >= 19);
        assert_eq!(row[3].is_some(), i >= 20);
    }
}

#[test]
fn all_channels_survive_reopen_and_gaps_restart_climate_window() {
    fixture("window", |db, rec| {
        for n in 0..20 {
            rec.commit(db, cycle(1000 + n * 2000)).unwrap();
        }
        assert_eq!(number(db, "SELECT count(*) FROM observations"), 80);
        assert_eq!(
            number(
                db,
                "SELECT sum(ready) FROM observations WHERE sensor IN ('temperature','humidity')"
            ),
            2
        );
        assert_eq!(
            number(
                db,
                "SELECT count(*) FROM observations WHERE sensor='co2' AND value=849 AND unit='ppm'"
            ),
            20
        );
        rec.commit(db, cycle(44000)).unwrap();
        assert_eq!(
            number(db, "SELECT sum(ready) FROM observations WHERE at_ms=44000"),
            2
        );
        assert!(rec.commit(db, cycle(43999)).is_err());
        assert_eq!(number(db, "SELECT count(*) FROM observations"), 84);
    });
}

#[test]
fn intermittent_errors_never_repeat_old_values_or_drop_other_channels() {
    fixture("faults", |db, rec| {
        for n in 0..9 {
            let mut c = cycle(1000 + n * 2000);
            if n != 2 {
                c.co2 = Err(uart::Error::Protocol(s8::Error::Checksum));
            }
            if n == 1 {
                c.climate = Err(io::Error::other("missing"));
            }
            assert_eq!(rec.commit(db, c).is_err(), n == 8);
        }
        assert_eq!(
            number(db, "SELECT count(*) FROM faults WHERE sensor='co2'"),
            8
        );
        assert_eq!(
            number(db, "SELECT count(*) FROM observations WHERE sensor='tvoc'"),
            9
        );
        assert_eq!(
            number(db, "SELECT count(*) FROM observations WHERE sensor='co2'"),
            1
        );
        assert_eq!(
            number(db, "SELECT count(*) FROM observations WHERE at_ms=3000"),
            1
        );
    });
}

#[test]
fn failed_insert_rolls_back_the_whole_cycle_including_faults() {
    fixture("rollback", |db, rec| {
        rec.commit(db, cycle(1000)).unwrap();
        db.execute_batch("CREATE TRIGGER reject_tvoc BEFORE INSERT ON observations WHEN NEW.sensor='tvoc' BEGIN SELECT RAISE(ABORT,'write failed'); END;").unwrap();
        let mut c = cycle(3000);
        c.co2 = Err(uart::Error::Protocol(s8::Error::Checksum));
        assert!(rec.commit(db, c).is_err());
        assert_eq!(number(db, "SELECT count(*) FROM observations"), 4);
        assert_eq!(number(db, "SELECT count(*) FROM faults"), 0);
    });
}

#[test]
fn a_clock_set_back_deletes_only_what_is_dated_later() {
    use crate::live::clock::Stamp;
    crate::supervisor::shutdown::fixture("clock-back", |_, dir| {
        const T: u64 = 1_797_336_000_000;
        const STEP: u64 = 900_000;
        let file = dir.join("history.sqlite3");
        let mut db = Archive::open(&file).unwrap();
        db.set_sampling(true).unwrap();
        let mut recorder = Recorder::new(trh::Heat::default());
        let mut store = |db: &mut Archive, ms| {
            let values = [Some(700.), None, None, None];
            recorder.store_station(db, Stamp::confirmed(ms), values, Some(8.))
        };
        for quarter in 0..=4 {
            assert!(store(&mut db, T + quarter * STEP).unwrap());
        }
        let count = |table: &str| {
            let db = rusqlite::Connection::open(&file).unwrap();
            number(&db, &format!("SELECT count(*) FROM {table}"))
        };
        // The clock was an hour ahead, and a reader holds the database.
        let now = T + STEP + 60_000;
        let reader = rusqlite::Connection::open(&file).unwrap();
        reader
            .execute_batch("BEGIN; SELECT * FROM readings")
            .unwrap();
        for ms in [now, now + 2000] {
            assert!(crate::history::archive::is_busy(
                &*store(&mut db, ms).unwrap_err()
            ));
            assert!(db.clock_valid(ms + 2000));
        }
        assert_eq!(count("readings"), 5);
        reader.execute_batch("COMMIT").unwrap();
        assert!(!store(&mut db, now + 4000).unwrap());
        // The quarters before the right time stay.
        assert_eq!((count("readings"), count("particles")), (2, 2));
        assert_eq!(db.clock_floor_ms(), T + STEP);
        // The next one takes the place of a deleted one.
        assert!(store(&mut db, T + 2 * STEP).unwrap());
        assert_eq!((count("readings"), count("particles")), (3, 3));
        assert_eq!(db.clock_floor_ms(), T + 2 * STEP);
    });
}
