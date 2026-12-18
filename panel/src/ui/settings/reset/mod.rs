//! Reset just the local display profile. The navigation layer never writes
//! preferences or changes the live profile before the save succeeds.
mod view;
use crate::nav::{Navigation, Page};
use egui::{pos2, vec2, Pos2, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Main,
    Confirm,
}

/// Shared by the settings and sensor dialogs. Cancel left, action right.
pub(crate) fn buttons() -> (Rect, Rect) {
    let button =
        |x| Rect::from_min_size(pos2(x, crate::ui::widgets::DIALOG_BUTTONS), vec2(270., 80.));
    (button(60.), button(390.))
}

impl Navigation {
    pub(crate) fn reset_input(&mut self, view: View, start: Pos2, end: Pos2) -> bool {
        if self.page != Page::Reset(view) || self.reset_pending {
            return false;
        }
        let hit = |rect: Rect| rect.contains(start) && rect.contains(end);
        let (cancel, action) = buttons();
        if hit(cancel) {
            self.go_back(match view {
                View::Main => Page::Menu,
                View::Confirm => Page::Reset(View::Main),
            });
        } else if hit(action) && !self.screen.save_error {
            match view {
                View::Main => {
                    // Both actions occupy the same space. Ignore a second
                    // contact begun during the double-tap interval.
                    self.reset_ready_at = self.motion.now + std::time::Duration::from_millis(400);
                    self.page = Page::Reset(View::Confirm);
                }
                View::Confirm => self.reset_pending = true,
            }
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::touch::Pointer;

    use std::time::Duration;
    const ACTION: Pos2 = pos2(525., 660.);
    const CANCEL: Pos2 = pos2(195., 660.);
    const READY: Duration = Duration::from_millis(500);
    const BACK: Pos2 = pos2(60., 60.);

    fn open() -> Navigation {
        let mut nav = Navigation::default();
        nav.page = Page::Reset(View::Main);
        nav.screen.prefs.pm25_enabled = true;
        nav.screen.prefs.locale = crate::locale::Locale::It;
        nav
    }

    fn tap(nav: &mut Navigation, pos: Pos2) -> bool {
        nav.input(Pointer::Down(pos));
        nav.input(Pointer::Up(pos))
    }

    #[test]
    fn only_a_second_explicit_tap_requests_a_reset_without_mutating_the_profile() {
        let mut nav = open();
        let before = nav.screen.prefs;
        assert!(tap(&mut nav, ACTION));
        assert_eq!(nav.page, Page::Reset(View::Confirm));
        assert!(!nav.input_at(Pointer::Up(ACTION), READY));
        nav.input_at(Pointer::Down(ACTION), READY);
        assert!(!nav.reset_pending);
        assert!(nav.input_at(Pointer::Up(ACTION), READY));
        assert!(nav.reset_pending);
        assert_eq!(nav.screen.prefs, before);
        assert!(!tap(&mut nav, CANCEL));
        assert!(!tap(&mut nav, ACTION));
    }

    #[test]
    fn double_tap_and_cancel_leave_settings_untouched() {
        let mut nav = open();
        let before = nav.screen.prefs;
        assert!(tap(&mut nav, ACTION));
        nav.input_at(Pointer::Down(ACTION), Duration::from_millis(100));
        assert!(!nav.input_at(Pointer::Up(ACTION), READY));
        assert_eq!(nav.page, Page::Reset(View::Confirm));
        assert!(!nav.reset_pending);
        assert!(tap(&mut nav, CANCEL));
        assert_eq!(nav.page, Page::Reset(View::Main));
        assert!(!tap(&mut nav, BACK));
        assert!(tap(&mut nav, CANCEL));
        assert_eq!(nav.page, Page::Menu);
        assert!(!nav.reset_pending);
        assert_eq!(nav.screen.prefs, before);
    }

    #[test]
    fn dragging_leaving_button_and_losing_contact_do_not_confirm() {
        let mut nav = open();
        assert!(tap(&mut nav, ACTION));
        nav.input_at(Pointer::Down(ACTION), READY);
        nav.input_at(Pointer::Move(CANCEL), READY);
        nav.input_at(Pointer::Move(ACTION), READY);
        assert!(!nav.input_at(Pointer::Up(ACTION), READY));
        nav.input_at(Pointer::Down(pos2(385., 660.)), READY);
        assert!(!nav.input_at(Pointer::Up(pos2(394., 660.)), READY));
        nav.input_at(Pointer::Down(ACTION), READY);
        nav.input_at(Pointer::Cancel, READY);
        assert!(!nav.input_at(Pointer::Up(ACTION), READY));
        assert_eq!(nav.page, Page::Reset(View::Confirm));
        assert!(!nav.reset_pending);
    }

    #[test]
    fn failed_save_prevents_reset_even_if_it_happens_during_a_tap() {
        let mut nav = open();
        let before = nav.screen.prefs;
        assert!(tap(&mut nav, ACTION));
        nav.input_at(Pointer::Down(ACTION), READY);
        nav.screen.save_error = true;
        assert!(!nav.input_at(Pointer::Up(ACTION), READY));
        assert!(tap(&mut nav, CANCEL));
        assert!(!tap(&mut nav, ACTION));
        assert!(tap(&mut nav, CANCEL));
        assert_eq!(nav.page, Page::Menu);
        assert!(!nav.reset_pending);
        assert_eq!(nav.screen.prefs, before);
    }
}
