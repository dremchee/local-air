use serde_json::Value;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Status {
    #[default]
    Unknown,
    Pending,
    ProfileError,
    Disabled,
    Configured {
        id: String,
        port: u16,
        connected: bool,
        discovery: bool,
        format: mqtt_profile::Format,
    },
}

impl Status {
    pub(crate) fn label(&self) -> crate::locale::Key {
        use crate::locale::Key;
        match self {
            Self::Unknown => Key::MqttUnknown,
            Self::Pending => Key::MqttApplying,
            Self::ProfileError => Key::Error,
            Self::Disabled => Key::Disabled,
            Self::Configured {
                connected: true, ..
            } => Key::MqttConnected,
            Self::Configured {
                connected: false, ..
            } => Key::MqttDisconnected,
        }
    }

    /// Read the MQTT fields from a `/health` response for the expected mode.
    pub fn parse(value: &Value, simulated: bool) -> Self {
        if value.get("simulated").and_then(Value::as_bool) != Some(simulated) {
            return Self::Unknown;
        }

        // A missing publisher also occurs before the first profile read and
        // on a rejected save. Only a settled null link means disabled.
        if !simulated {
            match value.get("mqtt_profile_error") {
                Some(Value::Bool(true)) => return Self::ProfileError,
                Some(Value::Bool(false)) | None => {}
                _ => return Self::Unknown,
            }
            match value.get("mqtt_profile_pending") {
                Some(Value::Bool(true)) => return Self::Pending,
                Some(Value::Bool(false)) | None => {}
                _ => return Self::Unknown,
            }
        }
        match value.get("mqtt") {
            Some(Value::Null) => Self::Disabled,
            Some(mqtt) => Self::configured(mqtt, simulated).unwrap_or_default(),
            None => Self::Unknown,
        }
    }

    fn configured(mqtt: &Value, simulated: bool) -> Option<Self> {
        let id = mqtt.get("id")?.as_str()?;
        let prefix = if simulated {
            "local_air_sim_"
        } else {
            "local_air_"
        };
        let suffix = id.strip_prefix(prefix)?;
        // Match Link's suffix rules, including the reserved station prefix.
        if !(1..=24).contains(&suffix.len())
            || (!simulated && suffix.starts_with("sim_"))
            || !suffix
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return None;
        }

        let port = u16::try_from(mqtt.get("port")?.as_u64()?).ok()?;
        if port == 0 {
            return None;
        }

        let discovery = mqtt.get("ha_discovery")?.as_bool()?;
        let format = match mqtt.get("format") {
            None => mqtt_profile::Format::LocalAir,
            Some(value) => serde_json::from_value(value.clone()).ok()?,
        };
        if format == mqtt_profile::Format::Qingping && (simulated || discovery) {
            return None;
        }
        Some(Self::Configured {
            format,
            connected: mqtt.get("connected")?.as_bool()?,
            discovery,
            id: id.to_owned(),
            port,
        })
    }
}

impl crate::nav::Navigation {
    pub(crate) fn mqtt_applying(&self) -> bool {
        self.mqtt == Status::Pending
            || (self.mqtt_pending_revision.is_some()
                && self.mqtt != Status::ProfileError
                && (self.mqtt_refresh || self.mqtt_revision.is_some()))
    }

    pub(crate) fn mqtt_status_key(&self) -> crate::locale::Key {
        use crate::locale::Key;
        if self.mqtt_applying() {
            Key::MqttApplying
        } else if self.mqtt_refresh && self.mqtt != Status::ProfileError {
            Key::MqttChecking
        } else {
            self.mqtt.label()
        }
    }

    pub(crate) fn mqtt_hint(&self) -> Option<crate::locale::Key> {
        use crate::locale::Key;
        match self.mqtt {
            Status::ProfileError => Some(Key::MqttApplyError),
            _ if self.mqtt_refresh || self.mqtt_applying() => None,
            Status::Disabled => Some(Key::MqttDisabledHint),
            Status::Unknown => Some(Key::MqttUnavailable),
            _ => None,
        }
    }

    pub fn update_mqtt(&mut self, v: &Value) -> bool {
        let mut next = Status::parse(v, false);
        let source = v["mqtt_source"].as_str();
        let cli = source == Some("cli");
        let legacy = source == Some("profile") && v["mqtt_qingping"] != true;
        let revision = if source == Some("profile") {
            v["mqtt_revision"].as_u64()
        } else {
            None
        };
        let was_pending = self.mqtt_pending_revision.is_some();
        if let Some(pending) = self.mqtt_pending_revision {
            if v["mqtt_profile_error"] == false
                && matches!(next, Status::Disabled | Status::Configured { .. })
                && revision.is_some_and(|applied| applied >= pending)
            {
                self.mqtt_pending_revision = None;
            } else if !matches!(next, Status::ProfileError | Status::Pending) {
                next = Status::Unknown;
            }
        }
        let manual_changed =
            self.page == crate::nav::Page::PrivateCloud && self.mqtt_report.update(&next, v);
        let redraw = (was_pending != self.mqtt_pending_revision.is_some())
            || manual_changed
            || self.mqtt != next
            || self.mqtt_legacy != legacy
            || self.mqtt_cli != cli
            || self.mqtt_revision != revision
            || self.mqtt_refresh;
        self.mqtt = next;
        self.mqtt_cli = cli;
        self.mqtt_legacy = legacy;
        self.mqtt_revision = revision;
        redraw
    }
}

