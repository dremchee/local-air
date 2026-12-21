//! Screen coordinates of touches and touch areas, in pixels from the top
//! left corner. Application state and page descriptions use these types.
//! Painting code converts them to the ones of egui.
mod convert;

pub use convert::rect;
use std::ops::Sub;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

pub const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Point {
    /// Whether the point is in `area` or on its edge.
    pub fn inside(self, area: impl Into<Area>) -> bool {
        area.into().contains(self)
    }
}

impl From<(f32, f32)> for Point {
    fn from((x, y): (f32, f32)) -> Self {
        point(x, y)
    }
}

/// The distance between two points, or a size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offset {
    pub x: f32,
    pub y: f32,
}

pub const fn offset(x: f32, y: f32) -> Offset {
    Offset { x, y }
}

impl Offset {
    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }
}

impl Sub for Point {
    type Output = Offset;

    fn sub(self, from: Self) -> Offset {
        Offset {
            x: self.x - from.x,
            y: self.y - from.y,
        }
    }
}

/// A rectangle that answers touches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub min: Point,
    pub max: Point,
}

impl Area {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            min: point(x, y),
            max: point(x + width, y + height),
        }
    }

    pub const fn between(min: Point, max: Point) -> Self {
        Self { min, max }
    }

    pub const fn width(self) -> f32 {
        self.max.x - self.min.x
    }

    pub const fn height(self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn contains(self, p: Point) -> bool {
        self.min.x <= p.x && p.x <= self.max.x && self.min.y <= p.y && p.y <= self.max.y
    }

    /// The same area with its corners on whole pixels.
    pub fn rounded(self) -> Self {
        Self {
            min: point(self.min.x.round(), self.min.y.round()),
            max: point(self.max.x.round(), self.max.y.round()),
        }
    }

    /// The same area moved down by `dy`.
    pub fn lowered(self, dy: f32) -> Self {
        Self {
            min: point(self.min.x, self.min.y + dy),
            max: point(self.max.x, self.max.y + dy),
        }
    }

    pub fn center(self) -> Point {
        point(
            (self.min.x + self.max.x) / 2.,
            (self.min.y + self.max.y) / 2.,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_belong_to_the_area() {
        let area = Area::new(10., 20., 30., 40.);
        for p in [point(10., 20.), point(40., 60.), area.center()] {
            assert!(p.inside(area), "{p:?}");
        }
        for p in [point(9.9, 30.), point(20., 60.1)] {
            assert!(!p.inside(area), "{p:?}");
        }
        assert!(point(20., 62.).inside(area.lowered(5.)));
        assert!(!point(20., 22.).inside(area.lowered(5.)));
    }
}
