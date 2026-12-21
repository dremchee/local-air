//! Conversions between touch coordinates and egui geometry.
use crate::input::geometry::{point, Area, Point};
use egui::{pos2, Pos2, Rect};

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
        Self::from_min_max(area.min.into(), area.max.into())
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
