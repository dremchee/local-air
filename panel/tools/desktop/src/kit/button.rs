use super::{
    clickable, icon,
    menu::{active, list, Item},
    place,
    text::elided,
    theme::{
        ACCENT, ACCENT_HOVER, DANGER, LABEL, NAME, ON_ACCENT, ON_DANGER, ON_SURFACE, RADIUS,
        SURFACE, TEXT,
    },
};
use egui::{pos2, vec2, Align2, Color32, Id, Pos2, Rect, Response, Ui};
use std::hash::Hash;

/// The look of a button, as on the display.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// The next step.
    Primary,
    Secondary,
    Destructive,
}

/// A button in `rect`. True on a click.
pub fn button(ui: &Ui, rect: Rect, name: &str, style: Style) -> bool {
    face(ui, rect, name, style).clicked()
}

/// A button that opens a list of actions, each with whether it can be
/// chosen now. Returns the place of the one picked.
pub fn dropdown(ui: &Ui, rect: Rect, name: &str, actions: &[(&str, bool)]) -> Option<usize> {
    let response = face(ui, rect, name, Style::Secondary);
    icon::opens(ui, pos2(rect.right() - 16., rect.center().y), NAME);
    let items: Vec<_> = actions
        .iter()
        .map(|(name, enabled)| Item {
            name,
            enabled: *enabled,
            apart: false,
        })
        .collect();
    list(&response, None, &items)
}

/// An icon to click, which lights up under the pointer.
pub fn icon_button(
    ui: &Ui,
    id: impl Hash,
    center: Pos2,
    icon: impl Fn(&Ui, Pos2, Color32),
) -> Response {
    let area = Rect::from_center_size(center, vec2(32., 32.));
    let response = clickable(ui, area, Id::new(("icon", id)));
    if response.hovered() {
        ui.painter()
            .rect_filled(area.shrink(2.), RADIUS, Color32::from_white_alpha(24));
    }
    icon(ui, center, if response.hovered() { TEXT } else { LABEL });
    response
}

fn face(ui: &Ui, rect: Rect, name: &str, style: Style) -> Response {
    let id = Id::new(("button", name, place(ui, rect.left(), rect.top())));
    let response = clickable(ui, rect, id);
    let (fill, ink) = match style {
        Style::Primary => (ACCENT, ON_ACCENT),
        Style::Secondary => (SURFACE, ON_SURFACE),
        Style::Destructive => (DANGER, ON_DANGER),
    };
    let fill = match (style, active(&response)) {
        (_, false) => fill,
        (Style::Primary, true) => ACCENT_HOVER,
        (_, true) => fill + Color32::from_additive_luminance(14),
    };
    ui.painter().rect_filled(rect, RADIUS, fill);
    let line = elided(ui, name, ink, rect.width() - 20.);
    let at = Align2::CENTER_CENTER.anchor_size(rect.center(), line.size());
    ui.painter().galley(at.min, line, ink);
    response
}
