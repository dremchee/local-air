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
use egui::{pos2, Color32, Pos2, Rect};

// The two top-right actions of the stock first-run guide.
pub(crate) const GUIDE_BUTTON: Rect = Rect::from_min_max(pos2(570., 30.), pos2(690., 90.));
pub(crate) fn guide_skip(locale: crate::locale::Locale) -> Rect {
    use crate::locale::Locale;
    match locale {
        Locale::Ru | Locale::De => Rect::from_min_max(pos2(480., 30.), GUIDE_BUTTON.max),
        _ => GUIDE_BUTTON,
    }
}
pub const LEFT: f32 = 30.;
pub const TOP: f32 = 120.;
pub const WIDTH: f32 = 660.;
pub const HEIGHT: f32 = 80.;
pub const GAP: f32 = 20.;
pub const PITCH: f32 = HEIGHT + GAP;
pub const INSET: f32 = 30.;
pub const RADIUS: f32 = 24.;
pub const TILE: Color32 = Color32::from_rgb(39, 41, 59);
pub const MUTED: Color32 = Color32::from_rgb(135, 136, 146);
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
        pos2(r.right() - INSET - 108. - 10., r.top()),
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
