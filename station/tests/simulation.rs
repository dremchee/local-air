use air_service::{
    model::Status,
    simulation::{Scenario, Simulation},
};

#[test]
fn warm_replay_uses_wire_frames_and_paired_sht3x() {
    let mut sim = Simulation::new(Scenario::Warm, true);
    let s = sim.advance_to(0);
    assert_eq!(s.sensors.co2.value, Some(747.0));
    assert_eq!(s.sensors.pm25.raw, Some(6.0));
    assert_eq!(s.sensors.pm25.value, Some(8.5128));
    assert_eq!(s.sensors.temperature.value, Some(22.7));
    assert_eq!(s.sensors.humidity.value, Some(32.9));
    assert_eq!(s.sensors.tvoc.value, Some(291.479));
    let s = sim.advance_to(20_000).sensors;
    assert_eq!(
        (s.pm25.polls, s.co2.polls, s.tvoc.polls, s.temperature.polls),
        (21, 10, 11, 11)
    );
    assert_eq!(s.temperature.sampled_ms, s.humidity.sampled_ms);
    assert_ne!(s.co2.sampled_ms, s.temperature.sampled_ms);
}

#[test]
fn each_index_expires_and_recovers_with_its_source() {
    let mut sim = Simulation::new(Scenario::Faults, true);
    for (ms, pmv, poa) in [
        (0, Some(0), Some(85)),
        (8399, Some(0), Some(85)),
        (8400, Some(0), None),
        (14700, Some(0), None),
        (16800, Some(0), Some(85)),
        (38000, None, Some(85)),
        (44000, None, Some(85)),
        (46000, Some(0), Some(85)),
    ] {
        let x = sim.advance_to(ms).indices;
        assert_eq!((x.pmv, x.poa), (pmv, poa), "{ms} ms");
    }
    let mut sim = Simulation::new(Scenario::Power, false);
    for ms in [10_000, 20_000] {
        let x = sim.advance_to(ms).indices;
        assert_eq!((x.pmv, x.poa), (None, None));
    }
    let x = sim.advance_to(22_000).indices;
    assert_eq!((x.pmv, x.poa), (Some(0), None));
}

#[test]
fn corrupt_co2_does_not_block_other_sources() {
    let mut sim = Simulation::new(Scenario::Faults, true);
    let transient = sim.advance_to(4200).sensors.co2;
    assert_eq!(transient.sampled_ms, Some(2100));
    assert_eq!(transient.value, Some(747.0));
    assert_eq!(transient.error, Some("crc"));
    let stale = sim.advance_to(8400).sensors.co2;
    assert_eq!(stale.status, Status::Stale);
    assert_eq!((stale.value, stale.raw), (None, None));
    let s = sim.advance_to(14700).sensors;
    assert_eq!(s.co2.status, Status::Abnormal);
    assert_eq!(s.co2.failures, 6);
    assert_eq!(s.humidity.sampled_ms, Some(14000));
    assert_eq!(s.pm25.sampled_ms, Some(14000));
    assert_eq!(s.tvoc.status, Status::Collecting);
    let recovered = sim.advance_to(16800).sensors.co2;
    assert_eq!(recovered.status, Status::Collecting);
    assert_eq!((recovered.error, recovered.failures), (None, 0));
}

#[test]
fn pm_power_and_corruption_do_not_create_false_zeroes() {
    let mut sim = Simulation::new(Scenario::Faults, true);
    let off = sim.advance_to(18000).sensors.pm25;
    assert_eq!(off.status, Status::Disabled);
    assert!(!off.powered);
    assert_eq!((off.sampled_ms, off.value), (None, None));
    let starting = sim.advance_to(24000).sensors.pm25;
    assert_eq!(starting.polls, off.polls);
    assert!(starting.powered);
    assert_eq!(starting.status, Status::Preparing);
    assert_eq!(
        sim.advance_to(25000).sensors.pm25.status,
        Status::Collecting
    );
    let broken = sim.advance_to(32000).sensors.pm25;
    assert_eq!(
        (broken.status, broken.value, broken.error),
        (Status::Abnormal, None, Some("checksum"))
    );
    assert_eq!(
        sim.advance_to(33000).sensors.pm25.status,
        Status::Collecting
    );
}

#[test]
fn sht3x_and_tvoc_handle_bad_text_independently() {
    let mut sim = Simulation::new(Scenario::Faults, true);
    let s = sim.advance_to(44000).sensors;
    assert_eq!(s.temperature.status, Status::Abnormal);
    assert_eq!(s.humidity.status, Status::Abnormal);
    assert_eq!(s.tvoc.status, Status::Collecting);
    let s = sim.advance_to(56000).sensors;
    assert_eq!(s.tvoc.status, Status::Abnormal);
    assert_eq!(s.temperature.status, Status::Collecting);
    assert_eq!(s.humidity.status, Status::Collecting);
    assert_eq!(
        sim.advance_to(58000).sensors.tvoc.status,
        Status::Collecting
    );
}

