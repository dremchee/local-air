//! The owner's TVOC reset, as in SnowApp's TVOCRunner::restoreSensor. The
//! panel only numbers the request in the display profile. The station clears
//! the saved baseline, repeats iaq_init and reports the run it acted on as
//! `tvoc_reset_run`. Its four-hour countdown is the regular TVOC startup page.
use super::View;
use crate::locale::Key;
use crate::nav::{Navigation, Page};
use crate::screen::Preferences;
use crate::ui::widgets::{fit_label, Button};
use crate::ui::*;

/// The run the station acted on. None when it offers no reset.
pub(crate) fn parse(state: &Value) -> Option<u64> {
    state.get("tvoc_reset_run")?.as_u64()
}

/// Saved, not yet acted on by the station.
pub(crate) fn starting(prefs: &Preferences, applied: u64) -> bool {
    prefs.tvoc_reset_run > applied
}

fn button() -> Rect {
    Rect::from_min_size(pos2(60., 620.), vec2(600., 80.))
}

impl Egui {
    /// The real TVOC page. False when the station offers no reset.
    pub(super) fn tvoc_reset_page(&self, p: &Painter) -> bool {
        let Some(applied) = self.nav.offset.tvoc else {
            return false;
        };
        let prefs = &self.nav.screen.prefs;
        let locale = prefs.locale;
        let info = locale
            .text(Key::SensorResetDuration)
            .replace("{duration}", locale.text(Key::FourHours));
        let body = p.layout(info, FontId::proportional(30.), Color32::WHITE, 660.);
        p.galley(pos2(30., 120.), body, Color32::WHITE);
        if starting(prefs, applied) {
            Button::Secondary.paint(p, button(), locale.text(Key::SensorResetRunning), false);
        } else {
            Button::Primary.paint(
                p,
                button(),
                locale.text(Key::Reset),
                !self.nav.screen.save_error,
            );
        }
        true
    }

    /// The confirmation with the four-hour warning.
    pub(super) fn tvoc_confirm_page(&self, p: &Painter) {
        let locale = self.nav.screen.prefs.locale;
        self.image(p, "back", 30., 30.);
        let panel = Rect::from_min_size(pos2(60., 110.), vec2(600., 400.));
        p.rect_filled(panel, 24., Color32::WHITE);
        let ink = Color32::from_gray(102);
        let mut job = egui::text::LayoutJob::simple(
            locale.text(Key::TvocResetWarning).to_owned(),
            FontId::proportional(25.),
            ink,
            520.,
        );
        job.halign = egui::Align::Center;
        let message = p.layout_job(job);
        let top = (panel.center().y - (message.size().y + 56.) / 2.).round();
        fit_label(
            p,
            360.,
            top + 18.,
            Align2::CENTER_CENTER,
            &locale.text(Key::SensorResetAsk).replace("{sensor}", "tVOC"),
            Color32::BLACK,
            520.,
        );
        p.galley(pos2(360., top + 56.), message, ink);
        let (cancel, confirm) = crate::reset::View::Main.buttons();
        Button::Secondary.paint(p, cancel, locale.text(Key::Cancel), true);
        Button::Primary.paint(p, confirm, locale.text(Key::Reset), true);
    }
}

impl Navigation {
    /// None: not a reset tap, the caller continues.
    pub(super) fn tvoc_input(&mut self, view: View, start: Pos2, end: Pos2) -> Option<bool> {
        let applied = self.offset.tvoc?;
        let hit = |r: Rect| r.contains(start) && r.contains(end);
        match view {
            // The startup page replaces the button while the sensor warms up.
            View::ResetTvoc if self.offset.tvoc_warming => Some(false),
            View::ResetTvoc => {
                let prefs = &self.screen.prefs;
                if !hit(button()) || starting(prefs, applied) || self.screen.save_error {
                    return Some(false);
                }
                self.page = Page::Offset(View::TvocConfirm);
                Some(true)
            }
            View::TvocConfirm => {
                let (cancel, confirm) = crate::reset::View::Main.buttons();
                if hit(confirm) {
                    let prefs = &mut self.screen.prefs;
                    // Continue above the station's run after lost preferences.
                    prefs.tvoc_reset_run = prefs.tvoc_reset_run.max(applied) + 1;
                } else if !hit(cancel) {
                    return Some(false);
                }
                self.page = Page::Offset(View::ResetTvoc);
                Some(true)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
