use super::*;
use crate::{
    model::Status,
    simulation::{Scenario, Simulation},
};

fn collect(sent: &mut Sent, snapshot: Snapshot) -> Vec<(String, bool, String)> {
    let mut messages = Vec::new();
    sent.update(
        &Link::new(1883, "test", false).unwrap(),
        snapshot,
        false,
        |topic, retain, data| {
            messages.push((topic, retain, String::from_utf8(data).unwrap()));
            Ok(())
        },
    )
    .unwrap();
    messages
}

#[test]
fn live_values_without_confirmed_time_go_offline_until_a_dated_sample() {
    let link = Link::station(std::net::Ipv4Addr::LOCALHOST, 1883, "clock", false, None).unwrap();
    let mut sent = Sent::default();
    let mut send = |at, sampled| {
        let mut s = crate::live::Feed::default().snapshot();
        s.now_ms = at;
        s.clock_trusted = sampled;
        let co2 = &mut s.sensors.co2;
        co2.value = Some(745.);
        co2.status = Status::Collecting;
        co2.sampled_ms = sampled.then_some(at);
        let mut messages = Vec::new();
        sent.update(&link, s, false, |topic, retained, payload| {
            if topic.contains("/co2/") {
                let value = if retained {
                    assert!(topic.ends_with("/availability"));
                    String::from_utf8(payload).unwrap()
                } else {
                    assert!(topic.ends_with("/state"));
                    serde_json::from_slice::<Value>(&payload).unwrap()["sampled_ms"].to_string()
                };
                messages.push(value);
            }
            Ok(())
        })
        .unwrap();
        messages
    };
    assert_eq!(send(10000, true), ["online", "10000"]);
    assert_eq!(send(12000, false), ["offline"]);
    assert!(send(14000, false).is_empty());
    assert_eq!(send(16000, true), ["online", "16000"]);
}

#[test]
fn pm_availability_uses_elapsed_age_across_clock_steps_and_reconnect() {
    let link = Link::station(std::net::Ipv4Addr::LOCALHOST, 1883, "age", false, None).unwrap();
    let mut frame = crate::live::Feed::default().snapshot();
    frame.clock_available = true;
    frame.clock_trusted = true;
    let pm = &mut frame.sensors.pm25;
    pm.status = Status::Collecting;
    pm.powered = true;
    pm.value = Some(8.5);
    pm.error = Some("checksum");
    pm.sampled_ms = Some(10000);
    let mut publish = |sent: &mut Sent, now, age, manual| {
        frame.now_ms = now;
        frame.sensors.pm25.age_ms = Some(age);
        let mut messages = Vec::new();
        sent.update(&link, frame, manual, |topic, retain, bytes| {
            if topic.contains("/pm25/") {
                let msg = if retain {
                    assert!(topic.ends_with("/availability"));
                    String::from_utf8(bytes).unwrap()
                } else {
                    assert!(topic.ends_with("/state"));
                    let data: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(data["value"], 8.5);
                    data["sampled_ms"].to_string()
                };
                messages.push(msg);
            }
            Ok(())
        })
        .unwrap();
        messages
    };
    let mut sent = Sent::default();
    assert_eq!(publish(&mut sent, 10000, 0, false), ["online", "10000"]);
    assert!(publish(&mut sent, 16000, 5500, false).is_empty());
    assert_eq!(publish(&mut sent, 16001, 5501, true), ["10000"]);
    let mut resumed = Sent::default();
    assert_eq!(
        publish(&mut resumed, 16499, 5999, false),
        ["online", "10000"]
    );
    assert_eq!(publish(&mut resumed, 16500, 6000, true), ["offline"]);
    // A backwards adjustment cannot keep an expired sample alive.
    assert_eq!(
        publish(&mut Sent::default(), 15500, 6000, false),
        ["offline"]
    );
    assert_eq!(publish(&mut Sent::default(), 9999, 100, false), ["offline"]);
}

#[test]
fn hardware_id_and_topics_are_disjoint_and_simulation_cannot_leak() {
    let host = std::net::Ipv4Addr::LOCALHOST;
    assert!(Link::station(host, 1883, "sim_lab", true, None).is_err());
    let link = Link::station(
        host,
        1883,
        "lab",
        true,
        Some(("user".into(), "secret".into())),
    )
    .unwrap();
    let mut sent = Sent::default();
    let mut sim = Simulation::new(Scenario::Warm, false);
    let s = sim.advance_to(10000);
    sent.update(&link, s, false, |_, _, _| panic!("simulated publication"))
        .unwrap();
    let mut data = Frame::from(s);
    data.scenario = None;
    let mut published = false;
    sent.update(&link, data, false, |topic, retain, payload| {
        assert!(topic.starts_with("local-air/device/local_air_lab/"));
        if !retain {
            let msg: Value = serde_json::from_slice(&payload).unwrap();
            assert_eq!(msg["simulated"], false);
            assert!(msg.get("scenario").is_none());
            published = true;
        }
        Ok(())
    })
    .unwrap();
    assert!(published);
    assert!(!link.health().to_string().contains("secret"));
    assert_eq!(
        link.discovery().next().unwrap().1["unique_id"],
        "local_air_lab_co2"
    );
}

