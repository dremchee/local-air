use air_service::{trh, tvoc};
use std::io::ErrorKind;

const STATE: trh::DeviceState = trh::DeviceState {
    wifi: true,
    screen_on: true,
    brightness: 116,
    cpu_load: 0,
    charging: true,
    current_ma: 4190,
};

#[test]
fn invalid_samples_are_not_substituted() {
    for s in [
        "",
        "24755",
        "a,0",
        "0,b",
        "1,2,3",
        "0,-1",
        "20000,100001",
        "0,0\n1,2",
    ] {
        assert_eq!(trh::decode(s).unwrap_err().kind(), ErrorKind::InvalidData);
    }
    for s in [
        "",
        "co2_eq 400",
        "tvoc",
        "tvoc -1",
        "tvoc NaN",
        "tvoc inf",
        "tvoc 99999",
        "tvoc 123 x",
        "tvoc 1\ntvoc 2",
    ] {
        assert_eq!(
            tvoc::Correction::default().decode(s).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }
}

#[test]
fn tvoc_curve_and_display() {
    let decode = |s| tvoc::Correction::default().decode(s).unwrap();
    let value = decode("tvoc 557.0000000\nco2_eq 400.0000000\n");
    assert_eq!(value.raw_ppb, 557.0);
    assert!((value.ppb - 298.53).abs() < 0.01);
    assert_eq!(format!("{:.3}", value.mg_m3()), "1.365");
    assert_eq!(decode("tvoc 0").mg_m3(), 0.005);
    assert_eq!(decode("tvoc 272.5").ppb, 218.0);
    assert!((decode("tvoc 273").ppb - 208.998).abs() < 0.001);
    assert_eq!(decode("tvoc 40000").mg_m3(), 9.999);
    let mut correction = tvoc::Correction {
        offset_ppb: -100,
        percent: 10,
    };
    assert_eq!(correction.decode("tvoc 125").unwrap().ppb, 110.0);
    correction.percent = 0;
    assert_eq!(correction.decode("tvoc 100").unwrap().ppb, 0.0);
}

#[test]
fn replay_thermal_log_and_paired_humidity() {
    // temp_fix.ini at 13:04:18 MSK, followed by 62 readings at 2 s intervals.
    let mut filter = trh::Filter::new(trh::Heat {
        basic: 1.5000000000004,
        wifi: 0.07178606032667469,
        brightness: 0.11711649201909946,
        battery: -0.07542557666893265,
        charging: 0.7000059650494479,
        ..Default::default()
    });
    // Tenths of a degree above 24 C in tempFix.log.
    let raw = b"88788888877888888787878778787887788877888888888888888888888888";
    // First complete window ends at 13:04:58.
    let expected = [
        22.5612, 22.5611, 22.5561, 22.5611, 22.5561, 22.551, 22.551, 22.546, 22.5459, 22.5409,
        22.5459, 22.5508, 22.5458, 22.5408, 22.5407, 22.5407, 22.5407, 22.5356, 22.5356, 22.5356,
        22.5405, 22.5405, 22.5455, 22.5454, 22.5504, 22.5554, 22.5553, 22.5603, 22.5603, 22.5653,
        22.5652, 22.5652, 22.5702, 22.5751, 22.5751, 22.5751, 22.575, 22.58, 22.585, 22.5849,
        22.5849, 22.5849, 22.5848,
    ];
    // Complete sysfs reads with the corresponding debug output.
    let pairs = [
        (40, "24755,28985\n", 22.5, 33.2),
        (41, "24755,28953\n", 22.5, 33.2),
        (43, "24755,28953\n", 22.6, 33.2),
        (44, "24769,28968\n", 22.6, 33.2),
        (46, "24785,28971\n", 22.6, 33.2),
        (47, "24785,28845\n", 22.6, 33.0),
        (48, "24755,28872\n", 22.6, 33.1),
        (49, "24755,28826\n", 22.6, 32.9),
    ];
    assert_eq!(raw.len(), expected.len() + 19);
    for (i, digit) in raw.iter().enumerate() {
        let pair = pairs.iter().find(|p| p.0 == i);
        let sample = match pair {
            Some(p) => trh::decode(p.1).unwrap(),
            None => trh::Sample {
                milli_celsius: 24000 + i32::from(digit - b'0') * 100,
                milli_percent: 0,
            },
        };
        let value = filter.update(sample, STATE);
        if i >= 19 {
            assert!(
                (value.filtered_celsius - expected[i - 19]).abs() < 0.00006,
                "sample {i}, {value:?}"
            );
        }
        if let Some((_, _, t, h)) = pair {
            assert_eq!(
                (value.celsius, value.relative_percent),
                (*t, *h),
                "sample {i}"
            );
        }
    }
    let heat = filter.heat();
    assert!((heat.wifi - 0.07288926317364984).abs() < 1e-12);
    assert!((heat.brightness - 0.11750165268122173).abs() < 1e-12);
    assert!((heat.battery + 0.07492577820057342).abs() < 1e-12);
}

#[test]
fn cgs1_heat_decays_through_sleep_and_wake() {
    // /health, 2026-12-16. The LCD input goes to zero when blanked,
    // while heat already accumulated in the enclosure must decay gradually.
    let mut filter = trh::Filter::new(trh::Heat {
        basic: 1.5000000000003997,
        wifi: 0.07623475068453513,
        brightness: 0.09893669697586877,
        battery: -0.07091390772900358,
        charging: 0.7000203514093478,
        ..Default::default()
    });
    let sample = trh::decode("24755,28985").unwrap();
    let off = trh::DeviceState {
        screen_on: false,
        brightness: 0,
        current_ma: 4189,
        ..STATE
    };
    filter.update(sample, off);
    assert!((filter.heat().brightness - 0.09888314293497295).abs() < 1e-12);

    // Skip the brief power-button changes between polls 1345 and 1348.
    // Start the stable wake interval from its own measured state.
    let mut filter = trh::Filter::new(trh::Heat {
        wifi: 0.07630592506175933,
        battery: -0.07088166266652879,
        brightness: 0.09872569405473927,
        ..filter.heat()
    });
    let awake = trh::DeviceState {
        screen_on: true,
        brightness: 30,
        ..off
    };
    for _ in 1348..1388 {
        filter.update(sample, awake);
    }
    let heat = filter.heat();
    assert!((heat.brightness - 0.09664779726798187).abs() < 1e-12);
    assert!((heat.wifi - 0.07701766883400137).abs() < 1e-12);
    assert!((heat.battery + 0.0705592120417809).abs() < 1e-12);
    assert!((heat.charging - 0.7000203514093478).abs() < 1e-12);
}

#[test]
fn cold_filter_uses_available_samples_and_limits_output() {
    let mut filter = trh::Filter::default();
    let sample = trh::decode("-5500,99500").unwrap();
    let value = filter.update(sample, STATE);
    assert_eq!(value.celsius, -5.4);
    let mut state = STATE;
    state.screen_on = false;
    state.charging = false;
    state.current_ma = 0;
    state.wifi = false;
    let heat = filter.heat();
    let value = filter.update(trh::decode("55000,100000").unwrap(), state);
    assert_eq!(value.relative_percent, 100.0);
    assert!(filter.heat().brightness < heat.brightness);
    assert!(filter.heat().battery < heat.battery);
    assert!(filter.heat().charging < heat.charging);
    assert!(filter.heat().wifi < heat.wifi);
}

#[test]
fn sysfs_readers_reopen_and_recover_after_missing_or_bad_data() -> std::io::Result<()> {
    use std::fs;
    let bus = std::env::temp_dir().join(format!("local-air-i2c-{}", std::process::id()));
    fs::create_dir(&bus)?;
    let result = std::panic::catch_unwind(|| -> std::io::Result<()> {
        fs::create_dir(bus.join("3-0044"))?;
        fs::create_dir(bus.join("3-0058"))?;
        let temp = bus.join("3-0044/temper_humidy");
        let voc = bus.join("3-0058/iaq_measure");
        let correction = tvoc::Correction::default();
        assert_eq!(trh::read(&bus).unwrap_err().kind(), ErrorKind::NotFound);
        assert_eq!(
            correction.read(&bus).unwrap_err().kind(),
            ErrorKind::NotFound
        );
        fs::write(&temp, "24755,")?;
        fs::write(&voc, "co2_eq 400.0000000\n")?;
        assert_eq!(trh::read(&bus).unwrap_err().kind(), ErrorKind::InvalidData);
        assert_eq!(
            correction.read(&bus).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        fs::write(temp, "24755,28985\n")?;
        fs::write(voc, "tvoc 557.0000000\nco2_eq 400.0000000\n")?;
        assert_eq!(
            trh::read(&bus)?,
            trh::Sample {
                milli_celsius: 24755,
                milli_percent: 28985
            }
        );
        assert_eq!(correction.read(&bus)?.raw_ppb, 557.0);
        Ok(())
    });
    fs::remove_dir_all(&bus)?;
    result.unwrap()
}

#[test]
fn replay_snow_db_quarter_hour() {
    // Seed from temp_fix.ini at 13:12:34 MSK. Only the last 20 temperatures
    // contribute to the mean, but the heat model needs every update.
    let mut filter = trh::Filter::new(trh::Heat {
        basic: 1.5000000000004,
        wifi: 0.07569835512635344,
        brightness: 0.11865713466758854,
        battery: -0.07342638279549571,
        charging: 0.7000059650494479,
        ..Default::default()
    });
    for i in 0..71 {
        // tempFix.log shows 25.0 at 13:14:40 and 13:14:46, otherwise 24.9.
        let prior = trh::Sample {
            milli_celsius: if matches!(i, 62 | 65) { 25000 } else { 24900 },
            milli_percent: 0, // only temperature contributes to filter state
        };
        filter.update(prior, STATE);
    }
    // Last completed readings before SnowApp saved timeStamp 1797329700.
    let trh = filter.update(trh::decode("24910,28807\n").unwrap(), STATE);
    let voc = tvoc::Correction::default()
        .decode("tvoc 531.0000000\nco2_eq 400.0000000\n")
        .unwrap();
    assert!((trh.filtered_celsius - 22.6871).abs() < 0.00006);
    assert_eq!(trh.celsius, 22.7);
    assert_eq!(trh.relative_percent, 32.9);
    assert_eq!(voc.ppb, 291.479);
}
