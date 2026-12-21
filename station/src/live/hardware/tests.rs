use super::*;
use crate::supervisor::shutdown::fixture;
use device_paths::vendor::SCD30_ATTRS;
use std::os::unix::fs::symlink;

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A complete virtual sensor board. No real device path is opened.
pub(in crate::live) fn board(root: &Path, kind: Co2) -> Board {
    let board = Board {
        root: root.to_owned(),
    };
    let selector = match kind {
        Co2::Scd30 => 1,
        Co2::S8 => 2,
    };
    put(
        &board.at(SETTINGS),
        &format!("[sensors]\nco2_type={selector}\n"),
    );
    put(&board.bus().join(CLIMATE).join("name"), "sht3x_sensor\n");
    put(&board.bus().join(VOC).join("name"), "voc_sgpc10\n");
    put(&board.at(SENSOR_POWER), "0\n");
    match kind {
        Co2::S8 => {
            put(&board.at(CO2_POWER), "0\n");
            put(&board.at(CO2_PORT), "");
        }
        Co2::Scd30 => {
            let driver = Co2::driver(&board.bus());
            put(&driver.join("name"), "co2_scd30\n");
            for attr in SCD30_ATTRS {
                put(&driver.join(attr), "");
            }
        }
    }
    board
}

#[test]
fn both_profiles_are_detected_with_their_calibration_support() {
    fixture("hardware-s8", |_, dir| {
        let s8 = board(dir, Co2::S8);
        let expected = Hardware {
            co2: Co2::S8,
            co2_calibration: true,
        };
        assert_eq!(s8.detect().unwrap(), expected);
        assert!(s8.co2_ready().unwrap());
        // The 3-0061 entry exists on S8 boards too.
        put(&Co2::driver(&s8.bus()).join("name"), "co2_scd30\n");
        assert_eq!(s8.detect().unwrap(), expected);
        fs::remove_file(s8.at(CO2_PORT)).unwrap();
        assert!(!s8.co2_ready().unwrap());
        assert!(!s8.port_present(Co2::S8).unwrap());
    });
    fixture("hardware-scd30", |_, dir| {
        // Neither the S8 power node nor its UART exists here.
        let early = board(dir, Co2::Scd30);
        let detected = |co2_calibration| Hardware {
            co2: Co2::Scd30,
            co2_calibration,
        };
        assert_eq!(early.detect().unwrap(), detected(false));
        assert!(early.co2_ready().unwrap());
        let driver = Co2::driver(&early.bus());
        // One of the two files is not enough, and a link is not a driver file.
        put(&driver.join("scd30_set_recalibration"), "");
        assert_eq!(early.detect().unwrap(), detected(false));
        let read = driver.join("scd30_read_recalibration");
        symlink(driver.join("name"), &read).unwrap();
        assert_eq!(early.detect().unwrap(), detected(false));
        fs::remove_file(&read).unwrap();
        put(&read, "");
        assert_eq!(early.detect().unwrap(), detected(true));
    });
}

#[test]
fn unknown_ambiguous_and_conflicting_boards_are_refused() {
    fixture("hardware-refused", |_, dir| {
        let s8 = board(&dir.join("s8"), Co2::S8);
        let early = board(&dir.join("early"), Co2::Scd30);
        for ini in ["", "co2_type=3", "co2_type=1\nco2_type=2"] {
            put(&s8.at(SETTINGS), ini);
            assert!(s8.configured().is_err(), "{ini:?}");
            assert!(s8.co2_ready().is_err(), "{ini:?}");
            assert!(s8.detect().is_err(), "{ini:?}");
        }
        // The selector never overrides the bound driver, in either direction.
        put(&s8.at(SETTINGS), "co2_type=1");
        assert!(s8.detect().is_err());
        assert!(!s8.co2_ready().unwrap());
        put(&early.at(SETTINGS), "co2_type=2");
        assert_eq!(
            early.detect().unwrap_err().to_string(),
            "conflicting CO2 profiles"
        );
    });
}

#[test]
fn the_rest_of_the_sensor_board_must_match() {
    for kind in [Co2::S8, Co2::Scd30] {
        fixture("hardware-board", |_, dir| {
            let board = board(dir, kind);
            for sensor in [CLIMATE, VOC] {
                let name = board.bus().join(sensor).join("name");
                let good = fs::read_to_string(&name).unwrap();
                put(&name, "another\n");
                assert!(board.verify(kind).is_err(), "{sensor}");
                put(&name, &good);
            }
            assert!(board.verify(kind).is_ok());
            if kind == Co2::S8 {
                fs::remove_file(board.at(CO2_POWER)).unwrap();
                assert!(board.verify(kind).is_err());
                put(&board.at(CO2_POWER), "");
            }
            fs::remove_file(board.at(SENSOR_POWER)).unwrap();
            assert!(board.verify(kind).is_err());
        });
    }
}
