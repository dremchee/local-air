//! A screen as a tree of columns, rows and grids around leaves of any kind.
//! Settings pages put list lines in it and add-on screens their texts,
//! readings and drawings. The leaves are measured first, then every one gets
//! its area. All of it is pure geometry and names no egui types.
use crate::{
    container::{Child, Column, Row},
    geometry::{offset, Area, Offset},
};

/// The length of a node along the main axis of its parent. A grid ignores it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Size {
    /// As large as the node measures.
    #[default]
    Fit,
    /// Pixels.
    Fixed(f32),
    /// A share of the space the other children leave.
    Fill(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node<L> {
    pub size: Size,
    pub body: Body<L>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body<L> {
    Leaf(L),
    Column(Column, Vec<Node<L>>),
    Row(Row, Vec<Node<L>>),
    /// Equal columns. A row is as high as its highest child.
    Grid {
        columns: usize,
        gap: f32,
        children: Vec<Node<L>>,
    },
}

impl<L> From<Body<L>> for Node<L> {
    fn from(body: Body<L>) -> Self {
        Self {
            size: Size::Fit,
            body,
        }
    }
}

impl<L> Node<L> {
    /// The size the node takes when it fits its content within `width`.
    /// `leaf` measures a leaf the same way.
    pub fn measure(&self, width: f32, leaf: &impl Fn(&L, f32) -> Offset) -> Offset {
        match &self.body {
            Body::Leaf(content) => leaf(content, width),
            Body::Column(column, children) => {
                let (main, cross) = extent(children, width, false, column.gap, leaf);
                offset(cross, main)
            }
            Body::Row(row, children) => {
                let (main, cross) = extent(children, width, true, row.gap, leaf);
                offset(main.min(width), cross)
            }
            Body::Grid {
                columns,
                gap,
                children,
            } => {
                let heights = grid_rows(*columns, *gap, children, width, leaf);
                offset(
                    width,
                    heights.iter().sum::<f32>() + gaps(*gap, heights.len()),
                )
            }
        }
    }

    /// Every leaf with its area, in the order they are painted.
    pub fn place(self, area: Area, leaf: &impl Fn(&L, f32) -> Offset) -> Vec<(L, Area)> {
        let mut places = Vec::new();
        self.place_into(area, leaf, &mut places);
        places
    }

    fn place_into(
        self,
        area: Area,
        leaf: &impl Fn(&L, f32) -> Offset,
        places: &mut Vec<(L, Area)>,
    ) {
        match self.body {
            Body::Leaf(content) => places.push((content, area)),
            Body::Column(column, nodes) => {
                let areas = column.place(area, &children(&nodes, area.width(), false, leaf));
                for (node, area) in nodes.into_iter().zip(areas) {
                    node.place_into(area, leaf, places);
                }
            }
            Body::Row(row, nodes) => {
                let areas = row.place(area, &children(&nodes, area.width(), true, leaf));
                for (node, area) in nodes.into_iter().zip(areas) {
                    node.place_into(area, leaf, places);
                }
            }
            Body::Grid {
                columns,
                gap,
                children,
            } => {
                let heights = grid_rows(columns, gap, &children, area.width(), leaf);
                let cell = cell(columns, gap, area.width());
                let mut top = area.min.y;
                let mut children = children.into_iter();
                for height in heights {
                    for (column, node) in children.by_ref().take(columns).enumerate() {
                        let left = area.min.x + column as f32 * (cell + gap);
                        let area = Area::new(left, top, cell, height).rounded();
                        node.place_into(area, leaf, places);
                    }
                    top += height + gap;
                }
            }
        }
    }
}

fn gaps(gap: f32, children: usize) -> f32 {
    gap * children.saturating_sub(1) as f32
}

/// The children of a column or row, measured for their container.
fn children<L>(
    nodes: &[Node<L>],
    width: f32,
    horizontal: bool,
    leaf: &impl Fn(&L, f32) -> Offset,
) -> Vec<Child> {
    nodes
        .iter()
        .map(|node| {
            let size = node.measure(width, leaf);
            let (main, cross) = if horizontal {
                (size.x, size.y)
            } else {
                (size.y, size.x)
            };
            let child = match node.size {
                Size::Fit => Child::fixed(main),
                Size::Fixed(length) => Child::fixed(length),
                Size::Fill(weight) => Child::fill(weight),
            };
            child.cross(cross)
        })
        .collect()
}

/// The content of a column or row along its main axis and across it.
/// Children that fill the spare space need none of their own.
fn extent<L>(
    nodes: &[Node<L>],
    width: f32,
    horizontal: bool,
    gap: f32,
    leaf: &impl Fn(&L, f32) -> Offset,
) -> (f32, f32) {
    let children = children(nodes, width, horizontal, leaf);
    let main = children.iter().map(Child::fixed_length).sum::<f32>();
    let cross = children.iter().map(|c| c.cross).fold(0., f32::max);
    (main + gaps(gap, children.len()), cross)
}

fn cell(columns: usize, gap: f32, width: f32) -> f32 {
    (width - gaps(gap, columns)) / columns as f32
}

/// The height of each row of a grid.
fn grid_rows<L>(
    columns: usize,
    gap: f32,
    children: &[Node<L>],
    width: f32,
    leaf: &impl Fn(&L, f32) -> Offset,
) -> Vec<f32> {
    let cell = cell(columns, gap, width);
    children
        .chunks(columns)
        .map(|row| {
            row.iter()
                .map(|node| node.measure(cell, leaf).y)
                .fold(0., f32::max)
        })
        .collect()
}

#[cfg(test)]
mod tests;
