//! The display accepts the real collector packet and the simulator's v1 packet.
use air_sensors::{
    state::{StationState, Status},
    Sensor,
};
use air_service::{
    live::Feed,
    simulation::{Scenario, Simulation},
};
use serde_json::{json, Value};

#[test]
fn physical_and_simulated_packets_share_the_reading_contract() {
    let physical = Feed::default().snapshot();
    let packet = serde_json::to_value(physical).unwrap();
    let state = StationState::decode(&packet).unwrap();
    assert!(state.direct());
    assert_eq!(state.station_cycle(), Some(physical.cycle));
    assert!(!state.simulated());
    assert!(state.history_display);
    for sensor in Sensor::ALL {
        let actual = state.sensors.get(sensor);
        let expected = physical.sensors.get(sensor);
        assert_eq!(actual.status, Some(expected.status));
        assert_eq!(actual.polls, Some(expected.polls));
        assert_eq!(expected.unit, sensor.unit());
        assert_eq!(actual.age_ms, expected.age_ms);
    }

    let mut simulator = Simulation::new(Scenario::Warm, true);
    let simulated = simulator.advance_to(120_000);
    let packet = serde_json::to_value(simulated).unwrap();
    let state = StationState::decode(&packet).unwrap();
    assert!(state.simulated());
    assert!(!state.direct());
    for sensor in Sensor::ALL {
        let actual = state.sensors.get(sensor);
        let expected = simulated.sensors.get(sensor);
        assert_eq!(actual.status, Some(expected.status));
        assert_eq!(actual.polls, Some(expected.polls));
        assert_eq!(expected.unit, sensor.unit());
        assert_eq!(actual.age_ms, expected.age_ms);
    }
}

#[test]
fn old_states_and_missing_channels_remain_usable() {
    let packet = json!({"version":1,"now_ms":1,"source":"direct","simulated":false,
        "sensors":{"co2":{"status":"collecting","value":650,"polls":12},
            "tvoc":{"status":"preparing","remaining_ms":123,"startup_ms":null},
            "pm25":{"status":"future_status","value":"invalid"}}});
    let state = StationState::decode(&packet).unwrap();
    assert!(state.direct());
    assert_eq!(state.station_cycle(), Some(12));
    assert_eq!(state.clock_available, None);
    assert_eq!(state.indices, None);
    assert_eq!(state.sensors.co2.value, Some(650.));
    assert_eq!(state.sensors.temperature.status, None);
    assert_eq!(state.sensors.pm25.status, Some(Status::Abnormal));
    assert_eq!(state.sensors.pm25.value, None);
    assert_eq!(state.sensors.tvoc.startup_ms, Some(None));
    assert_eq!(state.sensors.co2.startup_ms, None);
    assert!(StationState::decode(&json!({"version":2,"now_ms":1,"sensors":{}})).is_err());
    assert!(StationState::decode(&json!({"version":1,"sensors":{}})).is_err());
}

const REQUIRED: [&str; 3] = ["version", "now_ms", "sensors"];

fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<_> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

fn simulated(at: u64) -> Value {
    serde_json::to_value(Simulation::new(Scenario::Warm, true).advance_to(at)).unwrap()
}

/// Installed panels, integrations and add-ons read these names. Add a field
/// if needed, but never rename or remove one in version 1.
#[test]
fn version_1_field_names_are_fixed() {
    let packet = serde_json::to_value(Feed::default().snapshot()).unwrap();
    assert_eq!(
        keys(&packet),
        [
            "clock_available",
            "clock_trusted",
            "cycle",
            "history_day_offset",
            "history_day_starts",
            "history_display",
            "indices",
            "now_ms",
            "sensors",
            "simulated",
            "source",
            "version",
        ]
    );
    assert_eq!(keys(&packet["indices"]), ["pmv", "poa"]);
    for packet in [packet, simulated(20_000)] {
        assert_eq!(
            keys(&packet["sensors"]),
            ["co2", "humidity", "pm25", "temperature", "tvoc"]
        );
        for sensor in Sensor::ALL {
            assert_eq!(
                keys(&packet["sensors"][sensor.key()]),
                [
                    "age_ms",
                    "error",
                    "failures",
                    "period_ms",
                    "polls",
                    "powered",
                    "raw",
                    "remaining_ms",
                    "sampled_ms",
                    "stale_after_ms",
                    "status",
                    "unit",
                    "value",
                ]
            );
        }
    }
}

/// A client may trust any number it receives: the collector already removed
/// numbers of a switched off, failed or expired channel.
#[test]
fn a_published_number_is_always_powered_collecting_and_fresh() {
    for scenario in [
        Scenario::Warm,
        Scenario::Restart,
        Scenario::Cold,
        Scenario::Faults,
        Scenario::Power,
    ] {
        let mut simulation = Simulation::new(scenario, true);
        for at in (0..=90_000).step_by(500) {
            let sensors = simulation.advance_to(at).sensors;
            for sensor in Sensor::ALL {
                let r = sensors.get(sensor);
                let context = format!("{scenario:?} {} at {at} ms", sensor.key());
                assert_eq!(r.value, r.fresh_value(r.age_ms), "{context}");
                assert_eq!(r.value.is_some(), r.raw.is_some(), "{context}");
            }
        }
    }
}

/// A trial panel can be older than the collector.
#[test]
fn an_older_panel_ignores_fields_of_a_newer_collector() {
    let packet = simulated(20_000);
    let expected = StationState::decode(&packet).unwrap();
    let mut newer = packet;
    newer["future"] = json!({"nested": [1, 2]});
    newer["indices"]["future"] = json!(1);
    newer["sensors"]["pm10"] = json!({"status": "collecting", "value": 5});
    for sensor in Sensor::ALL {
        newer["sensors"][sensor.key()]["future"] = json!("text");
    }
    assert_eq!(StationState::decode(&newer).unwrap(), expected);
}

/// A trial panel can also be newer. Only the envelope is mandatory.
#[test]
fn a_newer_panel_accepts_a_collector_without_optional_fields() {
    let packet = simulated(20_000);
    let full = StationState::decode(&packet).unwrap();
    for key in keys(&packet) {
        let mut older = packet.clone();
        older.as_object_mut().unwrap().remove(key);
        let decoded = StationState::decode(&older);
        assert_eq!(decoded.is_err(), REQUIRED.contains(&key), "{key}");
        if let Ok(state) = decoded {
            assert_eq!(state.sensors, full.sensors, "{key}");
        }
    }
    for key in keys(&packet["sensors"]["co2"]) {
        let mut older = packet.clone();
        older["sensors"]["co2"].as_object_mut().unwrap().remove(key);
        let state = StationState::decode(&older).unwrap();
        assert_eq!(state.sensors.co2.value.is_none(), key == "value", "{key}");
        for sensor in Sensor::ALL.into_iter().filter(|s| *s != Sensor::Co2) {
            assert_eq!(state.sensors.get(sensor), full.sensors.get(sensor));
        }
    }
    for key in keys(&packet["sensors"]) {
        let mut older = packet.clone();
        older["sensors"].as_object_mut().unwrap().remove(key);
        let state = StationState::decode(&older).unwrap();
        let missing = state.sensors.get(Sensor::from_key(key).unwrap());
        assert_eq!((missing.status, missing.value), (None, None), "{key}");
    }
}
