//! The buttons at the bottom of a page: one action across the footer, or
//! Cancel on the left and the action on the right. The same rectangles
//! paint the buttons and answer taps.
use super::Button;
use crate::layout;
use egui::{pos2, vec2, Painter, Pos2, Rect};

/// One button across the footer.
pub struct Action<'a> {
    pub text: &'a str,
    pub kind: Button,
    /// A dimmed button still reports taps: the page decides whether its
    /// action can run now.
    pub enabled: bool,
}

impl Action<'_> {
    pub fn paint(&self, p: &Painter, footer: Rect) {
        self.kind.paint(p, footer, self.text, self.enabled);
    }
}

/// Whether a tap from `start` to `end` stayed on the single footer button.
pub fn tapped(footer: Rect, start: impl Into<Pos2>, end: impl Into<Pos2>) -> bool {
    let (start, end) = (start.into(), end.into());
    footer.contains(start) && footer.contains(end)
}

/// Cancel on the left and the action on the right of `footer`.
pub fn buttons(footer: Rect) -> (Rect, Rect) {
    let width = (footer.width() - 4. * layout::INSET) / 2.;
    let button = |x| Rect::from_min_size(pos2(x, footer.top()), vec2(width, footer.height()));
    (
        button(footer.left() + layout::INSET),
        button(footer.right() - layout::INSET - width),
    )
}

/// Which button of `footer` a tap from `start` to `end` landed on: `false`
/// for Cancel, `true` for the action.
pub fn choice(footer: Rect, start: impl Into<Pos2>, end: impl Into<Pos2>) -> Option<bool> {
    let (start, end) = (start.into(), end.into());
    let (cancel, action) = buttons(footer);
    let hit = |r: Rect| r.contains(start) && r.contains(end);
    if hit(cancel) {
        Some(false)
    } else if hit(action) {
        Some(true)
    } else {
        None
    }
}

/// Cancel and the action side by side.
pub struct Actions<'a> {
    pub cancel: &'a str,
    pub action: &'a str,
    /// Primary, or destructive for an action that cannot be undone.
    pub kind: Button,
    pub cancel_enabled: bool,
    pub action_enabled: bool,
}

impl Actions<'_> {
    pub fn paint(&self, p: &Painter, footer: Rect) {
        let (cancel, action) = buttons(footer);
        Button::Secondary.paint(p, cancel, self.cancel, self.cancel_enabled);
        self.kind.paint(p, action, self.action, self.action_enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_action_needs_both_ends_on_it() {
        let footer = Rect::from_min_size(pos2(30., 620.), vec2(660., 80.));
        assert!(tapped(footer, footer.center(), footer.left_top()));
        assert!(!tapped(footer, footer.center(), pos2(360., 610.)));
    }

    #[test]
    fn taps_find_the_button_they_start_and_end_on() {
        let footer = Rect::from_min_size(pos2(30., 620.), vec2(660., 80.));
        let (cancel, action) = buttons(footer);
        assert_eq!(cancel.width(), action.width());
        assert_eq!(cancel.left(), 60.);
        assert_eq!(action.right(), 660.);
        let (c, a) = (cancel.center(), action.center());
        assert_eq!(choice(footer, c, c), Some(false));
        assert_eq!(choice(footer, a, a), Some(true));
        assert_eq!(choice(footer, c, a), None);
        assert_eq!(choice(footer, pos2(360., 660.), pos2(360., 660.)), None);
    }
}
