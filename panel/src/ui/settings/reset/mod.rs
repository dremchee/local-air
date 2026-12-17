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

impl View {
    // QMsgPage footer. Swap actions on the second page so a double tap
    // returns to the explanation instead of accepting a reset.
    pub(crate) fn buttons(self) -> (Rect, Rect) {
        let button =
            |x| Rect::from_min_size(pos2(x, crate::ui::widgets::DIALOG_BUTTONS), vec2(270., 80.));
        match self {
            Self::Main => (button(60.), button(390.)),
            Self::Confirm => (button(390.), button(60.)),
        }
    }
}

impl Navigation {
    pub(crate) fn reset_input(&mut self, view: View, start: Pos2, end: Pos2) -> bool {
        if self.page != Page::Reset(view) || self.reset_pending {
            return false;
        }
        let hit = |rect: Rect| rect.contains(start) && rect.contains(end);
        let (cancel, action) = view.buttons();
        if hit(cancel) || hit(Rect::from_min_size(Pos2::ZERO, vec2(120., 120.))) {
            self.go_back(match view {
                View::Main => Page::Menu,
                View::Confirm => Page::Reset(View::Main),
            });
        } else if hit(action) && !self.screen.save_error {
            match view {
                View::Main => self.page = Page::Reset(View::Confirm),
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

    const NEXT: Pos2 = pos2(525., 660.);
    const RESET: Pos2 = pos2(195., 660.);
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
        assert!(tap(&mut nav, NEXT));
        assert_eq!(nav.page, Page::Reset(View::Confirm));
        assert!(!nav.input(Pointer::Up(RESET)));
        nav.input(Pointer::Down(RESET));
        assert!(!nav.reset_pending);
        assert!(nav.input(Pointer::Up(RESET)));
        assert!(nav.reset_pending);
        assert_eq!(nav.screen.prefs, before);
        assert!(!tap(&mut nav, RESET));
        assert!(!tap(&mut nav, NEXT));
    }

    #[test]
    fn double_tap_back_and_cancel_leave_settings_untouched() {
        for cancel in [NEXT, BACK] {
            let mut nav = open();
            let before = nav.screen.prefs;
            assert!(tap(&mut nav, NEXT));
            assert!(tap(&mut nav, cancel));
            assert_eq!(nav.page, Page::Reset(View::Main));
            assert!(tap(&mut nav, if cancel == NEXT { RESET } else { BACK }));
            assert_eq!(nav.page, Page::Menu);
            assert!(!nav.reset_pending);
            assert_eq!(nav.screen.prefs, before);
        }
    }

    #[test]
    fn dragging_leaving_button_and_losing_contact_do_not_confirm() {
        let mut nav = open();
        assert!(tap(&mut nav, NEXT));
        nav.input(Pointer::Down(RESET));
        nav.input(Pointer::Move(NEXT));
        nav.input(Pointer::Move(RESET));
        assert!(!nav.input(Pointer::Up(RESET)));
        nav.input(Pointer::Down(pos2(335., 660.)));
        assert!(!nav.input(Pointer::Up(pos2(326., 660.))));
        nav.input(Pointer::Down(RESET));
        nav.input(Pointer::Cancel);
        assert!(!nav.input(Pointer::Up(RESET)));
        assert_eq!(nav.page, Page::Reset(View::Confirm));
        assert!(!nav.reset_pending);
    }

    #[test]
    fn failed_save_prevents_reset_even_if_it_happens_during_a_tap() {
        let mut nav = open();
        let before = nav.screen.prefs;
        assert!(tap(&mut nav, NEXT));
        nav.input(Pointer::Down(RESET));
        nav.screen.save_error = true;
        assert!(!nav.input(Pointer::Up(RESET)));
        assert!(tap(&mut nav, BACK));
        assert!(!tap(&mut nav, NEXT));
        assert!(tap(&mut nav, BACK));
        assert_eq!(nav.page, Page::Menu);
        assert!(!nav.reset_pending);
        assert_eq!(nav.screen.prefs, before);
    }
}
