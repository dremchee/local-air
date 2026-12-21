//! The owner's TVOC reset, as in SnowApp's TVOCRunner::restoreSensor. The
//! panel only numbers the request in the display profile. The station clears
//! the saved baseline, repeats iaq_init and reports the run it acted on as
//! `tvoc_reset_run`. Its four-hour countdown is the regular TVOC startup page.
use super::View;
use crate::locale::Key;
use crate::screen::Preferences;
use crate::ui::widgets::Button;
use crate::ui::*;
use crate::{app::App, nav::Page};

/// The run the station acted on. None when it offers no reset.
#[cfg(test)]
pub(crate) fn parse(state: &Value) -> Option<u64> {
    state.get("tvoc_reset_run")?.as_u64()
}

/// Saved, not yet acted on by the station.
pub(crate) fn starting(prefs: &Preferences, applied: u64) -> bool {
    prefs.tvoc_reset_run > applied
}

impl Egui {
    /// The real TVOC page. False when the station offers no reset.
    pub(super) fn tvoc_reset_page(&self, p: &Painter) -> bool {
        let Some(applied) = self.app.editors.offset.tvoc else {
            return false;
        };
        let prefs = &self.app.screen.prefs;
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
            .paint(p, crate::settings::FOOTER);
        } else {
            air_ui::widget::footer::Action {
                text: locale.text(Key::Reset),
                kind: Button::Primary,
                enabled: !self.app.screen.save_error,
            }
            .paint(p, crate::settings::FOOTER);
        }
        true
    }

    /// The confirmation with the four-hour warning.
    pub(super) fn tvoc_confirm_page(&self, p: &Painter) {
        let locale = self.app.screen.prefs.locale;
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
        .paint(p, crate::settings::FOOTER);
    }
}

impl App {
    /// None: not a reset tap, the caller continues.
    pub(super) fn tvoc_input(&mut self, view: View, start: Pos2, end: Pos2) -> Option<bool> {
        let applied = self.editors.offset.tvoc?;
        match view {
            // The startup page replaces the button while the sensor warms up.
            View::ResetTvoc if self.editors.offset.tvoc_warming => Some(false),
            View::ResetTvoc => {
                let prefs = &self.screen.prefs;
                if !crate::settings::footer_tapped(start, end)
                    || starting(prefs, applied)
                    || self.screen.save_error
                {
                    return Some(false);
                }
                self.navigation.page = Page::Offset(View::TvocConfirm);
                Some(true)
            }
            View::TvocConfirm => {
                match crate::settings::dialog_choice(start, end) {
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
