use crate::locale::Key;
use crate::system::Power;
use crate::ui::widgets::fit_font;
use crate::ui::*;
impl Egui {
    pub(in crate::ui) fn power_page(&self, app: &App, p: &Painter) -> bool {
        let center = pos2(360., 360.);
        let text = |y, msg: Key, size, alpha| {
            let msg = app.screen.prefs.locale.text(msg);
            p.text(
                pos2(360., y),
                Align2::CENTER_CENTER,
                msg,
                fit_font(p, msg, size, 640.),
                Color32::from_white_alpha(alpha),
            );
        };
        match app.power {
            Power::Closed => return false,
            Power::Menu => {
                self.image(p, "poweroff", 320., 320.);
                text(448., Key::PowerOff, 30., 179);
                if app.can_shutdown && app.supply.is_some_and(system::Supply::external) {
                    text(531., Key::ChargingMode, 24., 170);
                }
            }
            Power::Requested | Power::Waiting => {
                self.spinner(app, p, center.into(), "loading", 100., 1000);
            }
            Power::Unavailable | Power::Failed => {
                text(
                    330.,
                    if app.power == Power::Unavailable {
                        Key::PowerOffUnavailable
                    } else {
                        Key::PowerOffFailed
                    },
                    30.,
                    255,
                );
                text(392., Key::TapToReturn, 25., 179);
            }
        }
        true
    }
}
