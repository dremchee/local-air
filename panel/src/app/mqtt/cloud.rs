//! The private cloud page and the MQTT details.
use super::status::Status;
use crate::{app::App, locale::Key, settings};
use air_ui::{
    color,
    widget::{
        list::{Item, Line, List},
        Button,
    },
};

/// What a tap on the private cloud page or the MQTT details does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloudAction {
    /// Check the connection again, or reconnect Wi-Fi when it is lost.
    Refresh,
    LocalMqtt,
    Details,
    Report,
}

impl App {
    /// The rows of the private cloud page, or of the MQTT details when
    /// `detail` is set. The details draw their values themselves.
    pub(crate) fn cloud_list(&self, detail: bool) -> List<'static, CloudAction> {
        let locale = self.screen.prefs.locale;
        let text = |k| locale.text(k);
        let refresh = if self.connectivity.mqtt.refresh {
            Key::MqttChecking
        } else if detail {
            Key::MqttRefreshInfo
        } else {
            Key::MqttRefresh
        };
        let button = |key, enabled, action| {
            Item::new(
                Line::Button {
                    text: text(key),
                    kind: Button::Secondary,
                    enabled,
                },
                action,
            )
        };
        if detail {
            return List::new(
                settings::LIST_ROWS,
                vec![button(refresh, true, CloudAction::Refresh)],
            );
        }
        let reconnect = self.connectivity.wifi_reconnect.label();
        let action = reconnect.unwrap_or(refresh);
        let status = match &self.connectivity.mqtt.status {
            Status::Configured { connected, .. } => Item::still(Line::Plain {
                name: text(Key::MqttPublish),
                value: text(if *connected {
                    Key::MqttEnabled
                } else {
                    Key::MqttDisconnected
                })
                .into(),
            }),
            _ => match self.connectivity.mqtt.hint() {
                Some(hint) => Item::still(Line::Note {
                    text: text(hint).into(),
                    color: color::variant::MUTED_MQTT_LIST,
                }),
                None => Item::still(Line::Blank),
            },
        };
        let link = |key, action| {
            Item::new(
                Line::Link {
                    name: text(key),
                    value: String::new(),
                },
                action,
            )
        };
        let mut items = vec![
            Item::still(Line::Plain {
                name: text(Key::MqttStatus),
                value: text(self.connectivity.mqtt.status_key()).into(),
            }),
            button(
                action,
                reconnect.is_none() || action == Key::WifiReconnect,
                CloudAction::Refresh,
            ),
            status,
            link(Key::LocalMqtt, CloudAction::LocalMqtt),
            link(Key::MqttSettings, CloudAction::Details),
        ];
        if let Some(label) = self.connectivity.mqtt.report.label() {
            items.push(button(label, label == Key::MqttReport, CloudAction::Report));
        }
        List::new(settings::LIST_ROWS, items)
    }
}
