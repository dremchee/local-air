use super::*;
use serde_json::json;

fn health(simulated: bool, id: &str) -> Value {
    json!({
        "simulated": simulated,
        "status": "degraded",
        "mqtt": {
            "id": id,
            "port": 1883,
            "connected": false,
            "ha_discovery": true,
        },
    })
}

#[test]
fn first_read_is_distinct_from_disabled_even_with_zero_revision() {
    use crate::{app::App, locale::Key, nav::Page};
    let mut nav = App::co2();
    nav.navigation.page = Page::PrivateCloud;
    let mut response = json!({"simulated":false,"mqtt_source":"profile",
            "mqtt_revision":0,"mqtt_profile_pending":true,"mqtt_profile_error":false,"mqtt":null});
    assert!(nav.update_mqtt(&response));
    assert_eq!(nav.connectivity.mqtt.status_key(), Key::MqttApplying);
    assert_eq!(nav.connectivity.mqtt.hint(), None);
    assert_eq!(nav.connectivity.mqtt.report.label(), None);
    response["mqtt_profile_pending"] = json!(false);
    assert!(nav.update_mqtt(&response));
    assert_eq!(nav.connectivity.mqtt.status_key(), Key::Disabled);
    assert_eq!(nav.connectivity.mqtt.hint(), Some(Key::MqttDisabledHint));
    response["mqtt_profile_error"] = json!(true);
    nav.update_mqtt(&response);
    nav.connectivity.mqtt.refresh = true;
    assert_eq!(nav.connectivity.mqtt.status_key(), Key::Error);
    assert_eq!(nav.connectivity.mqtt.hint(), Some(Key::MqttApplyError));
    nav.connectivity.mqtt.refresh = false;
    nav.update_mqtt(&Value::Null);
    assert_eq!(nav.connectivity.mqtt.status_key(), Key::MqttUnknown);
    assert_eq!(nav.connectivity.mqtt.hint(), Some(Key::MqttUnavailable));
}

#[test]
fn rejected_profile_is_never_an_explicit_disable_or_a_working_link() {
    use crate::{app::App, locale::Key, nav::Page};
    let mut nav = App::co2();
    nav.navigation.page = Page::PrivateCloud;
    let mut rejected = json!({"simulated":false,"mqtt_source":"profile",
            "mqtt_revision":0,"mqtt_profile_error":true,"mqtt":null});
    assert!(nav.update_mqtt(&rejected));
    assert_eq!(nav.connectivity.mqtt.status.label(), Key::Error);
    assert!(!nav.connectivity.mqtt.applying());
    assert!(!nav.update_mqtt(&rejected));

    rejected["mqtt_revision"] = json!(125);
    rejected["mqtt"] = json!({"id":"local_air_room","port":1883,"connected":true,
            "ha_discovery":true,"report_token":1234});
    assert!(nav.update_mqtt(&rejected));
    assert_eq!(nav.connectivity.mqtt.status.label(), Key::Error);
    assert_eq!(nav.connectivity.mqtt.report.label(), None);
    rejected["mqtt_profile_error"] = json!(false);
    assert!(nav.update_mqtt(&rejected));
    assert_eq!(nav.connectivity.mqtt.status.label(), Key::MqttConnected);
    assert_eq!(nav.connectivity.mqtt.report.label(), Some(Key::MqttReport));
    rejected["mqtt"] = Value::Null;
    assert!(nav.update_mqtt(&rejected));
    assert_eq!(nav.connectivity.mqtt.status, Status::Disabled);
    assert_eq!(nav.connectivity.mqtt.report.label(), None);
}

#[test]
fn invalid_error_flag_cannot_confirm_a_pending_profile() {
    use crate::app::App;
    let mut nav = App::co2();
    nav.connectivity.mqtt.pending_revision = Some(3);
    let mut response = json!({"simulated":false,"mqtt_source":"profile",
            "mqtt_revision":3,"mqtt_profile_error":"false","mqtt":null});
    nav.update_mqtt(&response);
    assert_eq!(nav.connectivity.mqtt.status, Status::Unknown);
    assert_eq!(nav.connectivity.mqtt.pending_revision, Some(3));
    response
        .as_object_mut()
        .unwrap()
        .remove("mqtt_profile_error");
    nav.update_mqtt(&response);
    assert_eq!(nav.connectivity.mqtt.pending_revision, Some(3));
    response["mqtt_profile_pending"] = json!(true);
    response["mqtt_profile_error"] = json!(false);
    nav.update_mqtt(&response);
    assert_eq!(nav.connectivity.mqtt.status, Status::Pending);
    assert_eq!(nav.connectivity.mqtt.pending_revision, Some(3));
    response["mqtt_profile_pending"] = json!(false);
    response["mqtt_profile_error"] = json!(true);
    nav.update_mqtt(&response);
    assert_eq!(
        nav.connectivity.mqtt.status.label(),
        crate::locale::Key::Error
    );
    assert_eq!(nav.connectivity.mqtt.pending_revision, Some(3));
    response["mqtt_profile_error"] = json!(false);
    nav.update_mqtt(&response);
    assert_eq!(nav.connectivity.mqtt.status, Status::Disabled);
    assert_eq!(nav.connectivity.mqtt.pending_revision, None);
}

