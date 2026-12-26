use super::{
    highlight, icon, label_area,
    text::{text, width},
    theme::{
        BASE, CHEVRON, DIM, DIVIDER, FAINT, ITEM, LABEL, POPUP, RADIUS, RIGHT, STRONG, TEXT, VALUE,
    },
};
use egui::{
    pos2, vec2, Frame, Popup, PopupCloseBehavior, RectAlign, Response, Sense, Stroke, Ui, Vec2,
};

/// The chosen option at the right edge. A click opens the list. Returns the
/// option picked now, the shown one included, so that a finished state can be
/// started again.
pub fn menu(ui: &Ui, id: &str, baseline: f32, current: &str, options: &[&str]) -> Option<usize> {
    let from = VALUE - width(ui, current);
    let response = label_area(ui, &format!("{id} menu"), from, RIGHT, baseline);
    let lit = active(&response);
    if lit {
        highlight(ui, &response);
    }
    let color = if lit { STRONG } else { TEXT };
    text(ui, from, baseline, current, color);
    let arrow = if lit {
        STRONG
    } else {
        TEXT.linear_multiply(0.5)
    };
    icon::opens(ui, pos2(CHEVRON, baseline - BASE), arrow);
    let item = |name, apart| Item {
        name,
        enabled: true,
        apart,
    };
    let mut items: Vec<_> = options.iter().map(|name| item(*name, false)).collect();
    // A choice that is not among the options stands last, under a line.
    if !options.contains(&current) {
        items.push(item(current, true));
    }
    list(&response, Some(current), &items).filter(|picked| *picked < options.len())
}

/// Keep the trigger lit while the pointer moves into its list.
pub(super) fn active(response: &Response) -> bool {
    response.hovered() || Popup::is_id_open(&response.ctx, Popup::default_response_id(response))
}

pub(super) struct Item<'a> {
    pub name: &'a str,
    /// Else it only tells something.
    pub enabled: bool,
    /// Under a line.
    pub apart: bool,
}

/// The list that a click on `response` opens. The `current` choice has a tick.
/// A list of actions has none.
pub(super) fn list(response: &Response, current: Option<&str>, items: &[Item]) -> Option<usize> {
    let mut picked = None;
    Popup::menu(response)
        .align(RectAlign::BOTTOM_END)
        // Near the bottom it opens upwards.
        .align_alternatives(&[RectAlign::TOP_END])
        .gap(2.)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .frame(
            Frame::new()
                .fill(POPUP)
                .stroke(Stroke::new(1_f32, DIVIDER))
                .corner_radius(RADIUS)
                .inner_margin(4.),
        )
        .show(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let wide = items.iter().map(|item| width(ui, item.name));
            let room = if current.is_some() { 24. } else { 0. };
            let wide = wide.fold(0., f32::max) + 28. + room;
            for (i, item) in items.iter().enumerate() {
                if item.apart {
                    let (gap, _) = ui.allocate_exact_size(vec2(wide, 9.), Sense::hover());
                    icon::rule(ui, gap);
                }
                let (rect, response) = ui.allocate_exact_size(vec2(wide, ITEM), Sense::click());
                let lit = item.enabled && response.hovered();
                if lit {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    ui.painter().rect_filled(rect, RADIUS - 1., FAINT);
                }
                let color = match current {
                    _ if !item.enabled => DIM,
                    _ if lit => STRONG,
                    Some(current) if item.name != current => LABEL,
                    _ => TEXT,
                };
                let middle = rect.center().y;
                text(ui, rect.left() + 14., middle + BASE, item.name, color);
                if current == Some(item.name) {
                    icon::tick(ui, pos2(rect.right() - 16., middle), color);
                }
                if response.clicked() && item.enabled {
                    picked = Some(i);
                }
            }
        });
    picked
}
