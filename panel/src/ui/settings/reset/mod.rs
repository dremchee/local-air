//! Confirm a full settings reset. The navigation layer never writes
//! preferences or changes the live profile before the save succeeds.
mod view;
use crate::input::geometry::Point;
use crate::{app::App, nav::Page};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Main,
    Confirm,
    Busy,
}

impl App {
    pub(crate) fn reset_input(&mut self, view: View, start: Point, end: Point) -> bool {
        if self.navigation.page != Page::Reset(view) || self.maintenance.reset_pending {
            return false;
        }
        let Some(confirm) = super::dialog_choice(start, end) else {
            return false;
        };
        if !confirm {
            self.navigation.go_back(match view {
                View::Main | View::Busy => Page::Menu,
                View::Confirm => Page::Reset(View::Main),
            });
        } else if !self.screen.save_error {
            match view {
                View::Main | View::Busy => {
                    // Both actions occupy the same space. Ignore a second
                    // contact begun during the double-tap interval.
                    self.maintenance.reset_ready_at =
                        self.navigation.motion.now + std::time::Duration::from_millis(400);
                    self.navigation.page = Page::Reset(View::Confirm);
                }
                View::Confirm => self.maintenance.reset_pending = true,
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
    use crate::input::geometry::point;
    use crate::touch::Pointer;
    use std::time::Duration;
    const ACTION: Point = point(525., 660.);
    const CANCEL: Point = point(195., 660.);
    const READY: Duration = Duration::from_millis(500);
    const BACK: Point = point(60., 60.);

    fn open() -> App {
        let mut nav = App::default();
        nav.navigation.page = Page::Reset(View::Main);
        nav.screen.prefs.pm25.enabled = true;
        nav.screen.prefs.locale = crate::locale::Locale::It;
        nav
    }

    fn tap(nav: &mut App, pos: Point) -> bool {
        nav.input(Pointer::Down(pos));
        nav.input(Pointer::Up(pos))
    }

    #[test]
    fn only_a_second_explicit_tap_requests_a_reset_without_mutating_the_profile() {
        let mut nav = open();
        let before = nav.screen.prefs;
        assert!(tap(&mut nav, ACTION));
        assert_eq!(nav.navigation.page, Page::Reset(View::Confirm));
        assert!(!nav.input_at(Pointer::Up(ACTION), READY));
        nav.input_at(Pointer::Down(ACTION), READY);
        assert!(!nav.maintenance.reset_pending);
        assert!(nav.input_at(Pointer::Up(ACTION), READY));
        assert!(nav.maintenance.reset_pending);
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
        assert_eq!(nav.navigation.page, Page::Reset(View::Confirm));
        assert!(!nav.maintenance.reset_pending);
        assert!(tap(&mut nav, CANCEL));
        assert_eq!(nav.navigation.page, Page::Reset(View::Main));
        assert!(!tap(&mut nav, BACK));
        assert!(tap(&mut nav, CANCEL));
        assert_eq!(nav.navigation.page, Page::Menu);
        assert!(!nav.maintenance.reset_pending);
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
        nav.input_at(Pointer::Down(point(385., 660.)), READY);
        assert!(!nav.input_at(Pointer::Up(point(394., 660.)), READY));
        nav.input_at(Pointer::Down(ACTION), READY);
        nav.input_at(Pointer::Cancel, READY);
        assert!(!nav.input_at(Pointer::Up(ACTION), READY));
        assert_eq!(nav.navigation.page, Page::Reset(View::Confirm));
        assert!(!nav.maintenance.reset_pending);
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
        assert_eq!(nav.navigation.page, Page::Menu);
        assert!(!nav.maintenance.reset_pending);
        assert_eq!(nav.screen.prefs, before);
    }
}
