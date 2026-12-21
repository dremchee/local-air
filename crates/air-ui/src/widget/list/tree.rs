//! A page as a [`tree`](crate::tree) of lines. A line can have any height, a
//! column that holds nothing takes no space, and the page names no
//! coordinates. The tree is laid out into a `List`, which paints it, scrolls
//! it, answers its taps and, through `Rows`, moves it.
use super::{Item, Line, List, Tone};
use crate::{
    container::{Column, Grid},
    geometry::{offset, Area, Point},
    layout, text,
    tree::{self, Body},
};

/// A line of a page and its height. The line is as wide as its place.
pub struct Leaf<'a, A> {
    item: Item<'a, A>,
    height: f32,
}

pub type Node<'a, A> = tree::Node<Leaf<'a, A>>;

/// A line one settings row high.
impl<'a, A> From<Item<'a, A>> for Node<'a, A> {
    fn from(item: Item<'a, A>) -> Self {
        Self::line(item, layout::ROW)
    }
}

impl<'a, A> Node<'a, A> {
    pub fn line(item: Item<'a, A>, height: f32) -> Self {
        Body::Leaf(Leaf { item, height }).into()
    }

    /// Children one under another with the usual gap. Empty columns are left
    /// out, so they add no gap.
    pub fn column(mut children: Vec<Self>) -> Self {
        children.retain(|c| !matches!(&c.body, Body::Column(_, inner) if inner.is_empty()));
        let column = Column {
            gap: layout::GAP,
            ..Column::default()
        };
        Body::Column(column, children).into()
    }

    /// A wrapped note with room for `lines`. Touch handling has no fonts to
    /// measure the text, so the page says how much space to keep.
    pub fn paragraph(text: String, tone: Tone, lines: usize) -> Self {
        Self::line(
            Item::still(Line::Paragraph { text, tone }),
            text::NOTE.leading * lines as f32,
        )
    }

    /// Lay the tree out from its top left corner.
    pub fn list(self, origin: Point, width: f32) -> List<'a, A> {
        let measure = |leaf: &Leaf<'a, A>, width| offset(width, leaf.height);
        let height = self.measure(width, &measure).y;
        let (items, places) = self
            .place(Area::new(origin.x, origin.y, width, height), &measure)
            .into_iter()
            .map(|(leaf, area)| (leaf.item, area))
            .unzip();
        let grid = Grid::new(
            (origin.x, origin.y),
            1,
            (width, layout::ROW),
            (0., layout::GAP),
        );
        List {
            places: Some(places),
            ..List::new(grid, items)
        }
    }
}

#[cfg(test)]
mod tests;
