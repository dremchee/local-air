use crate::locale::Key;
use crate::reset::View;
use crate::ui::widgets::Button;
use crate::ui::*;
use air_ui::widget::footer::Actions;

impl Egui {
    pub(in crate::ui) fn reset_page(&self, p: &Painter) -> bool {
        let Page::Reset(view) = self.app.navigation.page else {
            return false;
        };
        let screen = &self.app.screen;
        let locale = screen.prefs.locale;
        let (title, body) = if screen.save_error {
            (Key::ResetUnavailable, Key::ResetFailed)
        } else {
            match view {
                View::Main => (Key::ResetSettings, Key::ResetScope),
                View::Busy => (Key::ResetUnavailable, Key::WebBusy),
                View::Confirm => (Key::ResetQuestion, Key::ResetPreserved),
            }
        };

        let icon = if screen.save_error || view == View::Confirm {
            Dialog::Warning
        } else {
            Dialog::Reset
        };
        self.dialog_message(p, icon, locale.text(title), locale.text(body));

        let (kind, next) = match view {
            View::Main | View::Busy => (Button::Primary, Key::Continue),
            View::Confirm => (Button::Destructive, Key::Reset),
        };
        Actions {
            cancel: locale.text(Key::Cancel),
            action: locale.text(next),
            kind,
            cancel_enabled: !self.app.maintenance.reset_pending,
            action_enabled: !self.app.maintenance.reset_pending && !screen.save_error,
        }
        .paint(p, settings::FOOTER);
        true
    }
}