#[cfg(test)]
mod tests {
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
        use crate::{
            locale::Key,
            nav::{Navigation, Page},
        };
        let mut nav = Navigation::co2();
        nav.page = Page::PrivateCloud;
        let mut response = json!({"simulated":false,"mqtt_source":"profile",
            "mqtt_revision":0,"mqtt_profile_pending":true,"mqtt_profile_error":false,"mqtt":null});
        assert!(nav.update_mqtt(&response));
        assert_eq!(nav.mqtt_status_key(), Key::MqttApplying);
        assert_eq!(nav.mqtt_hint(), None);
        assert_eq!(nav.mqtt_report.label(), None);
        response["mqtt_profile_pending"] = json!(false);
        assert!(nav.update_mqtt(&response));
        assert_eq!(nav.mqtt_status_key(), Key::Disabled);
        assert_eq!(nav.mqtt_hint(), Some(Key::MqttDisabledHint));
        response["mqtt_profile_error"] = json!(true);
        nav.update_mqtt(&response);
        nav.mqtt_refresh = true;
        assert_eq!(nav.mqtt_status_key(), Key::Error);
        assert_eq!(nav.mqtt_hint(), Some(Key::MqttApplyError));
        nav.mqtt_refresh = false;
        nav.update_mqtt(&Value::Null);
        assert_eq!(nav.mqtt_status_key(), Key::MqttUnknown);
        assert_eq!(nav.mqtt_hint(), Some(Key::MqttUnavailable));
    }

    #[test]
    fn rejected_profile_is_never_an_explicit_disable_or_a_working_link() {
        use crate::{
            locale::Key,
            nav::{Navigation, Page},
        };
        let mut nav = Navigation::co2();
        nav.page = Page::PrivateCloud;
        let mut rejected = json!({"simulated":false,"mqtt_source":"profile",
            "mqtt_revision":0,"mqtt_profile_error":true,"mqtt":null});
        assert!(nav.update_mqtt(&rejected));
        assert_eq!(nav.mqtt.label(), Key::Error);
        assert!(!nav.mqtt_applying());
        assert!(!nav.update_mqtt(&rejected));

        rejected["mqtt_revision"] = json!(125);
        rejected["mqtt"] = json!({"id":"local_air_room","port":1883,"connected":true,
            "ha_discovery":true,"report_token":1234});
        assert!(nav.update_mqtt(&rejected));
        assert_eq!(nav.mqtt.label(), Key::Error);
        assert_eq!(nav.mqtt_report.label(), None);
        rejected["mqtt_profile_error"] = json!(false);
        assert!(nav.update_mqtt(&rejected));
        assert_eq!(nav.mqtt.label(), Key::MqttConnected);
        assert_eq!(nav.mqtt_report.label(), Some(Key::MqttReport));
        rejected["mqtt"] = Value::Null;
        assert!(nav.update_mqtt(&rejected));
        assert_eq!(nav.mqtt, Status::Disabled);
        assert_eq!(nav.mqtt_report.label(), None);
    }

    #[test]
    fn invalid_error_flag_cannot_confirm_a_pending_profile() {
        use crate::nav::Navigation;
        let mut nav = Navigation::co2();
        nav.mqtt_pending_revision = Some(3);
        let mut response = json!({"simulated":false,"mqtt_source":"profile",
            "mqtt_revision":3,"mqtt_profile_error":"false","mqtt":null});
        nav.update_mqtt(&response);
        assert_eq!(nav.mqtt, Status::Unknown);
        assert_eq!(nav.mqtt_pending_revision, Some(3));
        response
            .as_object_mut()
            .unwrap()
            .remove("mqtt_profile_error");
        nav.update_mqtt(&response);
        assert_eq!(nav.mqtt_pending_revision, Some(3));
        response["mqtt_profile_pending"] = json!(true);
        response["mqtt_profile_error"] = json!(false);
        nav.update_mqtt(&response);
        assert_eq!(nav.mqtt, Status::Pending);
        assert_eq!(nav.mqtt_pending_revision, Some(3));
        response["mqtt_profile_pending"] = json!(false);
        response["mqtt_profile_error"] = json!(true);
        nav.update_mqtt(&response);
        assert_eq!(nav.mqtt.label(), crate::locale::Key::Error);
        assert_eq!(nav.mqtt_pending_revision, Some(3));
        response["mqtt_profile_error"] = json!(false);
        nav.update_mqtt(&response);
        assert_eq!(nav.mqtt, Status::Disabled);
        assert_eq!(nav.mqtt_pending_revision, None);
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
}
