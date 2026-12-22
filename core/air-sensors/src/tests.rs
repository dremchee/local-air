//! Pin today's values: stored files, MQTT and screens depend on them.
use super::*;

#[test]
fn keys_round_trip_and_stay_stable() {
    let keys = Sensor::ALL.map(Sensor::key);
    assert_eq!(keys, ["pm25", "tvoc", "co2", "humidity", "temperature"]);
    for sensor in Sensor::ALL {
        assert_eq!(Sensor::from_key(sensor.key()), Some(sensor));
        assert_eq!(Metric::from_key(sensor.key()), Some(Metric::Sensor(sensor)));
    }
    for index in Index::ALL {
        assert_eq!(Metric::from_key(index.key()), Some(Metric::Index(index)));
    }
    assert_eq!(Sensor::from_key("CO2"), None);
    assert_eq!(Metric::from_key("pm10"), None);
}

#[test]
fn limits_match_the_stock_grades() {
    assert_eq!(Sensor::Co2.bands(Standard::China), [1000., 2000., 3000.]);
    assert_eq!(Sensor::Pm25.bands(Standard::Us), [9., 35., 55., 125., 255.]);
    assert_eq!(Sensor::Pm25.bands(Standard::China), [35., 75., 115., 150., 250.]);
    assert_eq!(Sensor::Tvoc.bands(Standard::Us), [65., 220., 660., 2000.]);
    assert_eq!(Sensor::Humidity.bands(Standard::Us), [20., 40., 60., 85.]);
    assert_eq!(Sensor::Temperature.bands(Standard::Us), [20., 23., 26.5, 28.]);
    assert_eq!(Index::Poa.bands(), [80.]);
    assert_eq!(Index::Pmv.bands().len(), 6);
    for sensor in Sensor::ALL {
        for standard in [Standard::Us, Standard::China] {
            assert!(sensor.bands(standard).is_sorted());
        }
    }
}

#[test]
fn offsets_keep_their_version_1_limits() {
    let max = Sensor::ALL.map(Sensor::max_offset);
    assert_eq!(max, [999, 2187, 9999, 100, 60]);
    assert_eq!(Sensor::Tvoc.max_offset() as f64, tvoc::PPB_MAX);
    let percent: Vec<_> = Sensor::ALL.into_iter().filter(|s| s.percent_offset()).collect();
    assert_eq!(percent.len(), 4);
    assert!(!Sensor::Temperature.percent_offset());
}

#[test]
fn only_co2_has_a_subscript_and_indices_follow_their_inputs() {
    for sensor in Sensor::ALL {
        assert_eq!(sensor.formula().is_some(), sensor == Sensor::Co2);
    }
    assert_eq!(Sensor::Co2.formula(), Some(("CO", "2")));
    assert_eq!(Sensor::Co2.index(), Some(Index::Poa));
    assert_eq!(Sensor::Humidity.index(), Some(Index::Pmv));
    assert_eq!(Sensor::Temperature.index(), Some(Index::Pmv));
    assert_eq!(Sensor::Pm25.index(), None);
}

#[test]
fn home_assistant_sees_the_stored_units() {
    let co2 = Sensor::Co2.home_assistant();
    assert_eq!((co2.name, co2.device_class, co2.unit), ("CO₂", "carbon_dioxide", "ppm"));
    let tvoc = Sensor::Tvoc.home_assistant();
    assert_eq!(
        (tvoc.device_class, tvoc.unit),
        ("volatile_organic_compounds_parts", "ppb")
    );
    assert_eq!(Sensor::Pm25.home_assistant().unit, "μg/m³");
    assert_eq!(Sensor::Temperature.home_assistant().unit, "°C");
}

#[test]
fn tvoc_constants_survive_the_collectors_f32_arithmetic() {
    // The collector converts in f32. Narrowing these must give the same
    // numbers as the f32 literals it used before.
    assert_eq!(tvoc::PPB_MAX as f32, 2187_f32);
    assert_eq!(tvoc::PPB_PER_MG_M3 as f32, 218.77_f32);
    assert_eq!(tvoc::MG_M3_MIN as f32, 0.005_f32);
    assert_eq!(tvoc::MG_M3_MAX as f32, 9.999_f32);
}

#[test]
fn the_archive_format_never_changes_under_stored_files() {
    use archive::*;
    assert_eq!((ID, VERSION), (0x4c41_4831, 1));
    assert_eq!((STEP, TOLERANCE, QUARTERS), (900_000, 6000, 2976));
    assert_eq!(
        ORDER.map(Sensor::key),
        ["co2", "temperature", "humidity", "tvoc", "pm25"]
    );
}
