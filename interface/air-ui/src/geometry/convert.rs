//! Conversions between this geometry and the one of egui. Nothing else in
//! `geometry` names an egui type.
use super::{point, Area, Point};
use egui::{pos2, Pos2, Rect};

/// `Area::into` for constants.
pub const fn rect(area: Area) -> Rect {
    Rect::from_min_max(pos2(area.min.x, area.min.y), pos2(area.max.x, area.max.y))
}

impl From<Point> for Pos2 {
    fn from(p: Point) -> Self {
        pos2(p.x, p.y)
    }
}

impl From<Pos2> for Point {
    fn from(p: Pos2) -> Self {
        point(p.x, p.y)
    }
}

impl From<Area> for Rect {
    fn from(area: Area) -> Self {
        rect(area)
    }
}

impl From<Rect> for Area {
    fn from(rect: Rect) -> Self {
        Self {
            min: rect.min.into(),
            max: rect.max.into(),
        }
    }
}
