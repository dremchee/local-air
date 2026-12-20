use super::*;
use std::os::unix::fs::symlink;

fn driver_fixture(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("name"), "co2_scd30\n").unwrap();
    for attr in ATTRS {
        fs::write(dir.join(attr), "").unwrap();
    }
}

#[test]
fn config_and_driver_must_agree() {
    assert_eq!(
        Co2::from_settings("[sensors]\nco2_type=1\n"),
        Some(Co2::Scd30)
    );
    assert_eq!(Co2::from_settings("co2_type=2"), Some(Co2::S8));
    for raw in [
        "",
        "co2_type=0",
        "co2_type=3",
        "co2_type=2\nco2_type=1",
        "co2_type=1\nco2_type=1",
    ] {
        assert_eq!(Co2::from_settings(raw), None);
    }
    crate::supervisor::shutdown::fixture("co2-profiles", |_, dir| {
        let d = dir.join("3-0061");
        driver_fixture(&d);
        assert!(check(Co2::S8, &d).is_err());
        assert!(check(Co2::Scd30, &d).is_ok());
        fs::write(d.join("name"), "another").unwrap();
        assert!(check(Co2::Scd30, &d).is_err());
        fs::write(d.join("name"), "co2_scd30").unwrap();
        for attr in ATTRS {
            let path = d.join(attr);
            fs::remove_file(&path).unwrap();
            assert!(check(Co2::Scd30, &d).is_err());
            if attr == "scd30_co2" {
                assert!(check(Co2::S8, &d).is_ok());
            }
            symlink(d.join("name"), &path).unwrap();
            assert!(check(Co2::Scd30, &d).is_err());
            fs::remove_file(&path).unwrap();
            fs::write(path, "").unwrap();
        }
    });
}

#[test]
fn driver_hex_decodes_a_finite_big_endian_sample() {
    for s in [
        "0x441d0000\n",
        "441D0000",
        "0x441d 0x0000",
        "0x440x1d0x000x00",
        "0x44 0x1d 0x00 0x00",
    ] {
        assert_eq!(decode(s).unwrap().raw_ppm, 628);
    }
    for raw in [
        "",
        "0",
        "0x00000000",
        "441d",
        "0x441d000000",
        "628.0",
        "0xGG1d0000",
        "7fc00000",
        "7f800000",
        "ff800000",
        "c41d0000",
        "00001d44",
    ] {
        assert!(decode(raw).is_err(), "{raw}");
    }
    let raw = |ppm: f32| decode(&format!("{:08x}", ppm.to_bits()));
    assert_eq!(raw(547.8).unwrap().ppm, 548.);
    assert_eq!(raw(377.).unwrap().raw_ppm, 377);
    assert_eq!(raw(377.).unwrap().ppm, 400.);
    assert_eq!(raw(12000.).unwrap().ppm, 9999.);
    assert!(raw(40001.).is_err());
}

#[test]
fn scd30_waits_for_ready_and_never_uses_stale_data_or_calibration() {
    crate::supervisor::shutdown::fixture("co2-read", |_, dir| {
        let d = dir.join("3-0061");
        driver_fixture(&d);
        let write = |attr: &str, data: &str| fs::write(d.join(attr), data).unwrap();
        let read = |attr: &str| fs::read_to_string(d.join(attr)).unwrap();
        write("scd30_enable_asc", "unchanged");
        write("scd30_set_recalibration", "unchanged");
        Scd30::start(&d).unwrap();
        assert_eq!(read("scd30_set_interval"), "2\n");
        assert_eq!(read("scd30_triggle_measure"), "1\n");
        let mut dev = Scd30::open(d.clone()).unwrap();
        write("scd30_co2", "0x441d0000\n");
        for status in ["0", "bad", "2"] {
            write("scd30_ready_status", status);
            assert!(dev.sample(Duration::ZERO).is_err());
            assert!(read("scd30_read_data").is_empty());
        }
        write("scd30_ready_status", "1\n");
        assert_eq!(dev.sample(Duration::ZERO).unwrap().ppm, 628.);
        assert_eq!(read("scd30_read_data"), "0\n");
        write("scd30_co2", "0x441e0000");
        assert_eq!(dev.sample(Duration::ZERO).unwrap().ppm, 632.);
        write("scd30_co2", "invalid");
        assert!(dev.sample(Duration::ZERO).is_err());
        assert_eq!(read("scd30_enable_asc"), "unchanged");
        assert_eq!(read("scd30_set_recalibration"), "unchanged");
    });
}

