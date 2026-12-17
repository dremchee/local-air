//! System update page: checks local release files, with no vendor OTA requests.
use crate::ui::widgets::{fit_font, fit_label};
use crate::ui::*;
use crate::update::State;

const WHITE: Color32 = Color32::WHITE;
const MUTED: Color32 = Color32::from_rgb(161, 163, 177);

fn paragraph(p: &Painter, y: f32, text: &str, color: Color32, height: f32) {
    let mut size = 27.;
    loop {
        let g = p.layout(text.to_owned(), FontId::proportional(size), color, 600.);
        if g.size().y <= height || size <= 21. {
            debug_assert!(g.size().y <= height, "{text}");
            p.galley(pos2(60., y), g, color);
            break;
        }
        size -= 1.;
    }
}

impl Egui {
    pub(in crate::ui) fn update_page(&self, p: &Painter) -> bool {
        if self.nav.page != Page::Update {
            return false;
        }
        let t = |k| self.nav.screen.prefs.locale.text(k);
        self.image(p, "back", 30., 30.);
        fit_label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            t(Key::SystemUpdate),
            WHITE,
            550.,
        );
        let state = self.nav.update.state();
        let kind = if self.nav.update.trial() {
            Key::TrialDisplay
        } else {
            Key::BaseDisplay
        };
        let status = match state {
            State::Checking => Key::MqttChecking,
            State::Passed => Key::FilesValid,
            State::Failed => Key::CheckFailed,
            State::Unavailable => Key::CheckUnavailable,
            State::Idle => Key::Application,
        };
        let color = match state {
            State::Failed => Color32::from_rgb(255, 139, 130),
            State::Passed => Color32::from_rgb(87, 220, 166),
            _ => WHITE,
        };
        // Same 100 px circular indicator and centered version as CheckUpdate.qml.
        p.circle_stroke(pos2(360., 210.), 47., egui::Stroke::new(4_f32, color));
        self.image(p, "upgrade", 332., 182.);
        fit_label(p, 360., 325., Align2::CENTER_CENTER, t(status), color, 615.);
        let version = if self.nav.update.ids().is_some() {
            format!("{}  ·  {}", env!("CARGO_PKG_VERSION"), t(kind))
        } else {
            format!("air-display {}  ·  {}", env!("CARGO_PKG_VERSION"), t(kind))
        };
        p.text(
            pos2(360., 380.),
            Align2::CENTER_CENTER,
            &version,
            fit_font(p, &version, 26., 610.),
            MUTED,
        );
        if let Some((station, panel)) = self.nav.update.ids() {
            let builds = format!("air-display {panel}  ·  local-air {station}");
            p.text(
                pos2(360., 425.),
                Align2::CENTER_CENTER,
                &builds,
                fit_font(p, &builds, 26., 610.),
                WHITE,
            );
            paragraph(p, 475., t(Key::LocalUpdate), MUTED, 120.);
        } else {
            paragraph(p, 435., t(Key::LocalUpdate), MUTED, 135.);
        }
        let active = !matches!(state, State::Unavailable | State::Checking);
        widgets::Button::Primary.paint(p, settings::row(5), t(Key::CheckFiles), active);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{locale::Locale, touch::Pointer};

    #[test]
    fn unavailable_verification_ignores_the_button() {
        let mut n = Navigation::co2();
        n.page = Page::Update;
        let point = pos2(360., 627.);
        n.input(Pointer::Down(point));
        assert!(!n.input(Pointer::Up(point)));
        assert_eq!(n.update.state(), State::Unavailable);
    }

    #[test]
    fn update_page_fits_the_panel_in_each_language() {
        let mut ui = Egui::new().unwrap();
        let mut pix = vec![[0; 4]; SIDE * SIDE];
        ui.nav.page = Page::Update;
        for locale in Locale::ALL {
            if locale.chinese() && !ui.nav.cjk {
                continue;
            }
            ui.nav.screen.prefs.locale = locale;
            ui.render(&mut pix).unwrap();
            let bg = pix[0];
            assert!(pix[120 * SIDE..600 * SIDE].iter().any(|&v| v != bg));
            assert!(pix[crate::settings::row(5).bottom() as usize * SIDE..]
                .iter()
                .all(|&v| v == bg));
            assert!(pix
                .chunks(SIDE)
                .all(|row| row[699..].iter().all(|&v| v == bg)));
        }
    }
}
