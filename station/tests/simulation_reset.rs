use air_service::simulation::reset::{Decision::*, Interactive, Sensor::*};
use air_service::{
    model::{Reading, Status},
    simulation::{reset::Phase, Scenario, Simulation},
};

fn empty(r: Reading, remaining: u64) {
    assert_eq!(r.status, Status::Initializing);
    assert!(r.powered);
    assert_eq!(r.remaining_ms, remaining);
    assert_eq!(
        (r.raw, r.value, r.age_ms, r.sampled_ms),
        (None, None, None, None)
    );
}

#[test]
fn cancelling_either_dialog_keeps_the_exact_warm_replay() {
    let mut warm = Simulation::new(Scenario::Warm, true);
    let mut sim = Simulation::new(Scenario::Reset, true);
    use Phase::*;
    for (at, co2, tvoc) in [
        (0, Idle, Idle),
        (1_000, Confirm, Idle),
        (6_000, Cancelled, Idle),
        (7_000, Cancelled, Confirm),
        (12_000, Cancelled, Cancelled),
        (25_000, Confirm, Cancelled),
        (29_999, Confirm, Cancelled),
    ] {
        let reference = warm.advance_to(at);
        let s = sim.advance_to(at);
        let report = s.reset.unwrap();
        assert_eq!((report.co2.phase, report.tvoc.phase), (co2, tvoc));
        assert_eq!(s.sensors, reference.sensors);
        assert!(serde_json::to_value(reference)
            .unwrap()
            .get("reset")
            .is_none());
    }
}

#[test]
fn deadlines_and_fresh_measurements_do_not_override_the_result_of_restore() {
    let mut sim = Simulation::new(Scenario::Reset, true);
    for (start, decision, error) in [
        (30_000, 252_200, Some("timeout")),
        (350_000, 246_300, Some("rejected")),
        (660_000, 246_300, None),
    ] {
        let before = sim.advance_to(start - 1).sensors;
        assert_eq!(before.co2.status, Status::Collecting);
        let initial = sim.advance_to(start);
        empty(initial.sensors.co2, 300_000);
        assert_eq!(initial.reset.unwrap().co2.phase, Phase::Initializing);
        assert_eq!(
            sim.advance_to(start + decision - 1)
                .reset
                .unwrap()
                .co2
                .error,
            None
        );
        let reply = sim.advance_to(start + decision);
        assert_eq!(reply.reset.unwrap().co2.error, error);
        empty(reply.sensors.co2, 300_000 - decision);
        let last = sim.advance_to(start + 299_999);
        empty(last.sensors.co2, 1);
        assert_eq!(last.sensors.co2.polls, before.co2.polls);
        assert!(last.sensors.temperature.polls > before.temperature.polls);
        assert!(last.sensors.pm25.polls > before.pm25.polls);
        let after = sim.advance_to(start + 300_000);
        assert_eq!(after.sensors.co2.status, Status::Collecting);
        assert_eq!(after.sensors.co2.sampled_ms, Some(start + 300_000));
        assert_eq!(after.sensors.co2.polls, before.co2.polls + 1);
        let p = after.reset.unwrap().co2;
        assert_eq!(p.error, error);
        assert_eq!(
            p.phase,
            if error.is_some() {
                Phase::Failed
            } else {
                Phase::Finished
            }
        );
    }
}

#[test]
fn failed_tvoc_save_hides_measurements_past_zero_and_recovers_without_reboot() {
    let mut sim = Simulation::new(Scenario::Reset, false);
    let before = sim.advance_to(399_999);
    assert_eq!(before.sensors.tvoc.status, Status::Collecting);
    assert_eq!(before.reset.unwrap().tvoc.phase, Phase::Confirm);
    for at in [400_000, 900_000, 1_300_000, 13_900_000, 14_799_999] {
        let state = sim.advance_to(at);
        empty(state.sensors.tvoc, 14_800_000 - at);
        assert_eq!(state.reset.unwrap().tvoc.phase, Phase::Initializing);
    }
    for at in [14_800_000, 18_399_999] {
        let state = sim.advance_to(at);
        empty(state.sensors.tvoc, 0);
        let p = state.reset.unwrap().tvoc;
        assert_eq!(p.phase, Phase::Failed);
        assert_eq!(p.error, Some("baseline_save"));
        assert_eq!(state.sensors.co2.status, Status::Collecting);
        assert_eq!(state.sensors.pm25.status, Status::Disabled);
    }
    let recovered = sim.advance_to(18_400_000);
    assert_eq!(recovered.sensors.tvoc.sampled_ms, Some(18_400_000));
    assert_eq!(recovered.reset.unwrap().tvoc.phase, Phase::Finished);
    assert_eq!(recovered.reset.unwrap().tvoc.error, None);
}