#[test]
fn disabled_pm_and_warming_tvoc_have_no_numeric_state() {
    let mut sim = Simulation::new(Scenario::Cold, false);
    let mut sent = Sent::default();
    let first = collect(&mut sent, sim.advance_to(0));
    assert_eq!(first.len(), 5);
    assert!(first
        .iter()
        .all(|(_, retain, data)| *retain && data == "offline"));
    let now = sim.advance_to(3000);
    let next = collect(&mut sent, now);
    assert_eq!(next.len(), 6);
    for (topic, retain, data) in next {
        assert!(!topic.contains("/pm25/") && !topic.contains("/tvoc/"));
        if topic.ends_with("/state") {
            assert!(!retain);
            let body: Value = serde_json::from_str(&data).unwrap();
            assert_eq!(body["simulated"], true);
            assert!(body["sampled_ms"].is_number());
        } else {
            assert!(retain && data == "online");
        }
    }
    assert!(collect(&mut sent, now).is_empty());
}

#[test]
fn reset_replay_only_republishes_after_a_fresh_measurement() {
    let mut sim = Simulation::new(Scenario::Reset, true);
    let mut sent = Sent::default();
    let mut messages = |time, channel: &str| {
        collect(&mut sent, sim.advance_to(time))
            .into_iter()
            .filter(|(topic, _, _)| topic.contains(channel))
            .map(|(_, _, message)| message)
            .collect::<Vec<_>>()
    };
    assert_eq!(messages(0, "/co2/")[0], "online");
    assert_eq!(messages(30_000, "/co2/"), ["offline"]);
    assert!(messages(282_200, "/co2/").is_empty());
    let back = messages(330_000, "/co2/");
    assert_eq!(back[0], "online");
    assert_eq!(
        serde_json::from_str::<Value>(&back[1]).unwrap()["sampled_ms"],
        330_000
    );
    assert_eq!(messages(400_000, "/tvoc/"), ["offline"]);
    assert!(messages(14_800_000, "/tvoc/").is_empty());
    let back = messages(18_400_000, "/tvoc/");
    assert_eq!(back[0], "online");
    assert_eq!(
        serde_json::from_str::<Value>(&back[1]).unwrap()["sampled_ms"],
        18_400_000
    );
}

#[test]
fn crc_does_not_refresh_a_sample_and_recovery_restores_only_live_data() {
    let mut sim = Simulation::new(Scenario::Faults, true);
    let mut sent = Sent::default();
    let mut co2 = |time| {
        collect(&mut sent, sim.advance_to(time))
            .into_iter()
            .filter(|(topic, _, _)| topic.contains("/co2/"))
            .collect::<Vec<_>>()
    };
    assert_eq!(co2(2100).len(), 2);
    assert!(co2(4200).is_empty());
    let stale = co2(8400);
    assert_eq!(stale.len(), 1);
    assert!(stale[0].1 && stale[0].2 == "offline");
    assert!(co2(14700).is_empty());
    let back = co2(16800);
    assert_eq!(back.len(), 2);
    assert_eq!(back[0].2, "online");
    let body: Value = serde_json::from_str(&back[1].2).unwrap();
    assert_eq!(body["sampled_ms"], 16800);
}

#[test]
fn light_is_physical_only_and_recovers_without_publishing_a_stale_value() {
    let mut link = Link::station(std::net::Ipv4Addr::LOCALHOST, 1883, "lab", true, None).unwrap();
    let (topic, config) = link.discovery().last().unwrap();
    assert_eq!(
        topic,
        "homeassistant/sensor/local_air_lab/illuminance/config"
    );
    assert_eq!(config["device_class"], "illuminance");
    assert_eq!(config["unit_of_measurement"], "lx");
    assert_eq!(config["state_class"], "measurement");
    assert_eq!(Link::new(1883, "sim", true).unwrap().discovery().count(), 5);

    let mut sent = Sent::default();
    let mut frame = crate::live::Feed::default().snapshot();
    let mut send = |trusted, at, manual, read: fn() -> Option<u16>| {
        frame.clock_trusted = trusted;
        frame.now_ms = at;
        link.read_lux = read;
        let mut messages = vec![];
        sent.update(&link, frame, manual, |topic, retain, data| {
            if let Some(suffix) = topic.strip_prefix("local-air/device/local_air_lab/illuminance/")
            {
                assert_eq!(retain, suffix == "availability");
                messages.push(if retain {
                    json!(String::from_utf8(data).unwrap())
                } else {
                    assert_eq!(suffix, "state");
                    serde_json::from_slice(&data).unwrap()
                });
            }
            Ok(())
        })
        .unwrap();
        messages
    };
    let skip = || panic!("unexpected light poll");
    assert_eq!(send(false, 1000, false, skip), [json!("offline")]);
    assert_eq!(
        send(true, 2000, false, || Some(0)),
        [
            json!("online"),
            json!({"simulated":false,"sampled_ms":2000,"unit":"lx","value":0.0})
        ]
    );
    assert!(send(true, 2100, false, skip).is_empty());
    assert_eq!(send(true, 2200, true, || None), [json!("offline")]);
    assert!(send(true, 2300, true, || None).is_empty());
    assert_eq!(send(true, 2400, true, || Some(4))[1]["value"], 4.);
    assert_eq!(send(false, 2500, false, skip), [json!("offline")]);
    assert!(send(true, 0, true, skip).is_empty());
    assert_eq!(send(true, 2600, false, || Some(7))[1]["value"], 7.);
}
