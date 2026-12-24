//! The buttons at the bottom of a page: one action across the footer, or
//! Cancel on the left and the action on the right. The same rectangles
//! paint the buttons and answer taps.
use super::Button;
use crate::{
    geometry::{Area, Point},
    layout,
};
use egui::{Painter, Rect};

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
pub fn tapped(footer: Area, start: impl Into<Point>, end: impl Into<Point>) -> bool {
    footer.contains(start.into()) && footer.contains(end.into())
}

/// Cancel on the left and the action on the right of `footer`.
pub fn buttons(footer: Area) -> (Area, Area) {
    let width = (footer.width() - 4. * layout::INSET) / 2.;
    let button = |x| Area::new(x, footer.min.y, width, footer.height());
    (
        button(footer.min.x + layout::INSET),
        button(footer.max.x - layout::INSET - width),
    )
}

/// Which button of `footer` a tap from `start` to `end` landed on: `false`
/// for Cancel, `true` for the action.
pub fn choice(footer: Area, start: impl Into<Point>, end: impl Into<Point>) -> Option<bool> {
    let (start, end) = (start.into(), end.into());
    let (cancel, action) = buttons(footer);
    let hit = |r: Area| r.contains(start) && r.contains(end);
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
        let (cancel, action) = buttons(footer.into());
        Button::Secondary.paint(p, cancel.into(), self.cancel, self.cancel_enabled);
        self.kind
            .paint(p, action.into(), self.action, self.action_enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::point;

    #[test]
    fn a_single_action_needs_both_ends_on_it() {
        let footer = Area::new(30., 620., 660., 80.);
        assert!(tapped(footer, footer.center(), footer.min));
        assert!(!tapped(footer, footer.center(), point(360., 610.)));
    }

    #[test]
    fn taps_find_the_button_they_start_and_end_on() {
        let footer = Area::new(30., 620., 660., 80.);
        let (cancel, action) = buttons(footer);
        assert_eq!(cancel.width(), action.width());
        assert_eq!(cancel.min.x, 60.);
        assert_eq!(action.max.x, 660.);
        let (c, a) = (cancel.center(), action.center());
        assert_eq!(choice(footer, c, c), Some(false));
        assert_eq!(choice(footer, a, a), Some(true));
        assert_eq!(choice(footer, c, a), None);
        assert_eq!(choice(footer, point(360., 660.), point(360., 660.)), None);
    }
}
