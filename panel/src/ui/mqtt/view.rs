use crate::app::App;
use crate::mqtt_panel::Status;
use crate::settings;
use crate::ui::widgets::{fit_label, Button};
use crate::ui::*;
use air_ui::widget::list::{Item, Line, List};
use mqtt_profile::Format;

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

impl Egui {
    pub(in crate::ui) fn mqtt_page(&self, p: &Painter) -> bool {
        let detail = match self.app.navigation.page {
            Page::Broker(view) => {
                self.broker_page(p, view);
                return true;
            }
            Page::PrivateCloud => false,
            Page::MqttInfo => true,
            _ => return false,
        };
        let locale = self.app.screen.prefs.locale;
        let text = |k| locale.text(k);
        let white = Color32::WHITE;
        let muted = color::variant::MUTED_MQTT_LIST;
        self.page_header(
            p,
            text(if detail {
                Key::MqttSettings
            } else {
                Key::PrivateCloud
            }),
        );
        let mut list = self.app.cloud_list(detail);
        let switch = |y, on| self.app.navigation.motion.switch(y, on);
        if !detail {
            // The status line goes last, after the buttons, as on the stock
            // page, so the text batches and the pixels stay the same.
            let status = std::mem::replace(&mut list.items[2], Item::still(Line::Blank));
            list.paint(p, self.marks(), switch);
            let blank = || Item::still(Line::Blank);
            List::new(settings::LIST_ROWS, vec![blank(), blank(), status]).paint(
                p,
                self.marks(),
                switch,
            );
            return true;
        }
        list.paint(p, self.marks(), switch);
        let hint = match &self.app.connectivity.mqtt.status {
            _ if detail && self.app.connectivity.mqtt.applying() => Key::MqttApplying,
            Status::Unknown | Status::ProfileError | Status::Pending | Status::Disabled => {
                let Some(hint) = self.app.connectivity.mqtt.hint() else {
                    return true;
                };
                hint
            }
            Status::Configured {
                id,
                port,
                discovery,
                format,
                ..
            } if detail => {
                let port = port.to_string();
                let discovery = text(if *discovery {
                    Key::MqttEnabled
                } else {
                    Key::Disabled
                });
                for (i, (k, v)) in [
                    (text(Key::MqttId), id.as_str()),
                    (text(Key::MqttPort), port.as_str()),
                    if *format == Format::Qingping {
                        (text(Key::MqttFormat), "Qingping")
                    } else {
                        ("HA Discovery", discovery)
                    },
                ]
                .into_iter()
                .enumerate()
                {
                    let top = settings::row(i + 1).center().y - settings::PITCH / 2.;
                    p.rect_filled(
                        Rect::from_min_size(pos2(60., top), vec2(600., 2.)),
                        1.,
                        color::DIVIDER,
                    );
                    fit_label(
                        p,
                        60.,
                        top + settings::PITCH / 2.,
                        Align2::LEFT_CENTER,
                        k,
                        muted,
                        185.,
                    );
                    let g = p.layout(v.to_owned(), FontId::proportional(27.), white, 390.);
                    p.galley(
                        pos2(270., top + settings::PITCH / 2. - g.size().y / 2.),
                        g,
                        white,
                    );
                }
                p.rect_filled(
                    Rect::from_min_size(
                        pos2(60., settings::row(3).center().y + settings::PITCH / 2.),
                        vec2(600., 2.),
                    ),
                    1.,
                    color::DIVIDER,
                );
                return true;
            }
            Status::Configured { .. } => return true,
        };
        fit_label(
            p,
            60.,
            settings::row(1).center().y,
            Align2::LEFT_CENTER,
            text(hint),
            muted,
            600.,
        );
        true
    }
}

use crate::mqtt_settings::{Field, View};

