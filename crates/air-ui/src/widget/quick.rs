//! The quick panel: a grid of round icon buttons. Wi-Fi, brightness and
//! Settings come first, then the buttons extension packages add. A row holds
//! at most three buttons, a shorter last row is centered and the whole grid
//! is centered vertically.
use crate::{
    color,
    geometry::{offset, point, Area, Offset, Point},
    icon::Icon,
};
use egui::{Painter, Pos2};

/// The most buttons in a row.
pub const COLUMNS: usize = 3;
/// The center of the grid.
pub const CENTER: Point = point(363., 356.);
/// The distance between button centers in a row and between rows.
pub const PITCH: Offset = offset(200., 170.);
/// The circle behind a button that is on.
pub const RADIUS: f32 = 40.;
/// Button icons follow the stock ones: a 24 by 24 SVG grid, strokes 1.85
/// wide with round caps and joins, no fill, one color. An icon is drawn at
/// `ICON` pixels, so its strokes come out about 6 px wide like the stock
/// buttons, and at `ICON_ON` pixels inside the circle of a button that is on.
pub const GRID: f32 = 24.;
pub const STROKE: f32 = 1.85;
pub const ICON: f32 = 76.;
pub const ICON_ON: f32 = 48.;
/// The square around a button center that answers taps.
pub const TOUCH: f32 = 120.;

/// How many buttons each row holds: up to three in one row, four as two
/// rows of two, then rows of three.
pub fn columns(count: usize) -> usize {
    match count {
        0..=3 => count.max(1),
        4 => 2,
        _ => COLUMNS,
    }
}

/// The center of every button, in order, for `count` buttons.
pub fn centers(count: usize) -> Vec<Point> {
    let columns = columns(count);
    let rows = count.div_ceil(columns);
    (0..count)
        .map(|i| {
            let (row, column) = (i / columns, i % columns);
            let in_row = (count - row * columns).min(columns);
            point(
                CENTER.x + (column as f32 - (in_row as f32 - 1.) / 2.) * PITCH.x,
                CENTER.y + (row as f32 - (rows as f32 - 1.) / 2.) * PITCH.y,
            )
        })
        .collect()
}

/// The button under a tap from `start` to `end`, if both are on one button.
pub fn button_at(count: usize, start: impl Into<Point>, end: impl Into<Point>) -> Option<usize> {
    let (start, end) = (start.into(), end.into());
    centers(count).into_iter().position(|center| {
        let area = Area::new(center.x - TOUCH / 2., center.y - TOUCH / 2., TOUCH, TOUCH);
        area.contains(start) && area.contains(end)
    })
}

/// One round button: an icon, on a filled circle while its switch is on.
#[derive(Clone, Copy, Debug)]
pub struct QuickButton {
    /// The icon rasterized at `ICON` pixels, or at `ICON_ON` while on.
    pub icon: Icon,
    /// `Some` for a switch, `None` for a shortcut to a screen.
    pub on: Option<bool>,
}

impl QuickButton {
    pub fn paint(&self, p: &Painter, center: Pos2) {
        let mut icon = self.icon;
        if self.on == Some(true) {
            p.circle_filled(center, RADIUS, color::ACCENT);
            icon.tint = color::ON_ACCENT;
        }
        icon.paint(p, center - icon.size / 2.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(count: usize) -> Vec<usize> {
        let centers = centers(count);
        let mut rows: Vec<usize> = Vec::new();
        let mut last = f32::NAN;
        for c in centers {
            if c.y == last {
                *rows.last_mut().unwrap() += 1;
            } else {
                rows.push(1);
                last = c.y;
            }
        }
        rows
    }

    #[test]
    fn rows_hold_at_most_three_buttons() {
        assert_eq!(rows(3), [3]);
        assert_eq!(rows(4), [2, 2]);
        assert_eq!(rows(5), [3, 2]);
        assert_eq!(rows(6), [3, 3]);
        assert_eq!(rows(7), [3, 3, 1]);
        assert_eq!(rows(10), [3, 3, 3, 1]);
    }

    #[test]
    fn the_grid_and_a_short_last_row_are_centered() {
        let five = centers(5);
        // The last row of two sits between the columns of the row above.
        assert_eq!(five[3].x + five[4].x, 2. * CENTER.x);
        assert_eq!(five[0].y + five[3].y, 2. * CENTER.y);
        assert_eq!(centers(7)[6], point(CENTER.x, CENTER.y + PITCH.y));
        assert_eq!(centers(1), [CENTER]);
    }

    #[test]
    fn a_tap_must_start_and_end_on_one_button() {
        let c = centers(4);
        assert_eq!(button_at(4, c[3], c[3]), Some(3));
        assert_eq!(button_at(4, c[0], c[1]), None);
        let between = point(CENTER.x, CENTER.y);
        assert_eq!(button_at(4, between, between), None);
    }
}
