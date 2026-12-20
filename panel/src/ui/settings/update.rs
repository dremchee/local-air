//! On-device updates and the separate diagnostic recovery prompt.
use crate::ui::widgets::fit_font;
use crate::ui::*;

const WHITE: Color32 = Color32::WHITE;
const MUTED: Color32 = Color32::from_rgb(161, 163, 177);

use crate::web::{installation::Phase as InstallPhase, Phase};
use std::time::Instant;

impl Navigation {
    fn needs_install_restart(&self) -> bool {
        self.firmware.phase == Phase::Disabled && self.installation.phase == InstallPhase::Done
    }

    pub(crate) fn update_input(&mut self, start: Pos2, end: Pos2) -> bool {
        let row = |i| settings::hit(i, start, end);
        let phase = self.firmware.phase;
        if phase == Phase::Confirm {
            if row(5) {
                return self.firmware.cancel();
            }
            return row(4) && self.firmware.approve(Instant::now());
        }
        if row(5) {
            if self.needs_install_restart() {
                self.go_to(Page::Installation);
                return true;
            }
            return if phase == Phase::Ready {
                self.firmware.review(Instant::now())
            } else {
                self.firmware.check()
            };
        }
        false
    }
}

impl Egui {
    pub(in crate::ui) fn update_page(&self, p: &Painter) -> bool {
        if self.nav.page != Page::Update {
            return false;
        }
        self.firmware_view(p, false);
        true
    }

