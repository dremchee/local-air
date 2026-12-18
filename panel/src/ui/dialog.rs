//! Shared full-screen messages. Pages own the actions and their touch targets.
use super::*;

pub(super) enum Dialog {
    Wifi,
    Timeout,
    Reset,
    Warning,
    Air,
    Sensor,
    Power,
}

impl Dialog {
    fn artwork(self) -> (&'static str, Color32) {
        let amber = Color32::from_rgb(255, 187, 83);
        let coral = Color32::from_rgb(255, 119, 124);
        match self {
            Self::Wifi => ("dialog-wifi", amber),
            Self::Timeout => ("dialog-clock", amber),
            Self::Reset => ("dialog-reset", Color32::from_rgb(125, 150, 255)),
            Self::Warning => ("dialog-warning", coral),
            Self::Air => ("dialog-air", Color32::from_rgb(64, 214, 249)),
            Self::Sensor => ("dialog-sensor", coral),
            Self::Power => ("dialog-power", amber),
        }
    }
}

impl Egui {
    pub(super) fn dialog_message(&self, p: &Painter, kind: Dialog, title: &str, body: &str) {
        const WIDTH: f32 = 600.;
        const INK: Color32 = Color32::from_rgb(194, 198, 218);
        let font = widgets::fit_font(p, title, 42., WIDTH);
        let heading = p.layout_no_wrap(title.into(), font, Color32::WHITE);
        let mut size = 30.;
        let message = loop {
            let mut job =
                egui::text::LayoutJob::simple(body.into(), FontId::proportional(size), INK, WIDTH);
            job.halign = egui::Align::Center;
            let g = p.layout_job(job);
            if g.size().y <= 245. || size <= 22. {
                break g;
            }
            size -= 1.;
        };
        // Centre the group above the footer, including long sensor warnings.
        let diameter = 144.;
        let height = diameter + 36. + heading.size().y + 20. + message.size().y;
        let top = (330. - height / 2.).round();
        let center = pos2(360., top + diameter / 2.);
        let (icon, tint) = kind.artwork();
        p.circle_filled(center, diameter / 2., tint.gamma_multiply(0.13));
        let texture = &self.icons[icon];
        p.image(
            texture.id(),
            Rect::from_center_size(center, texture.size_vec2()),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            tint,
        );
        let y = top + diameter + 36.;
        let body_y = y + heading.size().y + 20.;
        p.galley(
            pos2((360. - heading.size().x / 2.).round(), y),
            heading,
            Color32::WHITE,
        );
        p.galley(pos2(360., body_y), message, INK);
    }
}

#[test]
fn messages_fit_above_the_actions_in_every_language() {
    use crate::{
        locale::Locale,
        offset, reset,
        wifi::{self, Failure},
    };
    let mut ui = Egui::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.nav.wifi.selected.ssid = "Connect".into();
    for locale in Locale::ALL {
        ui.nav.screen.prefs.locale = locale;
        for (page, failure) in [
            (Page::Wifi(wifi::View::Error), Some(Failure::Unsupported)),
            (Page::Wifi(wifi::View::Error), Some(Failure::Timeout)),
            (Page::Reset(reset::View::Main), None),
            (Page::Reset(reset::View::Confirm), None),
            (Page::Offset(offset::View::Co2Confirm), None),
            (Page::Offset(offset::View::TvocConfirm), None),
            (Page::Wifi(wifi::View::Confirm), None),
        ] {
            ui.nav.page = page;
            ui.nav.wifi.failure = failure;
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
