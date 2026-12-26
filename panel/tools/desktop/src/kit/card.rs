use super::{
    button::{button, icon_button, Style},
    icon,
    text::paragraph,
    theme::{BUTTON, DIM, FONT, RADIUS, SURFACE, TEXT},
};
use crate::notice::{Kind, Notice};
use egui::{pos2, vec2, Rect, Stroke, StrokeKind, Ui};

/// The start of the text, after the mark.
const FROM: f32 = 44.;

/// What the user did to a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touched {
    Close,
    Logs,
}

/// A notice, `width` wide, that ends at `bottom`. An error leads to the log.
pub fn card(ui: &Ui, width: f32, bottom: f32, notice: &Notice) -> (Rect, Option<Touched>) {
    let error = notice.kind == Kind::Error;
    // The end of a long message is in the log.
    let words = paragraph(ui, &notice.text, TEXT, FONT, 20., width - FROM - 40., 4);
    let action = if error { BUTTON + 10. } else { 0. };
    let height = words.size().y + 24. + action;
    let rect = Rect::from_min_max(pos2(0., bottom - height), pos2(width, bottom));
    let border = Stroke::new(1_f32, DIM);
    ui.painter()
        .rect(rect, RADIUS, SURFACE, border, StrokeKind::Inside);
    icon::mark(ui, rect.min + vec2(22., 22.), notice.kind);
    ui.painter().galley(rect.min + vec2(FROM, 12.), words, TEXT);
    let corner = rect.right_top() + vec2(-20., 22.);
    if icon_button(ui, ("close", notice.topic), corner, icon::cross).clicked() {
        return (rect, Some(Touched::Close));
    }
    let at = rect.left_bottom() + vec2(FROM, -BUTTON - 12.);
    let logs = Rect::from_min_size(at, vec2(104., BUTTON));
    let open = error && button(ui, logs, "Open Logs", Style::Primary);
    (rect, open.then_some(Touched::Logs))
}
