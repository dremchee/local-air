use super::*;
use widgets::{fit_label, Button};
impl Egui {
    pub(super) fn web_page(&self, p: &Painter) -> bool {
        if self.nav.page != Page::Web {
            return false;
        }
        let web = &self.nav.web;
        let t = |k| self.nav.screen.prefs.locale.text(k);
        let white = Color32::WHITE;
        let muted = Color32::from_rgb(172, 176, 200);
        self.image(p, "back", 30., 30.);
        fit_label(
            p,
            130.,
            60.,
            Align2::LEFT_CENTER,
            t(Key::WebAccess),
            white,
            550.,
        );
        let enabled = self.nav.screen.prefs.web_enabled;
        self.switch_row(p, 0, t(Key::WebStart), enabled, true);
        let label =
            |y, s: &str, color| fit_label(p, 360., y, Align2::CENTER_CENTER, s, color, 620.);
        if let Some(req) = &web.pending {
            label(290., t(Key::WebApprove), white);
            label(373., &req.peer, white);
            for (x, key, style) in [
                (60., Key::WebDeny, Button::Secondary),
                (390., Key::WebAllow, Button::Primary),
            ] {
                style.paint(
                    p,
                    Rect::from_min_size(pos2(x, 530.), vec2(270., 80.)),
                    t(key),
                    true,
                );
            }
        } else if self.nav.screen.save_error {
            label(342., t(Key::SaveError), muted);
        } else if web.failed {
            label(342., t(Key::WebError), muted);
        } else if !enabled {
            label(342., t(Key::Disabled), muted);
        } else if web.address.is_empty() {
            label(342., t(Key::WifiNoAddress), muted);
        } else {
            label(265., t(Key::WebOpen), muted);
            label(332., &web.address, white);
            if web.initial {
                label(
                    420.,
                    &format!("{}   root / root", t(Key::WebDefault)),
                    white,
                );
            }
            label(514., "SHA-256", muted);
            for (i, line) in web.fingerprint.as_bytes().chunks(32).enumerate() {
                label(
                    568. + 48. * i as f32,
                    std::str::from_utf8(line).unwrap_or(""),
                    muted,
                );
            }
        }
        true
    }
}