#[test]
fn jumping_across_both_procedures_matches_stepping_and_never_resets_the_other_channels() {
    let mut stepped = Simulation::new(Scenario::Reset, true);
    let mut warm = Simulation::new(Scenario::Warm, true);
    for at in [
        0, 30_000, 36_000, 350_000, 400_000, 660_000, 900_000, 960_000, 14_800_000, 18_400_000,
    ] {
        let s = stepped.advance_to(at);
        assert_eq!(s, stepped.advance_to(at));
        assert_eq!(s, Simulation::new(Scenario::Reset, true).advance_to(at));
        let other = warm.advance_to(at).sensors;
        assert_eq!(s.sensors.temperature, other.temperature);
        assert_eq!(s.sensors.humidity, other.humidity);
        assert_eq!(s.sensors.pm25, other.pm25);
        if at < 400_000 {
            assert_eq!(s.sensors.tvoc, other.tvoc);
        }
    }
}

#[test]
fn interactive_dialog_is_exclusive_and_cancel_preserves_warm_samples() {
    let mut sim = Interactive::new();
    let mut warm = Simulation::new(Scenario::Warm, true);
    assert!(!sim.decide(Co2, Confirm));
    assert!(!sim.decide(Tvoc, Cancel));
    assert!(sim.decide(Co2, Open));
    assert!(!sim.decide(Co2, Open));
    assert!(!sim.decide(Tvoc, Open));
    assert!(!sim.decide(Tvoc, Confirm));
    assert!(!sim.decide(Tvoc, Cancel));
    let before = sim.advance_to(350_000);
    assert_eq!(before.sensors, warm.advance_to(350_000).sensors);
    let json = serde_json::to_value(before).unwrap();
    assert_eq!(json["scenario"], "reset");
    assert_eq!(json["simulated"], true);
    assert_eq!(json["reset"]["co2"]["phase"], "confirm");
    assert_eq!(json["reset"]["tvoc"]["phase"], "idle");
    assert!(sim.decide(Co2, Cancel));
    assert!(!sim.decide(Co2, Confirm));
    assert!(sim.decide(Tvoc, Open));
    assert!(sim.decide(Tvoc, Cancel));
    for at in [350_000, 400_000, 660_000, 960_000] {
        let snapshot = sim.advance_to(at);
        let report = snapshot.reset.unwrap();
        assert_eq!(report.co2.phase, Phase::Cancelled);
        assert_eq!(report.tvoc.phase, Phase::Cancelled);
        assert_eq!(snapshot.sensors, warm.advance_to(at).sensors);
    }
}

#[test]
fn interactive_confirmations_restart_independent_channels_at_decision_time() {
    let mut sim = Interactive::new();
    assert!(sim.decide(Tvoc, Open));
    let before = sim.advance_to(1234);
    assert!(sim.decide(Tvoc, Confirm));
    let started = sim.advance_to(0);
    assert_eq!(started.now_ms, 1234);
    empty(started.sensors.tvoc, 14_400_000);
    assert_eq!(started.sensors.co2, before.sensors.co2);
    assert!(sim.decide(Co2, Open));
    let at = 5678;
    let polls = sim.advance_to(at).sensors.co2.polls;
    assert!(sim.decide(Co2, Confirm));
    for sensor in [Co2, Tvoc] {
        for choice in [Open, Confirm, Cancel] {
            assert!(!sim.decide(sensor, choice));
        }
    }
    let end = 1234 + 14_400_000;
    for elapsed in [0, 246_300, 299_999] {
        let s = sim.advance_to(at + elapsed);
        empty(s.sensors.co2, 300_000 - elapsed);
        empty(s.sensors.tvoc, end - s.now_ms);
        assert_eq!(s.sensors.co2.polls, polls);
        assert_eq!(s.reset.unwrap().co2.phase, Phase::Initializing);
        assert_eq!(s.reset.unwrap().tvoc.phase, Phase::Initializing);
    }
    let s = sim.advance_to(at + 300_000);
    assert_eq!(s.sensors.co2.sampled_ms, Some(s.now_ms));
    assert_eq!(s.sensors.co2.polls, polls + 1);
    assert_eq!(s.reset.unwrap().co2.phase, Phase::Finished);
    assert!(sim.decide(Co2, Open));
    assert!(sim.decide(Co2, Cancel));
    empty(sim.advance_to(end - 1).sensors.tvoc, 1);
    let s = sim.advance_to(end);
    assert_eq!(s.sensors.tvoc.sampled_ms, Some(end));
    assert_eq!(s.sensors.tvoc.polls, before.sensors.tvoc.polls + 1);
    assert_eq!(s.reset.unwrap().tvoc.phase, Phase::Finished);
    assert_eq!(s.reset.unwrap().tvoc.error, None);
    assert_eq!(s.sensors.pm25.status, Status::Collecting);
}
