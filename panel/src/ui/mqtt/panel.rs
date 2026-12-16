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
mod tests;
