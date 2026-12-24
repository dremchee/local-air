//! A full-screen message: an icon on a tinted circle, a one-line title and
//! wrapped body text. Its buttons are a [`footer`](super::footer).
use crate::{color, icon::Icon, label::fit_font, text};
use egui::{pos2, Color32, Painter, Rect};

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