    pub(in crate::ui) fn firmware_view(&self, p: &Painter, restore: bool) {
        let t = |k| self.nav.screen.prefs.locale.text(k);
        let fw = &self.nav.firmware;
        let phase = fw.phase;
        let confirm = matches!(phase, Phase::Confirm | Phase::ConfirmStock);

        self.page_header(
            p,
            t(if restore {
                Key::StockRestore
            } else {
                Key::SystemUpdate
            }),
        );
        let line = |y, text: &str, size, color| {
            p.text(
                pos2(360., y),
                Align2::CENTER_CENTER,
                text,
                fit_font(p, text, size, 630.),
                color,
            );
        };
        let version = format!("Local Air {}", env!("CARGO_PKG_VERSION"));
        let green = Color32::from_rgb(87, 220, 166);
        let ready = phase == Phase::Ready && !restore;
        let restart = !restore && self.nav.needs_install_restart();
        if !restore
            && matches!(
                phase,
                Phase::Idle | Phase::Ready | Phase::Current | Phase::Checking | Phase::Network
            )
        {
            let status = match phase {
                Phase::Current => Some((t(Key::OtaCurrent).to_owned(), green)),
                Phase::Checking => Some((t(Key::OtaChecking).to_owned(), MUTED)),
                Phase::Network => Some((
                    t(Key::ConnectionFailed).to_owned(),
                    Color32::from_rgb(255, 147, 151),
                )),
                Phase::Ready => fw
                    .release()
                    .map(|r| (format!("{} · {}", t(Key::OtaReady), r.version), green)),
                _ => None,
            };
            // Centre the visible group between the back button and the footer.
            let center = (90. + settings::FOOTER.top()) / 2.;
            let version_offset = 98.;
            let status_offset = 70.;
            let bottom = version_offset
                + if status.is_some() {
                    status_offset + 15.
                } else {
                    20.
                };
            let icon = pos2(360., (center - (bottom - 25.) / 2.).round());
            if phase == Phase::Current {
                let stroke = egui::Stroke::new(4_f32, green);
                p.circle_stroke(icon, 23., stroke);
                let check = [
                    icon + vec2(-10., 0.),
                    icon + vec2(-3., 7.),
                    icon + vec2(10., -7.),
                ];
                p.add(egui::Shape::line(check.to_vec(), stroke));
                for point in check {
                    p.circle_filled(point, 2., green);
                }
            } else {
                self.image(p, "upgrade", icon.x - 28., icon.y - 28.);
            }
            line(icon.y + version_offset, &version, 40., WHITE);
            if let Some((text, color)) = status {
                line(icon.y + version_offset + status_offset, &text, 30., color);
            }
        } else if !restore {
            line(150., &version, 40., WHITE);
            if let Some(r) = fw.release().filter(|_| phase == Phase::Confirm) {
                line(
                    205.,
                    &format!("{} · {}", t(Key::OtaReady), r.version),
                    30.,
                    green,
                );
            }
        }
        let status = match phase {
            Phase::Idle | Phase::Checking | Phase::Current | Phase::Network | Phase::Ready => None,
            Phase::Disabled if restart => Some(Key::InstallRestart),
            Phase::Disabled => Some(Key::LocalUpdate),
            Phase::Confirm => Some(Key::OtaAsk),
            Phase::ConfirmStock => Some(Key::StockQuestion),
            Phase::Returning => Some(Key::StockReturning),
            Phase::StockFailed => Some(Key::StockFailed),
            Phase::Installing | Phase::Pending => Some(Key::OtaPending),
            Phase::Trial => Some(Key::TrialDisplay),
            Phase::RolledBack => Some(Key::OtaRollback),
            Phase::Power => Some(Key::OtaPower),
            Phase::Space => Some(Key::OtaSpace),
            Phase::Failed => Some(Key::OtaFailed),
        };
        if let Some(key) = status {
            let body = typography::BODY.layout(p, t(key), 600., WHITE);
            let note = confirm.then(|| {
                typography::NOTE.layout(
                    p,
                    t(if restore {
                        Key::OtaPower
                    } else {
                        Key::OtaRequirements
                    }),
                    600.,
                    MUTED,
                )
            });
            let top = if restore {
                settings::TOP
            } else if confirm {
                230.
            } else {
                200.
            };
            let end = settings::row(if confirm { 4 } else { 5 }).top() - settings::GAP;
            let height = body.height + note.as_ref().map_or(0., |n| typography::GAP + n.height);
            debug_assert!(height <= end - top, "{key:?} needs {height} px");
            let y = (top + (end - top - height) / 2.).round();
            let bottom = body.paint(p, pos2(60., y));
            if let Some(note) = note {
                note.paint(p, pos2(60., bottom + typography::GAP));
            }
        }
        use widgets::Button;
        if confirm {
            let stock = phase == Phase::ConfirmStock;
            let (button, key) = if stock {
                (Button::Destructive, Key::StockShort)
            } else {
                (Button::Primary, Key::OtaConfirm)
            };
            button.paint(p, settings::row(4), t(key), true);
            Button::Secondary.paint(p, settings::FOOTER, t(Key::Cancel), true);
        } else if !restore {
            let button = if ready || restart {
                Button::Primary
            } else {
                Button::Secondary
            };
            button.paint(
                p,
                settings::FOOTER,
                t(if restart {
                    Key::Restart
                } else if ready {
                    Key::OtaInstall
                } else if phase == Phase::Network {
                    Key::Retry
                } else {
                    Key::OtaCheck
                }),
                ready || restart || fw.can_check(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{locale::Locale, touch::Pointer};

    #[test]
    fn unavailable_ota_ignores_the_button() {
        let mut n = Navigation::co2();
        n.page = Page::Update;
        let point = pos2(360., 627.);
        n.input(Pointer::Down(point));
        assert!(!n.input(Pointer::Up(point)));
        assert_eq!(n.firmware.phase, Phase::Disabled);
    }

    #[test]
    fn only_a_current_release_has_the_green_check() {
        let mut ui = Egui::new().unwrap();
        ui.nav.page = Page::Update;
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for phase in [Phase::Idle, Phase::Current, Phase::Ready, Phase::Network] {
            ui.nav.firmware.phase = phase;
            ui.render(&mut pixels).unwrap();
            let green = pixels[120 * SIDE..340 * SIDE]
                .iter()
                .filter(|pixel| pixel[1] > 170 && pixel[2] < 130)
                .count();
            assert_eq!(green > 100, phase == Phase::Current);
        }
    }

    #[test]
    fn update_content_uses_only_visible_lines_in_every_language() {
        let mut ui = Egui::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        for locale in Locale::ALL {
            if locale.chinese() && !ui.nav.cjk {
                continue;
            }
            ui.nav.screen.prefs.locale = locale;
            ui.nav.page = Page::Update;
            for phase in [Phase::Idle, Phase::Current, Phase::Checking, Phase::Network] {
                ui.nav.firmware.phase = phase;
                ui.render(&mut pixels).unwrap();
                let mut ink = (120..600).filter(|&y| {
                    pixels[y * SIDE..(y + 1) * SIDE]
                        .iter()
                        .any(|&v| v != pixels[0])
                });
                let middle = (ink.next().unwrap() + ink.next_back().unwrap()) as f32 / 2.;
                assert!(
                    (middle - 355.).abs() <= 5.,
                    "{locale:?} {phase:?}: {middle}"
                );
            }
            for phase in [Phase::Confirm, Phase::ConfirmStock] {
                if phase == Phase::ConfirmStock {
                    ui.nav.page = Page::Diagnostics(crate::about::Diagnostic::Restore);
                }
                ui.nav.firmware.phase = phase;
                ui.render(&mut pixels).unwrap();
                assert!(
                    pixels[500 * SIDE..520 * SIDE]
                        .iter()
                        .all(|&v| v == pixels[0]),
                    "{locale:?} {phase:?}"
                );
            }
        }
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
