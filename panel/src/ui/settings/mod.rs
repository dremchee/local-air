//! Shared 720 px settings list. Painting and touch use the same rectangles.
pub mod about;
pub mod datetime;
mod language;
pub mod location;
pub mod offset;
pub mod pm25;
mod power;
pub mod reset;
pub mod screen;
pub mod units;
mod update;
pub mod weather;
use air_ui::layout;
use egui::{pos2, Pos2, Rect};

pub(crate) const FOOTER: Rect = row(5);
pub(crate) const FOOTER_EDGE: f32 = top(5) - GAP;
pub const LEFT: f32 = layout::MARGIN;
pub const TOP: f32 = layout::HEADER;
pub const WIDTH: f32 = layout::CONTENT_WIDTH;
pub const HEIGHT: f32 = layout::ROW;
pub const GAP: f32 = layout::GAP;
pub const PITCH: f32 = HEIGHT + GAP;
pub const INSET: f32 = layout::INSET;
pub const RADIUS: f32 = layout::RADIUS;
pub use air_ui::color::{MUTED, SURFACE};
pub const LIST: Rect = Rect::from_min_max(pos2(LEFT, TOP), pos2(LEFT + WIDTH, crate::SIDE as f32));
pub const fn top(index: usize) -> f32 {
    TOP + PITCH * index as f32
}
pub const fn at(y: f32) -> Rect {
    Rect::from_min_max(pos2(LEFT, y), pos2(LEFT + WIDTH, y + HEIGHT))
}
pub const fn row(index: usize) -> Rect {
    at(top(index))
}
/// Cancel on the left, confirmation on the right. The same rectangles
/// drive both touch handling and painting, including sensor reset dialogs.
pub(crate) fn dialog_buttons() -> (Rect, Rect) {
    let edge = FOOTER.left() + INSET;
    let width = (FOOTER.width() - 4. * INSET) / 2.;
    let button = |x| Rect::from_min_size(pos2(x, FOOTER.top()), egui::vec2(width, HEIGHT));
    (button(edge), button(FOOTER.right() - INSET - width))
}

pub(crate) fn dialog_choice(start: Pos2, end: Pos2) -> Option<bool> {
    let (left, right) = dialog_buttons();
    let hit = |r: Rect| r.contains(start) && r.contains(end);
    if hit(left) {
        Some(false)
    } else if hit(right) {
        Some(true)
    } else {
        None
    }
}

pub fn cell(index: usize) -> Rect {
    let width = (WIDTH - GAP) / 2.;
    let x = LEFT + (index % 2) as f32 * (width + GAP);
    Rect::from_min_size(pos2(x, top(index / 2)), egui::vec2(width, HEIGHT))
}
pub fn hit(index: usize, start: Pos2, end: Pos2) -> bool {
    let r = row(index);
    r.contains(start) && r.contains(end)
}
pub fn switch_hit(index: usize, start: Pos2, end: Pos2) -> bool {
    let r = row(index);
    let touch = Rect::from_min_max(
        pos2(r.right() - INSET - layout::SWITCH_WIDTH - 10., r.top()),
        pos2(r.right() - INSET + 10., r.bottom()),
    );
    touch.contains(start) && touch.contains(end)
}
pub fn list_index(pos: Pos2, scroll: f32) -> Option<usize> {
    let y = pos.y + scroll - TOP;
    (LIST.contains(pos)
        && pos.y < LIST.bottom()
        && pos.x < LIST.right()
        && y >= 0.
        && y % PITCH < HEIGHT)
        .then_some((y / PITCH) as usize)
}
