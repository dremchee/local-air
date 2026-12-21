//! On-device updates and the separate diagnostic recovery prompt.
use crate::input::geometry::Point;
use crate::ui::widgets::fit_font;
use crate::ui::*;

const WHITE: Color32 = Color32::WHITE;

use crate::{
    app::installation::Phase as InstallPhase,
    services::online::{lcd::Phase, Failure as OnlineFailure},
};
use std::time::Instant;

impl App {
    fn needs_install_restart(&self) -> bool {
        self.maintenance.firmware.phase == Phase::Disabled
            && self.maintenance.installation.phase == InstallPhase::Done
    }

    pub(crate) fn update_input(&mut self, start: Point, end: Point) -> bool {
        let row = |i| settings::hit(i, start, end);
        let phase = self.maintenance.firmware.phase;
        if phase == Phase::Confirm {
            if settings::footer_tapped(start, end) {
                return self.maintenance.firmware.cancel();
            }
            return row(4) && self.maintenance.firmware.approve(Instant::now());
        }
        if settings::footer_tapped(start, end) {
            if self.needs_install_restart() {
                self.go_to(Page::Installation);
                return true;
            }
            return if self.maintenance.firmware.can_download() {
                self.maintenance.firmware.download()
            } else if phase == Phase::Ready || self.maintenance.firmware.retry_install() {
                self.maintenance.firmware.review(Instant::now())
            } else {
                self.maintenance.firmware.check()
            };
        }
        false
    }
}

impl Egui {
    pub(in crate::ui) fn update_page(&self, app: &App, p: &Painter) -> bool {
        if app.navigation.page != Page::Update {
            return false;
        }
        self.firmware_view(app, p, false);
        true
    }

    pub(in crate::ui) fn firmware_view(&self, app: &App, p: &Painter, restore: bool) {
        let t = |k| app.screen.prefs.locale.text(k);
        let fw = &app.maintenance.firmware;
        let phase = fw.phase;
        let confirm = matches!(phase, Phase::Confirm | Phase::ConfirmStock);

        use widgets::Button;
        if !restore && phase == Phase::Disabled && !app.needs_install_restart() {
            // Without the update store nothing here works, so say how to
            // turn it on instead of showing a button that does nothing.
            self.back(p, 30., false);
            let body = format!("{} {}", t(Key::LocalUpdate), t(Key::WebUpdateUnavailable));
            let version = format!("Local Air {}", env!("CARGO_PKG_VERSION"));
            self.dialog_message(p, Dialog::Install, &version, &body);
            return;
        }
        if !restore {
            let error = match phase {
                Phase::CheckFailed(reason) | Phase::DownloadFailed(reason) => {
                    let title = if matches!(phase, Phase::DownloadFailed(_)) {
                        Key::OtaDownloadFailed
                    } else {
                        Key::WebOnlineFailed
                    };
                    let (icon, body) = match reason {
                        OnlineFailure::Busy => (Dialog::Timeout, Key::WebBusy),
                        OnlineFailure::Network => (Dialog::Wifi, Key::WebError),
                        OnlineFailure::Invalid => (Dialog::Warning, Key::WebOnlineInvalid),
                        OnlineFailure::Storage => (Dialog::Warning, Key::OtaSpace),
                    };
                    Some((icon, title, body))
                }
                Phase::Power => Some((Dialog::Power, Key::OtaFailed, Key::OtaPower)),
                Phase::Space => Some((Dialog::Warning, Key::OtaFailed, Key::OtaSpace)),
                Phase::Failed => Some((Dialog::Warning, Key::OtaFailed, Key::OtaUnchanged)),
                _ => None,
            };
            if let Some((icon, title, body)) = error {
                self.back(p, 30., false);
                self.dialog_message(p, icon, t(title), t(body));
                let action = if matches!(phase, Phase::DownloadFailed(_)) && !fw.can_download() {
                    Key::OtaCheck
                } else {
                    Key::Retry
                };
                air_ui::widget::footer::Action {
                    text: t(action),
                    kind: Button::Primary,
                    enabled: true,
                }
                .paint(p, settings::FOOTER);
                return;
            }
        }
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
        let green = color::SUCCESS;
        if !restore && matches!(phase, Phase::Available | Phase::Ready) {
            let available = phase == Phase::Available;
            if let Some(release) = fw.release() {
                line(190., &format!("Local Air {}", release.version), 42., WHITE);
                line(
                    254.,
                    t(if available {
                        Key::OtaReady
                    } else {
                        Key::OtaDownloaded
                    }),
                    30.,
                    green,
                );
                let mut notes = egui::text::LayoutJob::simple(
                    release.notes.trim().into(),
                    FontId::proportional(27.),
                    color::variant::MUTED_COOL,
                    600.,
                );
                notes.wrap.max_rows = 6;
                if let Some(section) = notes.sections.first_mut() {
                    section.format.line_height = Some(38.);
                }
                let galley = p.layout_job(notes);
                p.galley(pos2(60., 328.), galley, color::variant::MUTED_COOL);
            }
            air_ui::widget::footer::Action {
                text: t(if available {
                    Key::OtaDownload
                } else {
                    Key::OtaInstall
                }),
                kind: Button::Primary,
                enabled: true,
            }
            .paint(p, settings::FOOTER);
            return;
        }
        let restart = !restore && app.needs_install_restart();
        if !restore
            && matches!(
                phase,
                Phase::Idle | Phase::Current | Phase::Checking | Phase::Downloading
            )
        {
            let status = match phase {
                Phase::Current => Some((t(Key::OtaCurrent).to_owned(), green)),
                Phase::Checking => {
                    Some((t(Key::OtaChecking).to_owned(), color::variant::MUTED_COOL))
                }
                Phase::Downloading => Some((
                    t(Key::OtaDownloading).to_owned(),
                    color::variant::MUTED_COOL,
                )),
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
            if let Some(r) = fw.release().filter(|_| phase == Phase::Confirm) {
                line(166., &format!("Local Air {}", r.version), 40., WHITE);
            } else {
                line(150., &version, 40., WHITE);
            }
        }
        let status = match phase {
            Phase::Idle
            | Phase::Checking
            | Phase::Current
            | Phase::Available
            | Phase::Downloading
            | Phase::Ready
            | Phase::CheckFailed(_)
            | Phase::DownloadFailed(_) => None,
            Phase::Disabled => Some(Key::InstallRestart),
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
                    color::variant::MUTED_COOL,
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
        if confirm {
            let stock = phase == Phase::ConfirmStock;
            let (button, key) = if stock {
                (Button::Destructive, Key::StockShort)
            } else {
                (Button::Primary, Key::OtaConfirm)
            };
            button.paint(p, settings::row(4), t(key), true);
            air_ui::widget::footer::Action {
                text: t(Key::Cancel),
                kind: Button::Secondary,
                enabled: true,
            }
            .paint(p, settings::FOOTER);
        } else if !restore {
            let button = if restart {
                Button::Primary
            } else {
                Button::Secondary
            };
            air_ui::widget::footer::Action {
                text: t(if restart {
                    Key::Restart
                } else if phase == Phase::Downloading {
                    Key::OtaDownload
                } else {
                    Key::OtaCheck
                }),
                kind: button,
                enabled: restart || fw.can_check(),
            }
            .paint(p, settings::FOOTER);
        }
    }
}

#[cfg(test)]
mod tests;