#[test]
fn startup_duration_is_relative_to_power_on_and_only_visible_during_tvoc_startup() {
    for (scenario, start, duration) in [
        (Scenario::Cold, 0, 14_400_000),
        (Scenario::Restart, 0, 720_000),
        (Scenario::Power, 20_000, 720_000),
    ] {
        let mut sim = Simulation::new(scenario, false);
        for at in [start, start + duration / 2, start + duration - 1] {
            let frame = serde_json::to_value(sim.advance_to(at)).unwrap();
            let channels = &frame["sensors"];
            assert_eq!(channels["tvoc"]["startup_ms"], duration);
            assert_eq!(channels["tvoc"]["remaining_ms"], start + duration - at);
            assert!(channels["co2"].get("startup_ms").is_none());
        }
        let ready = serde_json::to_value(sim.advance_to(start + duration)).unwrap();
        assert!(ready["sensors"]["tvoc"].get("startup_ms").is_none());
    }
}

#[test]
fn tvoc_warmup_cannot_leak_a_reading() {
    for (scenario, deadline, status) in [
        (Scenario::Cold, 14400000, Status::Initializing),
        (Scenario::Restart, 720000, Status::Preparing),
    ] {
        let mut sim = Simulation::new(scenario, false);
        let s = sim.advance_to(deadline - 1).sensors;
        assert_eq!(
            (s.tvoc.status, s.tvoc.remaining_ms, s.tvoc.value),
            (status, 1, None)
        );
        assert_eq!(s.pm25.polls, 0);
        assert_eq!(s.co2.status, Status::Collecting);
        assert_eq!(
            sim.advance_to(deadline).sensors.tvoc.status,
            Status::Collecting
        );
    }
}

#[test]
fn skipped_ticks_and_api_poll_frequency_do_not_affect_replay() {
    let mut sim = Simulation::new(Scenario::Faults, true);
    for t in (0..150000).step_by(173) {
        sim.advance_to(t);
    }
    let expected = Simulation::new(Scenario::Faults, true).advance_to(150000);
    assert_eq!(sim.advance_to(150000), expected);
    assert_eq!(sim.advance_to(1000), expected);
}

#[test]
fn shared_power_loss_clears_history_of_current_samples_and_restarts_in_order() {
    let mut sim = Simulation::new(Scenario::Power, true);
    let before = sim.advance_to(9999).sensors;
    let off = sim.advance_to(10000).sensors;
    for r in [off.co2, off.pm25, off.temperature, off.humidity, off.tvoc] {
        assert!(!r.powered);
        assert_eq!(
            (r.status, r.value, r.raw, r.sampled_ms),
            (Status::Disabled, None, None, None)
        );
    }
    assert_eq!(off, sim.advance_to(19999).sensors);
    let start = sim.advance_to(20000).sensors;
    assert_eq!(start.co2.polls, before.co2.polls);
    assert_eq!(start.co2.status, Status::Preparing);
    assert_eq!(start.pm25.remaining_ms, 1000);
    assert_eq!(start.tvoc.remaining_ms, 720000);
    let s = sim.advance_to(22000).sensors;
    assert_eq!(s.pm25.sampled_ms, Some(22000));
    assert_eq!(s.temperature.sampled_ms, Some(22000));
    assert_eq!(s.co2.value, None);
    assert_eq!(sim.advance_to(22100).sensors.co2.sampled_ms, Some(22100));
    assert_eq!(
        sim.advance_to(740000),
        Simulation::new(Scenario::Power, true).advance_to(740000)
    );
    let s = Simulation::new(Scenario::Power, false)
        .advance_to(740000)
        .sensors;
    assert_eq!(s.pm25.status, Status::Disabled);
    assert_eq!(s.tvoc.status, Status::Collecting);
}

#[test]
fn full_virtual_day_keeps_quarter_hour_slots_during_cold_start_and_screen_sleep() {
    use air_service::history;
    let mut sim = Simulation::new(Scenario::Day, false);
    let start = sim.advance_to(0).device;
    assert!(!start.wifi && !start.charging && start.screen_on);
    assert_eq!(sim.advance_to(15_000).device.brightness, 40);
    assert!(!sim.advance_to(30_000).device.screen_on);
    let mut rows = [const { Vec::new() }; 5];
    for quarter in 1..=96 {
        let t = quarter * 900;
        let state = sim.advance_to(t * 1000);
        assert_eq!(state.device.screen_on, quarter == 48);
        assert_eq!(state.device.charging, quarter >= 48);
        assert_eq!(
            state.device.wifi,
            (4..24).contains(&quarter) || quarter >= 32
        );
        let s = state.sensors;
        for (data, r) in rows
            .iter_mut()
            .zip([s.co2, s.pm25, s.temperature, s.humidity, s.tvoc])
        {
            if let Some(value) = r.value {
                data.push((t, value));
            }
        }
    }
    let [co2, pm, temp, rh, tvoc] = rows.map(|r| history::day(86400, r));
    for channel in [co2, temp, rh] {
        assert!(channel.iter().all(Option::is_some));
    }
    assert!(pm.iter().all(Option::is_none));
    assert!(tvoc[..15].iter().all(Option::is_none));
    assert!(tvoc[15..].iter().all(Option::is_some));
    let fixed = Simulation::new(Scenario::Cold, false).advance_to(900_000);
    assert_ne!(temp[0], fixed.sensors.temperature.value);
    assert_eq!(
        sim.advance_to(86_400_000).sensors.co2.polls,
        86_400_000 / 2100
    );
}
