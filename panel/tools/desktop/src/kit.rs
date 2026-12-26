//! The components of the simulator window: the side panel, the bars around
//! the display and the notices are built from them. The pages of the display
//! have their own in `air-ui`, made for a finger; these are for a pointer.
//!
//! [`theme`] holds every color and size. A component draws at the place it is
//! given and returns what the user did. [`Column`] gives out the places: it
//! puts the blocks of a tab one under another, with the lines between them,
//! so a tab never counts coordinates.
mod button;
mod card;
mod checkbox;
mod column;
mod entry;
mod icon;
mod menu;
mod slider;
mod tabs;
mod text;
mod waiting;
pub use waiting::Waiting;
pub mod theme;

pub use button::{button, dropdown, icon_button, Style};
pub use card::{card, Touched};
pub use column::{divider, line, Column};
pub use icon::{cross, dot, folder};
pub use menu::menu;
pub use tabs::{tabs, TabBar};
pub use text::{caption, tail, text, text_fit, text_right, width};

use egui::{Id, Rect, Response, Sense, Ui};

/// Use the same target for the cursor as for the click.
fn clickable(ui: &Ui, rect: Rect, id: Id) -> Response {
    ui.interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The clickable area around a line of text.
fn label_area(ui: &Ui, id: &str, from: f32, to: f32, baseline: f32) -> Response {
    let middle = baseline - theme::BASE;
    let rect = Rect::from_x_y_ranges(from - 8.0..=to + 8., middle - 16.0..=middle + 16.);
    clickable(ui, rect, Id::new((id, place(ui, from, baseline))))
}

/// Rounded feedback on values, checkboxes and inline tabs. Headings stay flat.
fn area(ui: &Ui, id: &str, from: f32, to: f32, baseline: f32) -> Response {
    let response = label_area(ui, id, from, to, baseline);
    if response.hovered() {
        highlight(ui, &response);
    }
    response
}

fn highlight(ui: &Ui, response: &Response) {
    ui.painter()
        .rect_filled(response.rect, theme::RADIUS, theme::FAINT);
}

/// What tells two components of one name apart: a tab and a group, or two
/// screens of an add-on. It is counted from the top of the list, which
/// scrolling moves along.
fn place(ui: &Ui, x: f32, y: f32) -> (i32, i32) {
    (x as i32, (y - ui.max_rect().top()) as i32)
}
