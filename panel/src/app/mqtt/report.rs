//! Only an explicit tap in the current station session can start a report.
use super::status::Status;
use crate::locale::Key;
use mqtt_profile::report::{self, Outcome};
use serde_json::Value;
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Report {
    token: Option<u64>,
    pressed: Option<u64>,
    queued: bool,
    sending: Option<thread::JoinHandle<Outcome>>,
    last: Option<(Outcome, Instant)>,
}

impl Report {
    pub(crate) fn update(&mut self, status: &Status, health: &Value) -> bool {
        let token = health["mqtt"]["report_token"].as_u64().filter(|&t| {
            t != 0
                && health["mqtt_source"] == "profile"
                && health["mqtt_profile_error"] == false
                && health["mqtt_revision"].is_u64()
                && matches!(
                    status,
                    Status::Configured {
                        connected: true,
                        ..
                    }
                )
        });
        if self.token == token {
            return false;
        }
        // Never send a queued tap to the next broker or display an old receipt there.
        *self = Self {
            token,
            ..Self::default()
        };
        true
    }

    pub(crate) fn begin(&mut self) {
        self.pressed = self.token.filter(|_| !self.busy() && self.last.is_none());
    }

    pub(crate) fn submit(&mut self) -> bool {
        let Some(token) = self.pressed.take() else {
            return false;
        };
        if self.token != Some(token) || self.busy() {
            return false;
        }
        self.queued = true;
        true
    }

    pub fn busy(&self) -> bool {
        self.queued || self.sending.is_some()
    }

    pub(crate) fn label(&self) -> Option<Key> {
        self.token?;
        Some(if self.busy() {
            Key::MqttSending
        } else {
            match self.last {
                Some((Outcome::Sent, _)) => Key::MqttReported,
                Some((Outcome::Empty, _)) => Key::MqttNoSamples,
                Some((Outcome::Unconfirmed, _)) => Key::MqttUnconfirmed,
                None => Key::MqttReport,
            }
        })
    }

    pub fn poll(&mut self, dir: &Path, now: Instant) -> bool {
        if std::mem::take(&mut self.queued) {
            let Some(token) = self.token else {
                return false;
            };
            let dir = dir.to_owned();
            self.sending = thread::Builder::new()
                .name("mqtt-report".into())
                .spawn(move || report::send(&dir, token).unwrap_or(Outcome::Unconfirmed))
                .ok();
            if self.sending.is_none() {
                self.last = Some((Outcome::Unconfirmed, now));
            }
            return true;
        }
        if self.sending.as_ref().is_some_and(|job| job.is_finished()) {
            let result = self
                .sending
                .take()
                .unwrap()
                .join()
                .unwrap_or(Outcome::Unconfirmed);
            self.last = Some((result, now));
            return true;
        }
        if self
            .last
            .is_some_and(|(_, at)| now.saturating_duration_since(at) >= Duration::from_secs(3))
        {
            self.last = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::App, nav::Page, touch::Pointer, Preview, SIDE};
    use mqtt_profile::report::Endpoint;
    use serde_json::json;
    use std::{fs, os::unix::fs::DirBuilderExt};

    fn health(token: u64) -> Value {
        json!({"simulated":false,"mqtt_source":"profile","mqtt_revision":7,
            "mqtt_profile_error":false,"mqtt":{"id":"local_air_room","port":1883,
                "connected":true,"ha_discovery":false,"report_token":token}})
    }

    fn tap(n: &mut App) {
        n.input(Pointer::button(215., 660., true));
        n.input(Pointer::button(215., 660., false));
    }

    #[test]
    fn offline_cli_simulation_legacy_and_changed_connections_cannot_submit() {
        let mut n = App::co2();
        n.navigation.page = Page::PrivateCloud;
        for field in [
            "disabled",
            "disconnected",
            "cli",
            "simulated",
            "legacy",
            "bad",
            "error",
        ] {
            let mut s = health(22);
            match field {
                "disabled" => s["mqtt"] = Value::Null,
                "disconnected" => s["mqtt"]["connected"] = json!(false),
                "cli" => s["mqtt_source"] = json!("cli"),
                "simulated" => s["simulated"] = json!(true),
                "legacy" => s["mqtt"]["report_token"] = Value::Null,
                "bad" => s["mqtt"]["report_token"] = json!(0),
                _ => s["mqtt_profile_error"] = json!(true),
            }
            n.update_mqtt(&s);
            tap(&mut n);
            assert!(
                n.connectivity.mqtt.report.label().is_none() && !n.connectivity.mqtt.report.busy(),
                "{field}"
            );
        }
        n.update_mqtt(&health(11));
        n.input(Pointer::button(215., 660., true));
        n.update_mqtt(&health(12));
        n.input(Pointer::button(215., 660., false));
        assert!(!n.connectivity.mqtt.report.busy());
        n.input(Pointer::button(215., 660., true));
        n.input(Pointer::Cancel);
        assert!(!n.connectivity.mqtt.report.busy());
        tap(&mut n);
        assert!(n.connectivity.mqtt.report.busy());
        n.update_mqtt(&health(13));
        assert!(!n.connectivity.mqtt.report.busy());
        tap(&mut n);
        n.input(Pointer::button(60., 60., true));
        n.input(Pointer::button(60., 60., false));
        assert_eq!(n.navigation.page, Page::Menu);
        assert!(!n.connectivity.mqtt.report.busy());
    }

    #[test]
    fn one_report_per_tap_even_if_double_tap_arrives_in_one_input_batch() {
        let dir = Path::new("/tmp").join(format!("air-mqtt-ui-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let server = Endpoint::bind(&dir).unwrap();
        let mut ui = Preview::new().unwrap();
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        ui.app.navigation.page = Page::PrivateCloud;
        let prefs = ui.app.screen.prefs;
        ui.app.update_mqtt(&health(server.token()));
        ui.render(&mut frame).unwrap();
        let bg = frame[0];
        assert_ne!(frame[660 * SIDE + 42], bg);
        assert_eq!(frame[610 * SIDE + 42], bg);
        for (result, key) in [
            (Outcome::Sent, Key::MqttReported),
            (Outcome::Empty, Key::MqttNoSamples),
            (Outcome::Unconfirmed, Key::MqttUnconfirmed),
        ] {
            let n = &mut ui.app;
            assert_eq!(n.connectivity.mqtt.report.label(), Some(Key::MqttReport));
            tap(n);
            tap(n);
            assert_eq!(n.connectivity.mqtt.report.label(), Some(Key::MqttSending));
            assert!(n.connectivity.mqtt.report.poll(&dir, Instant::now()));
            let end = Instant::now() + Duration::from_secs(2);
            loop {
                if let Some(req) = server.take() {
                    tap(n);
                    req.finish(result);
                    break;
                }
                assert!(Instant::now() < end);
                thread::sleep(Duration::from_millis(5));
            }
            while n.connectivity.mqtt.report.busy() {
                n.connectivity.mqtt.report.poll(&dir, Instant::now());
                assert!(Instant::now() < end);
                thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(n.connectivity.mqtt.report.label(), Some(key));
            assert_eq!(n.screen.prefs, prefs);
            tap(n);
            assert!(!n.connectivity.mqtt.report.busy());
            assert!(server.take().is_none());
            assert!(n
                .connectivity
                .mqtt
                .report
                .poll(&dir, Instant::now() + Duration::from_secs(4)));
        }
        drop(server);
        fs::remove_dir(dir).unwrap();
    }
}
