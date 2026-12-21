//! The owner's TVOC reset, as in SnowApp's TVOCRunner::restoreSensor. The
//! panel only numbers the request in the display profile. The station clears
//! the saved baseline, repeats iaq_init and reports the run it acted on as
//! `tvoc_reset_run`. Its four-hour countdown is the regular TVOC startup page.
use super::View;
use crate::{app::App, input::geometry::Point, nav::Page, screen::Preferences, settings};

/// Saved, not yet acted on by the station.
pub(crate) fn starting(prefs: &Preferences, applied: u64) -> bool {
    prefs.tvoc_reset_run > applied
}

impl App {
    /// None: not a reset tap, the caller continues.
    pub(super) fn tvoc_input(&mut self, view: View, start: Point, end: Point) -> Option<bool> {
        let applied = self.editors.offset.tvoc?;
        match view {
            // The startup page replaces the button while the sensor warms up.
            View::ResetTvoc if self.editors.offset.tvoc_warming => Some(false),
            View::ResetTvoc => {
                let prefs = &self.screen.prefs;
                if !settings::footer_tapped(start, end)
                    || starting(prefs, applied)
                    || self.screen.save_error
                {
                    return Some(false);
                }
                self.navigation.page = Page::Offset(View::TvocConfirm);
                Some(true)
            }
            View::TvocConfirm => {
                match settings::dialog_choice(start, end) {
                    Some(true) => {
                        let prefs = &mut self.screen.prefs;
                        // Continue above the station's run after lost preferences.
                        prefs.tvoc_reset_run = prefs.tvoc_reset_run.max(applied) + 1;
                    }
                    Some(false) => {}
                    None => return Some(false),
                }
                self.navigation.step_back(Page::Offset(View::ResetTvoc));
                Some(true)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
