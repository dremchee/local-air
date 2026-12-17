use crate::mqtt_panel::Status;
use crate::settings;
use crate::ui::widgets::{fit_label, Button};
use crate::ui::*;
use mqtt_profile::Format;

impl Egui {
    pub(in crate::ui) fn mqtt_page(&self, p: &Painter) -> bool {
        let detail = match self.nav.page {
            Page::Broker(view) => {
                self.broker_page(p, view);
                return true;
            }
            Page::PrivateCloud => false,
            Page::MqttInfo => true,
            _ => return false,
        };
        let locale = self.nav.screen.prefs.locale;
        let text = |k| locale.text(k);
        let white = Color32::WHITE;
        let muted = Color32::from_white_alpha(150);
        self.image(p, "back", 30., 30.);
        fit_label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            text(if detail {
                Key::MqttSettings
            } else {
                Key::PrivateCloud
            }),
            white,
            555.,
        );
        let state = self.nav.mqtt_status_key();
        let refresh = if self.nav.mqtt_refresh {
            Key::MqttChecking
        } else if detail {
            Key::MqttRefreshInfo
        } else {
            Key::MqttRefresh
        };
        if !detail {
            self.plain_row(p, 0, text(Key::MqttStatus), text(state));
            let reconnect = self.nav.wifi_reconnect.label();
            let action = reconnect.unwrap_or(refresh);
            Button::Secondary.paint(
                p,
                settings::row(1),
                text(action),
                reconnect.is_none() || action == Key::WifiReconnect,
            );
            self.option(p, settings::top(3), text(Key::LocalMqtt), "", None);
            self.option(p, settings::top(4), text(Key::MqttSettings), "", None);
            if let Some(label) = self.nav.mqtt_report.label() {
                Button::Secondary.paint(p, settings::row(5), text(label), label == Key::MqttReport);
            }
        } else {
            Button::Secondary.paint(p, settings::row(0), text(refresh), true);
        }
        let hint = match &self.nav.mqtt {
            _ if detail && self.nav.mqtt_applying() => Key::MqttApplying,
            Status::Unknown | Status::ProfileError | Status::Pending | Status::Disabled => {
                let Some(hint) = self.nav.mqtt_hint() else {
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
                        Color32::from_white_alpha(51),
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
                    Color32::from_white_alpha(51),
                );
                return true;
            }
            Status::Configured { connected, .. } => {
                self.plain_row(
                    p,
                    2,
                    text(Key::MqttPublish),
                    text(if *connected {
                        Key::MqttEnabled
                    } else {
                        Key::MqttDisconnected
                    }),
                );
                return true;
            }
        };
        fit_label(
            p,
            60.,
            settings::row(if detail { 1 } else { 2 }).center().y,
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
        let n = &self.nav;
        let e = &n.broker;
        let config = &e.draft;
        let text = |key| n.screen.prefs.locale.text(key);
        let white = Color32::WHITE;
        let muted = Color32::from_rgb(157, 158, 174);
        let title = match view {
            View::Auth => Key::MqttAuth,
            View::Format => Key::MqttFormat,
            View::Input(f) => f.label(),
            _ => Key::LocalMqtt,
        };
        self.back(p, 30., n.page.keyboard());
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
        if e.load || e.failed || n.mqtt_cli {
            header(60.);
            hint(
                325.,
                text(if e.failed {
                    Key::MqttApplyError
                } else if n.mqtt_cli {
                    Key::MqttManaged
                } else {
                    Key::MqttChecking
                }),
            );
            return;
        }
        let row =
            |i, label, value: &str| self.option(p, settings::top(i), text(label), value, None);
        match view {
            View::Main => {
                let message = match e.message {
                    Some(k) if k != Key::SettingsSaved => Some(k),
                    _ if n.broker_needs_sync() => Some(Key::MqttSyncPending),
                    _ if n.mqtt == Status::ProfileError => Some(Key::MqttApplyError),
                    _ if e.changed() => None,
                    _ if n.mqtt == Status::Pending => Some(Key::MqttApplying),
                    _ if config.revision > 0 && n.mqtt_revision.is_none() && !n.mqtt_refresh => {
                        Some(Key::MqttRestart)
                    }
                    _ if config.revision > 0 && n.mqtt_revision != Some(config.revision) => {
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
                self.switch_row(p, 0, "MQTT", config.enabled, true);
                row(1, Key::MqttBroker, &config.host.to_string());
                row(2, Key::MqttPort, &config.port.to_string());
                row(3, Key::MqttSuffix, &config.suffix);
                row(
                    4,
                    Key::MqttAuth,
                    text(if !config.valid_auth() {
                        Key::MqttInvalidAuth
                    } else if config.username.is_empty() {
                        Key::MqttAnonymous
                    } else {
                        Key::MqttEnabled
                    }),
                );
                let local_ha;
                row(
                    5,
                    Key::MqttFormat,
                    match config.format {
                        Format::LocalAir if config.discovery => {
                            local_ha = format!("{} + HA", text(Key::MqttLocal));
                            &local_ha
                        }
                        Format::LocalAir => text(Key::MqttLocal),
                        Format::Qingping => "Qingping",
                    },
                );
            }
            View::Format => {
                header(60.);
                let native = config.format == Format::LocalAir;
                self.option(p, settings::top(0), text(Key::MqttLocal), "", Some(native));
                self.option(p, settings::top(1), "Qingping", "", Some(!native));
                if n.mqtt_legacy {
                    hint(560., text(Key::MqttNeedsUpdate));
                }
                if native {
                    self.switch_row(p, 2, "Home Assistant Discovery", config.discovery, true);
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
                let name = &config.username;
                let visible = if name.chars().count() > 16 {
                    format!("{}…", name.chars().take(15).collect::<String>())
                } else {
                    name.clone()
                };
                row(0, Key::MqttUsername, &visible);
                row(
                    1,
                    Key::Password,
                    if config.password.is_empty() {
                        ""
                    } else {
                        "••••••••"
                    },
                );
                Button::Secondary.paint(p, settings::row(2), text(Key::MqttClearAuth), true);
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
                Button::Secondary.paint(
                    p,
                    Rect::from_min_size(pos2(60., widgets::DIALOG_BUTTONS), vec2(270., 80.)),
                    text(Key::Cancel),
                    true,
                );
                Button::Primary.paint(
                    p,
                    Rect::from_min_size(pos2(390., widgets::DIALOG_BUTTONS), vec2(270., 80.)),
                    text(Key::MqttApply),
                    true,
                );
            }
        }
    }
}

#[test]
fn shared_settings_tiles_and_transparent_switches() {
    let mut ui = Egui::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.nav.load_broker_profile(Default::default());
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
        ui.nav.page = page;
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