#[test]
fn parses_physical_and_simulated_links() {
    let id = "local_air_cgs1_lab";
    let mut physical = health(false, id);
    physical["mqtt"]["host"] = json!("broker.example");
    physical["mqtt"]["error"] = json!("credentials rejected");
    assert_eq!(
        Status::parse(&physical, false),
        Status::Configured {
            id: id.into(),
            port: 1883,
            connected: false,
            format: mqtt_profile::Format::LocalAir,
            discovery: true,
        },
    );

    physical["mqtt"]["format"] = json!("qingping");
    assert_eq!(Status::parse(&physical, false), Status::Unknown);
    physical["mqtt"]["ha_discovery"] = json!(false);
    assert!(matches!(
        Status::parse(&physical, false),
        Status::Configured {
            format: mqtt_profile::Format::Qingping,
            discovery: false,
            ..
        }
    ));
    let id = "local_air_sim_abcdefghijklmnopqrstuvwx";
    let mut simulation = health(true, id);
    simulation["mqtt"]["port"] = json!(65535);
    simulation["mqtt"]["connected"] = json!(true);
    simulation["mqtt"]["ha_discovery"] = json!(false);
    assert_eq!(
        Status::parse(&simulation, true),
        Status::Configured {
            id: id.into(),
            port: 65535,
            connected: true,
            format: mqtt_profile::Format::LocalAir,
            discovery: false,
        },
    );
}

#[test]
fn requires_a_matching_boolean_mode_and_an_explicit_mqtt_field() {
    assert_eq!(Status::default(), Status::Unknown);
    for simulated in [false, true] {
        assert_eq!(
            Status::parse(&json!({"simulated": simulated, "mqtt": null}), simulated),
            Status::Disabled,
        );
        for value in [
            json!(null),
            json!({"simulated": !simulated, "mqtt": null}),
            json!({"simulated": simulated.to_string(), "mqtt": null}),
            json!({"mqtt": null}),
            json!({"simulated": simulated}),
            json!({"simulated": simulated, "mqtt": false}),
        ] {
            assert_eq!(Status::parse(&value, simulated), Status::Unknown);
        }
    }
}

#[test]
fn rejects_ids_the_link_cannot_produce_in_that_mode() {
    for (simulated, id) in [
        (false, "local_air_sim_room"),
        (true, "local_air_room"),
        (false, "local_air_"),
        (true, "local_air_sim_"),
        (false, "local_air_abcdefghijklmnopqrstuvwxy"),
        (false, "local_air_Lab"),
        (false, "local_air_läb"),
        (false, "local_air_lab-room"),
        (false, "local_air_lab\n"),
    ] {
        assert_eq!(
            Status::parse(&health(simulated, id), simulated),
            Status::Unknown
        );
    }
}

#[test]
fn rejects_missing_or_malformed_mqtt_fields() {
    let valid = health(false, "local_air_cgs1");
    for field in ["id", "port", "connected", "ha_discovery"] {
        let mut value = valid.clone();
        value["mqtt"].as_object_mut().unwrap().remove(field);
        assert_eq!(Status::parse(&value, false), Status::Unknown);
    }
    for (field, malformed) in [
        ("id", json!(123)),
        ("port", json!("1883")),
        ("port", json!(1883.0)),
        ("port", json!(-1)),
        ("port", json!(0)),
        ("port", json!(65536)),
        ("connected", json!(1)),
        ("ha_discovery", json!("true")),
    ] {
        let mut value = valid.clone();
        value["mqtt"][field] = malformed;
        assert_eq!(Status::parse(&value, false), Status::Unknown);
    }
}
