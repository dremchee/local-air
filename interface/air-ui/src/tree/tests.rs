use super::*;
use crate::container::{Align, Justify};

/// A leaf by its name and size, as wide as it may be at most.
type Leaf = (&'static str, f32, f32);

fn leaf(name: &'static str, width: f32, height: f32) -> Node<Leaf> {
    Body::Leaf((name, width, height)).into()
}

fn sized(size: Size, node: Node<Leaf>) -> Node<Leaf> {
    Node { size, ..node }
}

fn measure(leaf: &Leaf, width: f32) -> Offset {
    offset(leaf.1.min(width), leaf.2)
}

fn places(node: Node<Leaf>, area: Area) -> Vec<(&'static str, Area)> {
    let places = node.place(area, &measure);
    places.into_iter().map(|(l, area)| (l.0, area)).collect()
}

#[test]
fn nested_containers_place_every_leaf() {
    let row = Row {
        gap: 10.,
        justify: Justify::Start,
        align: Align::Center,
    };
    let row = Body::Row(
        row,
        vec![
            leaf("icon", 40., 40.),
            sized(Size::Fill(1.), leaf("name", 90., 20.)),
            sized(Size::Fixed(60.), leaf("value", 30., 30.)),
        ],
    );
    let column = Column {
        gap: 20.,
        ..Column::default()
    };
    let page = Node::from(Body::Column(
        column,
        vec![leaf("title", 100., 50.), row.into()],
    ));
    assert_eq!(page.measure(300., &measure), offset(120., 110.));
    assert_eq!(
        places(page, Area::new(30., 100., 300., 500.)),
        [
            ("title", Area::new(30., 100., 300., 50.)),
            ("icon", Area::new(30., 170., 40., 40.)),
            ("name", Area::new(80., 180., 180., 20.)),
            ("value", Area::new(270., 175., 60., 30.)),
        ]
    );
}

#[test]
fn a_grid_row_is_as_high_as_its_highest_child() {
    let children = vec![
        leaf("a", 10., 30.),
        leaf("b", 10., 50.),
        leaf("c", 10., 20.),
    ];
    let grid = Node::from(Body::Grid {
        columns: 2,
        gap: 10.,
        children,
    });
    assert_eq!(grid.measure(210., &measure), offset(210., 80.));
    assert_eq!(
        places(grid, Area::new(0., 0., 210., 400.)),
        [
            ("a", Area::new(0., 0., 100., 50.)),
            ("b", Area::new(110., 0., 100., 50.)),
            ("c", Area::new(0., 60., 100., 20.)),
        ]
    );
}
