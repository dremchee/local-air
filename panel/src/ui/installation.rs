use super::*;
use crate::web::installation::{Phase, ENTRY, OVERLAY_TOP, PRIMARY};
use widgets::Button;

impl Egui {
    pub(super) fn installation_entry(&self, app: &App, p: &Painter) {
        let dy = app.maintenance.installation.drag.round();
        // Shade the content without changing its layout.
        let [b, g, r, _] = layers::PANEL_BACKGROUND;
        let mut shade = egui::Mesh::default();
        for (y, alpha) in [(OVERLAY_TOP, 0), (ENTRY.min.y, 190), (720., 240)] {
            let color = Color32::from_rgba_unmultiplied(r, g, b, alpha);
            let i = shade.vertices.len() as u32;
            shade.colored_vertex(pos2(0., y + dy), color);
            shade.colored_vertex(pos2(720., y + dy), color);
            if i > 0 {
                shade.add_triangle(i - 2, i - 1, i);
                shade.add_triangle(i, i - 1, i + 1);
            }
        }
        p.add(shade);
        let t = |key| app.screen.prefs.locale.text(key);
        p.rect_filled(
            ENTRY.lowered(dy).into(),
            settings::RADIUS,
            settings::SURFACE,
        );
        let phase = app.maintenance.installation.pulse as f32 * std::f32::consts::TAU / 18.;
        let color = ACCENT.gamma_multiply(0.65 + 0.35 * phase.cos());
        p.circle_filled(pos2(66., 645. + dy), 7., color);
        p.text(
            pos2(92., 645. + dy),
            Align2::LEFT_CENTER,
            t(Key::Installation),
            FontId::proportional(33.),
            Color32::WHITE,
        );
        p.add(egui::Shape::line(
            vec![
                pos2(642., 631. + dy),
                pos2(656., 645. + dy),
                pos2(642., 659. + dy),
            ],
            egui::Stroke::new(4.5_f32, color::variant::INK),
        ));
    }

    pub(super) fn installation_page(&self, app: &App, p: &Painter) -> bool {
        let locale = app.screen.prefs.locale;
        let t = |key| locale.text(key);
        if app.navigation.page != Page::Installation {
            return false;
        }
        let phase = app.maintenance.installation.phase;
        match phase {
            Phase::Confirm => {
                self.back(p, 30., false);
                self.dialog_at(
                    p,
                    Dialog::Install,
                    t(Key::InstallAsk),
                    t(Key::InstallCheck),
                    259.,
                );
                Button::Primary.paint(p, PRIMARY.into(), t(Key::OtaInstall), true);
                Button::Secondary.paint(
                    p,
                    ENTRY.into(),
                    t(if app.maintenance.installation.stock {
                        Key::InstallRestore
                    } else {
                        Key::Cancel
                    }),
                    true,
                );
            }
            Phase::Restore => {
                self.dialog_at(
                    p,
                    Dialog::Reset,
                    t(Key::InstallRestore),
                    t(Key::InstallPreserve),
                    259.,
                );
                Button::Primary.paint(p, PRIMARY.into(), t(Key::StockShort), true);
                Button::Secondary.paint(p, ENTRY.into(), t(Key::Cancel), true);
            }
            Phase::Installing => {
                self.dialog_message(p, Dialog::Install, t(Key::Installation), t(Key::OtaPending))
            }
            Phase::Restoring | Phase::Returning => self.dialog_message(
                p,
                Dialog::Reset,
                t(Key::StockReturning),
                t(Key::OtaRequirements),
            ),
            Phase::Done | Phase::RestartPower | Phase::RestartFailed => {
                let (icon, title, body) = match phase {
                    Phase::RestartPower => (Dialog::Power, Key::RestartAsk, Key::OtaPower),
                    Phase::RestartFailed => {
                        (Dialog::Warning, Key::RestartFailed, Key::OtaRequirements)
                    }
                    _ => (Dialog::Success, Key::InstallFinished, Key::InstallRestart),
                };
                self.dialog_message(p, icon, t(title), t(body));
                Button::Primary.paint(p, ENTRY.into(), t(Key::Restart), true);
            }
            Phase::RestartRequested | Phase::Restarting => {
                self.spinner(app, p, pos2(360., 360.), "loading", 100., 1000)
            }
            Phase::Offline => {
                self.dialog_message(
                    p,
                    Dialog::Success,
                    t(Key::InstallFinished),
                    t(Key::LocalUpdate),
                );
                Button::Primary.paint(p, ENTRY.into(), t(Key::Done), true);
            }
            _ => {
                let title = if phase == Phase::RestoreFailed {
                    Key::StockFailed
                } else {
                    Key::InstallFailed
                };
                self.dialog_message(
                    p,
                    Dialog::Warning,
                    t(title),
                    t(if phase == Phase::Failed {
                        Key::InstallCheck
                    } else {
                        Key::OtaRequirements
                    }),
                );
                Button::Secondary.paint(p, ENTRY.into(), t(Key::Back), true);
            }
        }
        true
    }
}
