//! Exercise the real transport exclusively on a private pair of pseudo-terminals.
use air_service::{
    pm25, s8,
    uart::{Co2, Error, Particles},
};
use rustix::{
    fs::{open, Mode, OFlags},
    pty::{self, OpenptFlags},
    termios::tcgetattr,
};
use std::fs::File;
use std::io::{self, Read, Write};
use std::thread;
use std::time::Duration;

use air_service::simulation::frames::{CO2, PM};

fn pair() -> (File, File) {
    let master = pty::openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    pty::grantpt(&master).unwrap();
    pty::unlockpt(&master).unwrap();
    let name = pty::ptsname(&master, Vec::new()).unwrap();
    let slave = open(
        name.as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY,
        Mode::empty(),
    )
    .unwrap();
    (master.into(), slave.into())
}

#[test]
fn co2_fragmentation_error_and_recovery() {
    let (mut master, slave) = pair();
    let observer = slave.try_clone().unwrap();
    let before = tcgetattr(&observer).unwrap();
    let mut sensor = Co2::new(slave, s8::Correction::default()).unwrap();
    assert_eq!(tcgetattr(&observer).unwrap().output_speed(), 9600);
    let response = thread::spawn(move || {
        for attempt in 0..2 {
            let mut query = [0; 8];
            master.read_exact(&mut query).unwrap();
            assert_eq!(query, s8::READ_STATUS_AND_CO2);
            let mut frame = CO2;
            if attempt == 0 {
                frame[10] ^= 1;
            }
            master.write_all(&[0x01, 0xfe]).unwrap();
            for bytes in frame.chunks(2) {
                master.write_all(bytes).unwrap();
                thread::sleep(Duration::from_millis(2));
            }
        }
        master
    });
    assert!(matches!(
        sensor.sample(),
        Err(Error::Protocol(s8::Error::Checksum))
    ));
    assert_eq!(sensor.sample().unwrap().ppm, 747.0);
    let _master = response.join().unwrap();
    drop(sensor);
    assert_eq!(
        tcgetattr(&observer).unwrap().output_speed(),
        before.output_speed()
    );
}

#[test]
fn co2_timeout() {
    let (_master, slave) = pair();
    let mut sensor = Co2::new(slave, s8::Correction::default()).unwrap();
    assert!(
        matches!(sensor.sample_with_timeout(Duration::from_millis(40)), Err(Error::Port(e)) if e.kind()==io::ErrorKind::TimedOut)
    );
}

#[test]
fn passive_particles_skip_noise_and_recover() {
    let (mut master, slave) = pair();
    let mut sensor = Particles::new(slave).unwrap();
    let mut bad = PM;
    bad[16] ^= 1;
    master.write_all(&[3, 7, 0x5a]).unwrap();
    master.write_all(&bad).unwrap();
    master.write_all(&PM).unwrap();
    assert!(matches!(
        sensor.sample(),
        Err(Error::Particle(pm25::Error::Checksum))
    ));
    let reading = sensor.sample().unwrap();
    assert_eq!(reading.raw_ug_m3, 6.0);
    assert!((reading.corrected_ug_m3 - 8.5128).abs() < 0.0001);
    let mut fds = [rustix::event::PollFd::new(
        &master,
        rustix::event::PollFlags::IN,
    )];
    assert_eq!(
        rustix::event::poll(&mut fds, Some(&Default::default())).unwrap(),
        0
    );
}

#[test]
fn particles_invalid_length_or_sync() {
    for n in 0..60 {
        assert_eq!(pm25::decode(&PM[..n]), Err(pm25::Error::Frame));
    }
    let mut frame = PM;
    frame[0] = 0;
    assert_eq!(pm25::decode(&frame), Err(pm25::Error::Frame));
}

// Rebuild the checksum after changing only the concentration in a recorded frame.
fn particles_at(hundredths: i32) -> [u8; 60] {
    let mut frame = PM;
    let previous = u16::from_be_bytes([frame[58], frame[59]]);
    let contribution = |b: &[u8]| u16::from(b[0]).wrapping_add(u16::from_le_bytes([b[1], b[2]]));
    let bytes = hundredths.to_le_bytes();
    let checksum = previous
        .wrapping_sub(contribution(&frame[16..20]))
        .wrapping_add(contribution(&bytes));
    frame[16..20].copy_from_slice(&bytes);
    frame[58..].copy_from_slice(&checksum.to_be_bytes());
    frame
}

// Model the factory curve in f64, including its 100 possible additions,
// independently of the deterministic f32 path used for actual measurements.
// Only for simultaneous frames with K=1 and no extra user correction.
#[test]
fn particles_same_frame_factory_rounding_envelope() {
    let mut at_five = std::collections::BTreeSet::new();
    for raw in 0..=99_900 {
        let x = f64::from(raw) / 100.0;
        let reading = pm25::decode(&particles_at(raw)).unwrap();
        let rust = f64::from(reading.corrected_ug_m3);
        let (curve, last) = if x <= 287.0 {
            (1.423 * x - 0.0007 * x * x, 99)
        } else {
            (x + 63.0, 0)
        };
        assert!((rust - curve.min(999.0)).abs() <= 0.0001, "raw={raw}");
        for n in 0..=last {
            let extra = f64::from(n) / 100.0;
            let tenth = ((curve + extra).min(999.0) * 10.0).round() / 10.0;
            let snow = tenth.round();
            // Up to 0.05 + 0.5 from the two rounds, plus binary float error.
            assert!(((snow - rust) - extra).abs() <= 0.5501, "raw={raw}, n={n}");
            if raw == 500 {
                at_five.insert(snow as u16);
            }
        }
    }
    // The local capture at 13:00 had raw=5.00 and Snow.db recorded 8.
    assert_eq!(at_five.into_iter().collect::<Vec<_>>(), [7, 8]);
}

