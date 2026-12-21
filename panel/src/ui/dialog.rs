//! Shared full-screen messages, painted by the UI kit dialog. Pages own the
//! actions.
use super::*;
use air_ui::widget::dialog::Message;

pub(super) enum Dialog {
    Wifi,
    Timeout,
    Reset,
    Warning,
    Air,
    Install,
    Success,
    Sensor,
    Power,
}

impl Dialog {
    fn artwork(self) -> (&'static str, Color32) {
        let amber = color::DIALOG_NOTICE;
        let coral = color::DIALOG_WARNING;
        match self {
            Self::Wifi => ("dialog-wifi", amber),
            Self::Timeout => ("dialog-clock", amber),
            Self::Reset => ("dialog-reset", ACCENT),
            Self::Warning => ("dialog-warning", coral),
            Self::Install => ("dialog-install", ACCENT),
            Self::Success => ("dialog-success", ACCENT),
            Self::Air => ("dialog-air", ACCENT),
            Self::Sensor => ("dialog-sensor", coral),
            Self::Power => ("dialog-power", amber),
        }
    }
}

impl Egui {
    pub(super) fn dialog_message(&self, p: &Painter, kind: Dialog, title: &str, body: &str) {
        self.dialog_at(p, kind, title, body, 330.);
    }

    pub(super) fn dialog_at(&self, p: &Painter, kind: Dialog, title: &str, body: &str, mid: f32) {
        let (icon, tint) = kind.artwork();
        let texture = &self.icons[icon];
        let icon = air_ui::icon::Icon {
            texture: texture.id(),
            size: texture.size_vec2(),
            tint,
        };
        Message { icon, title, body }.paint(p, mid);
    }
}

#[test]
fn messages_fit_above_the_actions_in_every_language() {
    use crate::{
        locale::Locale,
        offset, reset,
        wifi::{self, Failure},
    };
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.connectivity.wifi.selected.ssid = "Connect".into();
    for locale in Locale::ALL {
        ui.app.screen.prefs.locale = locale;
        for (page, failure) in [
            (Page::Wifi(wifi::View::Error), Some(Failure::Unsupported)),
            (Page::Wifi(wifi::View::Error), Some(Failure::Timeout)),
            (Page::Reset(reset::View::Main), None),
            (Page::Reset(reset::View::Confirm), None),
            (Page::Reset(reset::View::Busy), None),
            (Page::Offset(offset::View::Co2Confirm), None),
            (Page::Offset(offset::View::TvocConfirm), None),
            (Page::Wifi(wifi::View::Confirm), None),
        ] {
            ui.app.navigation.page = page;
            ui.app.connectivity.wifi.failure = failure;
            ui.render(&mut frame).unwrap();
            let bg = layers::PANEL_BACKGROUND;
            let rows = frame.as_chunks::<SIDE>().0;
            assert!(
                rows[..45]
                    .iter()
                    .chain(&rows[600..620])
                    .flatten()
                    .all(|px| *px == bg),
                "{locale:?} {page:?}"
            );
            assert!(
                rows[..600]
                    .iter()
                    .all(|row| row[..52].iter().chain(&row[668..]).all(|px| *px == bg)),
                "{locale:?} {page:?}"
            );
            assert!(frame[..600 * SIDE].contains(&[255; 4]));
            assert!(frame[620 * SIDE..].contains(&[255; 4]));
        }
    }
}