impl Egui {
    fn broker_page(&self, p: &Painter, view: View) {
        let n = &self.app;
        let e = &n.connectivity.mqtt.broker;
        let config = &e.draft;
        let text = |key| n.screen.prefs.locale.text(key);
        let white = Color32::WHITE;
        let muted = color::variant::MUTED_MQTT;
        let title = match view {
            View::Auth => Key::MqttAuth,
            View::Format => Key::MqttFormat,
            View::Input(f) => f.label(),
            _ => Key::LocalMqtt,
        };
        self.back(p, 30., n.navigation.page.keyboard());
        let header = |center| {
            fit_label(
                p,
                130.,
                center,
                Align2::LEFT_CENTER,
                text(title),
                white,
                458.,
            )
        };
        let hint = |y, s: &str| {
            p.text(
                pos2(360., y),
                Align2::CENTER_CENTER,
                s,
                widgets::fit_font(p, s, 24., 635.),
                muted,
            );
        };
        if e.load || e.failed || n.connectivity.mqtt.cli {
            header(60.);
            hint(
                325.,
                text(if e.failed {
                    Key::MqttApplyError
                } else if n.connectivity.mqtt.cli {
                    Key::MqttManaged
                } else {
                    Key::MqttChecking
                }),
            );
            return;
        }
        // The rows go after the title, so the page paints them where the
        // title is done.
        let rows = || {
            if let Some(list) = crate::mqtt_settings::lines(view, config, n.screen.prefs.locale) {
                list.paint(p, self.marks(), |y, on| {
                    self.app.navigation.motion.switch(y, on)
                });
            }
        };
        match view {
            View::Main => {
                let message = match e.message {
                    Some(k) if k != Key::SettingsSaved => Some(k),
                    _ if n.broker_needs_sync() => Some(Key::MqttSyncPending),
                    _ if n.connectivity.mqtt.status == Status::ProfileError => {
                        Some(Key::MqttApplyError)
                    }
                    _ if e.changed() => None,
                    _ if n.connectivity.mqtt.status == Status::Pending => Some(Key::MqttApplying),
                    _ if config.revision > 0
                        && n.connectivity.mqtt.revision.is_none()
                        && !n.connectivity.mqtt.refresh =>
                    {
                        Some(Key::MqttRestart)
                    }
                    _ if config.revision > 0
                        && n.connectivity.mqtt.revision != Some(config.revision) =>
                    {
                        Some(Key::MqttApplying)
                    }
                    Some(k) => Some(k),
                    _ => None,
                };
                if let Some(key) = message {
                    header(40.);
                    let msg = text(key);
                    p.text(
                        pos2(130., 84.),
                        Align2::LEFT_CENTER,
                        msg,
                        widgets::fit_font(p, msg, 22., 470.),
                        muted,
                    );
                } else {
                    header(60.);
                }
                if e.changed() || n.broker_needs_sync() {
                    self.image(p, "confirm", 630., 30.);
                }
                rows();
            }
            View::Format => {
                header(60.);
                rows();
                let native = config.format == Format::LocalAir;
                if native {
                    hint(
                        456.,
                        &format!("local-air/device/local_air_{}/…", config.suffix),
                    );
                } else {
                    hint(360., "qingping/<MAC>/up");
                    hint(413., "sensorData · type 12");
                    hint(480., &format!("HA Discovery — {}", text(Key::Disabled)));
                }
            }
            View::Auth => {
                header(60.);
                rows();
                hint(465., text(Key::MqttPlain));
                if !config.valid_auth() {
                    hint(530., text(Key::MqttInvalidAuth));
                }
            }
            View::Input(f) => {
                header(60.);
                let k = &e.keyboard;
                self.input_keyboard(
                    p,
                    k,
                    f == Field::Password,
                    text(f.label()),
                    text(Key::Ok),
                    f.valid(k.text()),
                );
                match f {
                    Field::Host => hint(232., text(Key::MqttPrivateIp)),
                    Field::Port => hint(232., text(Key::MqttPortHint)),
                    Field::Suffix => hint(232., text(Key::MqttIdHint)),
                    _ => hint(232., text(Key::MqttPlain)),
                }
            }
            View::Confirm => {
                header(60.);
                fit_label(
                    p,
                    360.,
                    180.,
                    Align2::CENTER_CENTER,
                    text(Key::MqttConfirm),
                    white,
                    610.,
                );
                fit_label(
                    p,
                    360.,
                    272.,
                    Align2::CENTER_CENTER,
                    &format!("{}:{}", config.host, config.port),
                    white,
                    600.,
                );
                hint(332., &format!("local_air_{}", config.suffix));
                if config.format == Format::Qingping {
                    hint(380., "qingping/<MAC>/up");
                }
                hint(427., text(Key::MqttPlain));
                air_ui::widget::footer::Actions {
                    cancel: text(Key::Cancel),
                    action: text(Key::MqttApply),
                    kind: Button::Primary,
                    cancel_enabled: true,
                    action_enabled: true,
                }
                .paint(p, settings::FOOTER);
            }
        }
    }
}

#[test]
fn shared_settings_tiles_and_transparent_switches() {
    let mut ui = Egui::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.load_broker_profile(Default::default());
    for (page, filled) in [
        (
            Page::Broker(View::Main),
            [false, true, true, true, true, true],
        ),
        (
            Page::Broker(View::Format),
            [true, true, false, false, false, false],
        ),
        (Page::PrivateCloud, [false, true, false, true, true, false]),
        (Page::Screen, [false, false, true, true, false, false]),
        (Page::Navigation, [false, false, true, true, true, false]),
        (Page::AutoOff, [true, true, true, false, false, false]),
    ] {
        ui.app.navigation.page = page;
        ui.render(&mut frame).unwrap();
        let bg = frame[0];
        for (i, expected) in filled.into_iter().enumerate() {
            let y = 120 + 100 * i;
            assert_eq!(
                frame[(y + 40) * SIDE + 42] != bg,
                expected,
                "{page:?} row {i}"
            );
            if expected {
                assert_eq!(frame[(y + 40) * SIDE + 29], bg);
                assert_ne!(frame[(y + 40) * SIDE + 31], bg);
                assert_ne!(frame[(y + 40) * SIDE + 688], bg);
                assert_eq!(frame[(y + 40) * SIDE + 690], bg);
                assert_ne!(frame[(y + 1) * SIDE + 100], bg);
                assert_ne!(frame[(y + 78) * SIDE + 100], bg);
            }
            assert_eq!(frame[(y + 90) * SIDE + 100], bg);
        }
    }
}
