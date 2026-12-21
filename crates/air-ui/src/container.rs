//! Containers that place children, so screens do not compute coordinates by
//! hand. The rules are in `panel/docs/UI.md`: children are measured first,
//! then the container assigns areas. All of it is pure geometry and names no
//! egui types.
use crate::geometry::{offset, point, Area, Offset, Point};

/// Equal cells in rows, filled left to right. A list is a grid of one
/// column. The same grid answers which cell a touch landed on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// The top left corner of the first cell.
    pub origin: Point,
    pub columns: usize,
    pub cell: Offset,
    /// The gaps between columns (`x`) and between rows (`y`).
    pub gap: Offset,
}

impl Grid {
    /// Each pair is horizontal, then vertical.
    pub const fn new(
        origin: (f32, f32),
        columns: usize,
        cell: (f32, f32),
        gap: (f32, f32),
    ) -> Self {
        Self {
            origin: point(origin.0, origin.1),
            columns,
            cell: offset(cell.0, cell.1),
            gap: offset(gap.0, gap.1),
        }
    }

    /// The distance from one row to the next.
    pub const fn pitch(&self) -> f32 {
        self.cell.y + self.gap.y
    }

    /// The top of a row.
    pub const fn top(&self, row: usize) -> f32 {
        self.origin.y + self.pitch() * row as f32
    }

    /// The area of a cell.
    pub const fn cell(&self, index: usize) -> Area {
        let x = self.origin.x + (index % self.columns) as f32 * (self.cell.x + self.gap.x);
        let y = self.top(index / self.columns);
        Area::new(x, y, self.cell.x, self.cell.y)
    }

    /// The same grid moved down by `dy`, such as a scrolled list.
    pub const fn shifted(self, dy: f32) -> Self {
        Self {
            origin: point(self.origin.x, self.origin.y + dy),
            ..self
        }
    }

    /// The cell under `pos`, if it is inside a cell and not in a gap. A cell
    /// includes its top and left edges but not its bottom and right edges,
    /// so a point on a shared edge belongs to one cell only.
    pub fn index_at(&self, pos: impl Into<Point>) -> Option<usize> {
        let pos = pos.into();
        let y = pos.y - self.origin.y;
        if y < 0. || pos.x < self.origin.x {
            return None;
        }
        let row = (y / self.pitch()) as usize;
        let column = ((pos.x - self.origin.x) / (self.cell.x + self.gap.x)) as usize;
        let index = row * self.columns + column;
        let cell = self.cell(index);
        (column < self.columns && pos.x < cell.max.x && pos.y < cell.max.y && cell.contains(pos))
            .then_some(index)
    }
}

/// The size of a child along the main axis of a `Column` or `Row`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    /// A size in pixels, including a size the child measured itself.
    Fixed(f32),
    /// A share of the space the fixed children leave, by weight.
    Fill(f32),
}

/// Where children sit along the main axis when they do not fill it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}

/// Where a child sits across the main axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    /// The child takes the full cross size of the container.
    #[default]
    Stretch,
}

/// One child: its main axis length and, unless it stretches, its cross size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Child {
    pub length: Length,
    pub cross: f32,
}

impl Child {
    pub const fn fixed(length: f32) -> Self {
        Self {
            length: Length::Fixed(length),
            cross: 0.,
        }
    }

    pub const fn fill(weight: f32) -> Self {
        Self {
            length: Length::Fill(weight),
            cross: 0.,
        }
    }

    pub const fn cross(self, cross: f32) -> Self {
        Self { cross, ..self }
    }

    /// The length the child needs before the spare space is shared out.
    pub(crate) const fn fixed_length(&self) -> f32 {
        match self.length {
            Length::Fixed(size) => size,
            Length::Fill(_) => 0.,
        }
    }
}

/// Children one under another.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Column {
    pub gap: f32,
    pub justify: Justify,
    pub align: Align,
}

/// Children side by side.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Row {
    pub gap: f32,
    pub justify: Justify,
    pub align: Align,
}

impl Column {
    pub fn place(&self, area: impl Into<Area>, children: &[Child]) -> Vec<Area> {
        place(
            area.into(),
            children,
            self.gap,
            self.justify,
            self.align,
            false,
        )
    }
}

impl Row {
    pub fn place(&self, area: impl Into<Area>, children: &[Child]) -> Vec<Area> {
        place(
            area.into(),
            children,
            self.gap,
            self.justify,
            self.align,
            true,
        )
    }
}

/// Lay out `children` along one axis of `area`. Their areas are rounded to
/// whole pixels.
fn place(
    area: Area,
    children: &[Child],
    gap: f32,
    justify: Justify,
    align: Align,
    horizontal: bool,
) -> Vec<Area> {
    let (main, cross) = if horizontal {
        (area.width(), area.height())
    } else {
        (area.height(), area.width())
    };
    let gaps = gap * children.len().saturating_sub(1) as f32;
    let fixed: f32 = children.iter().map(Child::fixed_length).sum();
    let weights: f32 = children
        .iter()
        .map(|c| match c.length {
            Length::Fill(weight) => weight,
            Length::Fixed(_) => 0.,
        })
        .sum();
    let free = (main - fixed - gaps).max(0.);
    let lengths: Vec<f32> = children
        .iter()
        .map(|c| match c.length {
            Length::Fixed(size) => size,
            Length::Fill(weight) if weights > 0. => free * weight / weights,
            Length::Fill(_) => 0.,
        })
        .collect();
    let used: f32 = lengths.iter().sum::<f32>() + gaps;
    let spare = (main - used).max(0.);
    let (mut at, between) = match justify {
        Justify::Start => (0., gap),
        Justify::Center => (spare / 2., gap),
        Justify::End => (spare, gap),
        Justify::SpaceBetween if children.len() > 1 => {
            (0., gap + spare / (children.len() - 1) as f32)
        }
        Justify::SpaceBetween => (0., gap),
    };
    children
        .iter()
        .zip(lengths)
        .map(|(child, length)| {
            let size = if align == Align::Stretch {
                cross
            } else {
                child.cross.min(cross)
            };
            let offset = match align {
                Align::Start | Align::Stretch => 0.,
                Align::Center => (cross - size) / 2.,
                Align::End => cross - size,
            };
            let place = if horizontal {
                Area::new(area.min.x + at, area.min.y + offset, length, size)
            } else {
                Area::new(area.min.x + offset, area.min.y + at, size, length)
            };
            at += length + between;
            place.rounded()
        })
        .collect()
}

#[cfg(test)]
mod tests;
