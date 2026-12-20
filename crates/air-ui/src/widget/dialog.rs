//! A full-screen message with its actions in the footer: an icon on a
//! tinted circle, a one-line title and wrapped body text, then Cancel on the
//! left and the action on the right. The same rectangles paint the buttons
//! and answer taps.
use super::Button;
use crate::{color, icon::Icon, label::fit_font, layout, text};
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect};

const WIDTH: f32 = 600.;
const TITLE: f32 = 42.;
const CIRCLE: f32 = 144.;
/// From the circle to the title.
const SPACE: f32 = 36.;
/// The circle is the icon's color at this strength.
const CIRCLE_ALPHA: f32 = 0.13;
const CENTER_X: f32 = 360.;

pub struct Message<'a> {
    /// The artwork, tinted with the color of the message.
    pub icon: Icon,
    pub title: &'a str,
    pub body: &'a str,
}

impl Message<'_> {
    /// Paint the group centered on `middle`, the height above the footer.
    pub fn paint(&self, p: &Painter, middle: f32) {
        let font = fit_font(p, self.title, TITLE, WIDTH);
        let heading = p.layout_no_wrap(self.title.into(), font, color::TEXT);
        let message = text::BODY.centered(p, self.body, WIDTH, color::variant::INK);
        let height = CIRCLE + SPACE + heading.size().y + text::PARAGRAPH_GAP + message.height;
        let top = (middle - height / 2.).round();
        let center = pos2(CENTER_X, top + CIRCLE / 2.);
        let tint = self.icon.tint;
        p.circle_filled(center, CIRCLE / 2., tint.gamma_multiply(CIRCLE_ALPHA));
        self.icon
            .paint(p, Rect::from_center_size(center, self.icon.size).min);
        let y = top + CIRCLE + SPACE;
        let body_y = y + heading.size().y + text::PARAGRAPH_GAP;
        p.galley(
            pos2((CENTER_X - heading.size().x / 2.).round(), y),
            heading,
            Color32::WHITE,
        );
        message.paint(p, pos2(CENTER_X, body_y));
    }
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
pub fn choice(footer: Rect, start: Pos2, end: Pos2) -> Option<bool> {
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

/// The two footer buttons of a dialog.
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
