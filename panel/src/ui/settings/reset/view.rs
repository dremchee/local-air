use crate::locale::Key;
use crate::reset::View;
use crate::ui::widgets::{fit_label, Button};
use crate::ui::*;

impl Egui {
    pub(in crate::ui) fn reset_page(&self, p: &Painter) -> bool {
        let Page::Reset(view) = self.nav.page else {
            return false;
        };
        let screen = &self.nav.screen;
        let locale = screen.prefs.locale;
        let (title, body) = if screen.save_error {
            (Key::ResetUnavailable, Key::ResetFailed)
        } else {
            match view {
                View::Main => (Key::ResetSettings, Key::ResetScope),
                View::Confirm => (Key::ResetQuestion, Key::ResetPreserved),
            }
        };

        // QMsgPage panel and QButton footer. Wrap the local reset explanation
        // instead of eliding the scope of the operation on the small screen.
        self.image(p, "back", 30., 30.);
        let panel = Rect::from_min_size(pos2(60., 110.), vec2(600., 360.));
        p.rect_filled(panel, 24., Color32::WHITE);
        let ink = Color32::from_gray(102);
        let mut job = egui::text::LayoutJob::simple(
            locale.text(body).to_owned(),
            FontId::proportional(26.),
            ink,
            500.,
        );
        job.halign = egui::Align::Center;
        let message = p.layout_job(job);
        let top = (panel.center().y - (message.size().y + 56.) / 2.).round();
        fit_label(
            p,
            360.,
            top + 18.,
            Align2::CENTER_CENTER,
            locale.text(title),
            Color32::BLACK,
            500.,
        );
        p.galley(pos2(360., top + 56.), message, ink);

        let (cancel, action) = view.buttons();
        let (style, next) = match view {
            View::Main => (Button::Primary, Key::Continue),
            View::Confirm => (Button::Secondary, Key::Reset),
        };
        Button::Secondary.paint(p, cancel, locale.text(Key::Cancel), !self.nav.reset_pending);
        style.paint(
            p,
            action,
            locale.text(next),
            !self.nav.reset_pending && !screen.save_error,
        );
        true
    }
}