#[test]
fn particles_curve_boundary_zero_negative_and_saturation() {
    let value = |n| pm25::decode(&particles_at(n)).unwrap().corrected_ug_m3;
    assert_eq!(value(0), 0.0);
    assert_eq!(
        pm25::decode(&particles_at(-1)),
        Err(pm25::Error::InvalidReading)
    );
    assert!((value(28700) - 350.7427).abs() < 0.0001);
    assert!((value(28701) - 350.01).abs() < 0.0001);
    assert_eq!(value(100000), 999.0);
}

#[test]
fn particles_disconnect_inside_frame_returns_error() {
    let (mut master, slave) = pair();
    let mut receiver = Particles::new(slave).unwrap();
    master.write_all(&PM[..20]).unwrap();
    drop(master);
    assert!(matches!(receiver.sample(),Err(Error::Port(e)) if e.kind() != io::ErrorKind::TimedOut));
}

#[test]
fn co2_exception_bad_length_and_recovery() {
    let (mut master, slave) = pair();
    let mut sensor = Co2::new(slave, s8::Correction::default()).unwrap();
    let response = thread::spawn(move || {
        for bytes in [&[0xfe, 0x84, 2, 0xf2, 0xf1][..], &[0xfe, 4, 7], &CO2] {
            let mut query = [0; 8];
            master.read_exact(&mut query).unwrap();
            assert_eq!(query, s8::READ_STATUS_AND_CO2);
            master.write_all(bytes).unwrap();
        }
        master
    });
    assert!(matches!(
        sensor.sample(),
        Err(Error::Protocol(s8::Error::Exception(2)))
    ));
    assert!(matches!(
        sensor.sample(),
        Err(Error::Protocol(s8::Error::Frame))
    ));
    assert_eq!(sensor.sample().unwrap().ppm, 747.0);
    let _master = response.join().unwrap();
}

#[test]
fn pm_factor_precedes_curve_and_does_not_change_raw() {
    let calibration = pm25::Calibration::parse(" 1.5\n").unwrap();
    let result = calibration.decode(&particles_at(20000)).unwrap();
    assert_eq!(result.raw_ug_m3, 200.0);
    assert_eq!(result.corrected_ug_m3, 363.0);
    assert_eq!(pm25::Calibration::default().decode(&PM), pm25::decode(&PM));
    for text in ["", "0.39", "2.5", "NaN", "inf", "1 2"] {
        assert!(pm25::Calibration::parse(text).is_none());
    }
    // SnowApp converts to f32 before comparison with double 0.4.
    assert!(pm25::Calibration::parse("0.4").is_some());
}

#[test]
fn passive_port_uses_configured_factor() {
    let (mut master, slave) = pair();
    let mut receiver =
        Particles::with_calibration(slave, pm25::Calibration::parse("2").unwrap()).unwrap();
    master.write_all(&PM).unwrap();
    let sample = receiver.sample().unwrap();
    assert_eq!(sample.raw_ug_m3, 6.0);
    assert!((sample.corrected_ug_m3 - 16.9752).abs() < 0.0001);
}

#[test]
fn co2_register_write_echo_read_and_exception() {
    let (mut master, slave) = pair();
    let mut sensor = Co2::new(slave, s8::Correction::default()).unwrap();
    let calibrate = s8::write_register(s8::COMMAND, s8::BACKGROUND_CALIBRATION);
    let response = thread::spawn(move || {
        let mut query = [0; 8];
        master.read_exact(&mut query).unwrap();
        assert_eq!(query, calibrate);
        // Noise before the echo, split across writes.
        master.write_all(&[0x00, 0xfe]).unwrap();
        master.write_all(&query[..3]).unwrap();
        thread::sleep(Duration::from_millis(2));
        master.write_all(&query[3..]).unwrap();

        master.read_exact(&mut query).unwrap();
        assert_eq!(query, s8::read_register(s8::ACK));
        master
            .write_all(&[0xfe, 3, 2, 0, 0x20, 0xad, 0x88])
            .unwrap();

        master.read_exact(&mut query).unwrap();
        assert_eq!(query, s8::write_register(s8::ABC_PERIOD, 0));
        master.write_all(&[0xfe, 0x86, 2, 0xf3, 0x91]).unwrap();

        master.read_exact(&mut query).unwrap();
        assert_eq!(query, s8::read_register(s8::ABC_PERIOD));
        master.write_all(&[0xfe, 3, 4, 0, 0, 0, 0]).unwrap();
        master
    });
    sensor
        .write_register(s8::COMMAND, s8::BACKGROUND_CALIBRATION)
        .unwrap();
    assert_eq!(sensor.read_register(s8::ACK).unwrap(), s8::BACKGROUND_DONE);
    assert!(matches!(
        sensor.write_register(s8::ABC_PERIOD, 0),
        Err(Error::Protocol(s8::Error::Exception(2)))
    ));
    assert!(matches!(
        sensor.read_register(s8::ABC_PERIOD),
        Err(Error::Protocol(s8::Error::Frame))
    ));
    let _master = response.join().unwrap();
}
