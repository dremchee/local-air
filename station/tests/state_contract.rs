//! The display accepts the real collector packet and the simulator's v1 packet.
use air_sensors::{
    state::{StationState, Status},
    Sensor,
};
use air_service::{
    live::Feed,
    simulation::{Scenario, Simulation},
};
use serde_json::json;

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
