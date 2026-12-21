use super::*;
use crate::app::App;
use air_ui::widget::list::{Item, Line, List};
use egui::{ColorImage, Id, TextureOptions};
use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};
use widgets::{fit_label, Button};

/// Side of the box the QR plaque, quiet zone included, is fitted into. Seven
/// pixel modules at version 2, six at version 3.
const QR_BOX: usize = 240;
const QR_TOP: f32 = 222.;

/// Level L keeps every IPv4 address at version 2, the sparsest grid for a
/// phone camera. A higher level is used when it fits the same version. None
/// when the text needs more than version 3.
fn encode(text: &str) -> Option<QrCode> {
    let segments = [QrSegment::make_bytes(text.as_bytes())];
    QrCode::encode_segments_advanced(
        &segments,
        QrCodeEcc::Low,
        Version::new(1),
        Version::new(3),
        None,
        true,
    )
    .ok()
}

/// Black modules on a white plaque with a four-module quiet zone. Every
/// module is a whole number of pixels, so the texture is drawn 1:1.
fn qr_image(qr: &QrCode) -> ColorImage {
    let size = qr.size() as usize;
    let modules = size + 8;
    let scale = QR_BOX / modules;
    let side = modules * scale;
    let mut image = ColorImage::filled([side, side], Color32::WHITE);
    for y in 0..size {
        for x in 0..size {
            if !qr.get_module(x as i32, y as i32) {
                continue;
            }
            for py in (y + 4) * scale..(y + 5) * scale {
                let row = py * side;
                image.pixels[row + (x + 4) * scale..row + (x + 5) * scale].fill(Color32::BLACK);
            }
        }
    }
    image
}

impl App {
    /// The web access page: one switch that starts the web interface. The
    /// address, the QR code and approvals are drawn below it.
    pub(crate) fn web_list(&self) -> List<'static, ()> {
        let line = Line::Switch {
            name: self.screen.prefs.locale.text(Key::WebStart),
            on: self.screen.prefs.web_enabled,
            available: true,
        };
        List::new(settings::LIST_ROWS, vec![Item::new(line, ())])
    }
}

impl Egui {
    /// Draws the QR for the address and returns false when it does not fit.
    /// The texture is kept in egui memory and rebuilt only for a new address.
    fn web_qr(&self, p: &Painter, address: &str) -> bool {
        let id = Id::new("web_qr");
        let ctx = p.ctx();
        let cached = ctx.data(|d| d.get_temp::<(String, Option<TextureHandle>)>(id));
        let texture = match cached {
            Some((key, texture)) if key == address => texture,
            _ => {
                let texture = encode(address)
                    .map(|qr| ctx.load_texture("web_qr", qr_image(&qr), TextureOptions::NEAREST));
                ctx.data_mut(|d| d.insert_temp(id, (address.to_owned(), texture.clone())));
                texture
            }
        };
        let Some(texture) = texture else {
            return false;
        };
        let size = texture.size_vec2();
        let x = ((crate::SIDE as f32 - size.x) / 2.).floor();
        p.image(
            texture.id(),
            Rect::from_min_size(pos2(x, QR_TOP), size),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        true
    }

    pub(super) fn web_page(&self, p: &Painter) -> bool {
        if self.app.navigation.page != Page::Web {
            return false;
        }
        let web = &self.app.connectivity.web;
        let t = |k| self.app.screen.prefs.locale.text(k);
        let white = Color32::WHITE;
        let muted = color::variant::MUTED_WEB;
        self.page_header(p, t(Key::WebAccess));
        let enabled = self.app.screen.prefs.web_enabled;
        self.app.web_list().paint(p, self.marks(), |y, on| {
            self.app.navigation.motion.switch(y, on)
        });
        let label =
            |y, s: &str, color| fit_label(p, 360., y, Align2::CENTER_CENTER, s, color, 620.);
        if let Some(req) = &web.pending {
            use crate::web::Purpose;
            let action = match &req.purpose {
                Purpose::Login => Key::WebApprove,
                Purpose::Restore => Key::WebBackupRestore,
                Purpose::Install(version) => {
                    label(445., version, muted);
                    Key::WebFirmwareInstall
                }
            };
            label(290., t(action), white);
            label(373., &req.peer, white);
            air_ui::widget::footer::Actions {
                cancel: t(Key::WebDeny),
                action: t(Key::WebAllow),
                kind: Button::Primary,
                cancel_enabled: true,
                action_enabled: true,
            }
            .paint(p, settings::FOOTER);
        } else if self.app.screen.save_error {
            label(342., t(Key::SaveError), muted);
        } else if web.failed {
            label(342., t(Key::WebError), muted);
        } else if !enabled {
            label(342., t(Key::Disabled), muted);
        } else if web.address.is_empty() {
            label(342., t(Key::WifiNoAddress), muted);
        } else {
            // The QR is centred under the switch and pushes the text down.
            let [open, address, initial] = if self.web_qr(p, &web.address) {
                [518., 574., 638.]
            } else {
                [265., 332., 420.]
            };
            label(open, t(Key::WebOpen), muted);
            label(address, &web.address, white);
            if web.initial {
                label(
                    initial,
                    &format!("{}   root / root", t(Key::WebDefault)),
                    white,
                );
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ipv4_address_fits_version_2_with_7_px_modules() {
        let qr = encode("http://255.255.255.255").unwrap();
        assert_eq!(qr.version().value(), 2);
        let image = qr_image(&qr);
        assert_eq!(image.size, [231, 231]);
        // The quiet zone is white and the top left finder starts after it.
        let at = |x: usize, y: usize| image.pixels[y * 231 + x];
        assert_eq!(at(27, 27), Color32::WHITE);
        assert_eq!(at(28, 28), Color32::BLACK);
        assert_eq!(at(35, 35), Color32::WHITE);
        assert!(encode(&"a".repeat(54)).is_none());
    }
}
