//! The TVOC reset page and its confirmation.
use crate::locale::Key;
use crate::offset::tvoc_reset::starting;
use crate::ui::widgets::Button;
use crate::ui::*;

impl Egui {
    /// The real TVOC page. False when the station offers no reset.
    pub(super) fn tvoc_reset_page(&self, app: &App, p: &Painter) -> bool {
        let Some(applied) = app.editors.offset.tvoc else {
            return false;
        };
        let prefs = &app.screen.prefs;
        let locale = prefs.locale;
        let info = locale
            .text(Key::SensorResetDuration)
            .replace("{duration}", locale.text(Key::FourHours));
        typography::BODY
            .layout(p, &info, 660., Color32::WHITE)
            .paint(p, pos2(30., 120.));
        if starting(prefs, applied) {
            air_ui::widget::footer::Action {
                text: locale.text(Key::SensorResetRunning),
                kind: Button::Secondary,
                enabled: false,
            }
            .paint(p, crate::ui::settings::FOOTER);
        } else {
            air_ui::widget::footer::Action {
                text: locale.text(Key::Reset),
                kind: Button::Primary,
                enabled: !app.screen.save_error,
            }
            .paint(p, crate::ui::settings::FOOTER);
        }
        true
    }

    /// The confirmation with the four-hour warning.
    pub(super) fn tvoc_confirm_page(&self, app: &App, p: &Painter) {
        let locale = app.screen.prefs.locale;
        self.dialog_message(
            p,
            Dialog::Sensor,
            &locale.text(Key::SensorResetAsk).replace("{sensor}", "tVOC"),
            locale.text(Key::TvocResetWarning),
        );
        air_ui::widget::footer::Actions {
            cancel: locale.text(Key::Cancel),
            action: locale.text(Key::Reset),
            kind: Button::Destructive,
            cancel_enabled: true,
            action_enabled: true,
        }
        .paint(p, crate::ui::settings::FOOTER);
    }
}