#[test]
fn scd30_calibration_requires_optional_driver_files_and_valid_readback() {
    crate::supervisor::shutdown::fixture("co2-reference", |_, dir| {
        driver_fixture(dir);
        let sensor = Sensor::Scd30(Scd30::open(dir.to_owned()).unwrap());
        let set = dir.join(Scd30::SET);
        let read = dir.join(Scd30::READ);
        assert!(!sensor.calibration_supported());
        fs::write(&set, "").unwrap();
        symlink(&set, &read).unwrap();
        assert!(!sensor.calibration_supported());
        fs::remove_file(&read).unwrap();
        fs::write(&read, "").unwrap();
        assert!(sensor.calibration_supported());
        let Sensor::Scd30(dev) = sensor else {
            unreachable!()
        };
        for bad in [
            "",
            "405",
            "other = 405",
            "recalibration = 399",
            "recalibration = 2001",
            "recalibration = 405 ppm",
        ] {
            fs::write(&read, bad).unwrap();
            assert!(dev.recalibrate().is_err());
            assert!(fs::read(&set).unwrap().is_empty());
        }
        fs::write(&read, "recalibration = 400\n").unwrap();
        assert!(!dev.recalibrate().unwrap());
        assert_eq!(fs::read_to_string(&set).unwrap(), "405\n");
    });
}

#[test]
fn scd30_only_applies_confirmed_fresh_air_run_on_stock_schedule() {
    use crate::live::calibration::{Phase, Request, Service, SETTLE};
    crate::supervisor::shutdown::fixture("co2-restore", |_, dir| {
        driver_fixture(dir);
        let set = dir.join(Scd30::SET);
        let read = dir.join(Scd30::READ);
        let asc = dir.join("scd30_enable_asc");
        fs::write(&set, "").unwrap();
        fs::write(&read, "recalibration = 405\n").unwrap();
        fs::write(&asc, "0").unwrap();
        let mut dev = Scd30::open(dir.to_owned()).unwrap();
        let mut service = Service::default();
        let run = |n| Request {
            calibrate: Some(n),
            abc: Some(true),
        };
        let mut now = Instant::now();
        assert_eq!(service.step(&mut dev, run(1), now).phase, Phase::Idle);
        let waiting = service.step(&mut dev, run(2), now);
        assert_eq!(waiting.phase, Phase::Waiting);
        assert_eq!((waiting.reference_ppm, waiting.duration_ms), (405, 300_000));
        assert_eq!(waiting.abc_hours, None);
        assert_eq!(
            service.step(&mut dev, Request::default(), now).phase,
            Phase::Idle
        );
        for (n, ppm, age, cause) in [(3, 435, 11, "no_reading"), (4, 1200, 0, "not_fresh_air")] {
            service.step(&mut dev, run(n), now);
            now += SETTLE;
            service.observe(
                now - Duration::from_secs(age),
                &Ok(Co2Reading {
                    raw_ppm: ppm,
                    ppm: ppm as f32,
                }),
            );
            assert_eq!(service.step(&mut dev, run(n), now).error, Some(cause));
        }
        for (n, result) in [(5, Phase::Finished), (6, Phase::Failed)] {
            service.step(&mut dev, run(n), now);
            now += Duration::from_secs(239);
            service.observe(
                now,
                &Ok(Co2Reading {
                    raw_ppm: 435,
                    ppm: 435.,
                }),
            );
            assert_eq!(service.step(&mut dev, run(n), now).phase, Phase::Waiting);
            assert!(fs::read(&set).unwrap().is_empty());
            now += Duration::from_secs(1);
            let applying = service.step(&mut dev, run(n), now);
            assert_eq!(
                (applying.phase, applying.remaining_ms),
                (Phase::Applying, 60_000)
            );
            assert_eq!(fs::read_to_string(&set).unwrap(), "405\n");
            fs::write(&set, "").unwrap();
            if result == Phase::Failed {
                fs::write(&read, "recalibration = 400\n").unwrap();
            }
            now += Duration::from_secs(60);
            assert_eq!(service.step(&mut dev, run(n), now).phase, result);
            assert_eq!(service.step(&mut dev, run(n), now).phase, result);
            assert!(fs::read(&set).unwrap().is_empty());
            assert_eq!(fs::read_to_string(&asc).unwrap(), "0");
        }
    });
}
