//! A page as a [`tree`](crate::tree) of lines. A line can have any height, a
//! column that holds nothing takes no space, and the page names no
//! coordinates. The tree is laid out into a `List`, which paints it, scrolls
//! it, answers its taps and, through `Rows`, moves it.
use super::{Item, Line, List, Tone};
use crate::{
    container::{Column, Grid},
    geometry::{offset, Area, Point},
    layout,
    text::{self, Measure},
    tree::{self, Body},
};

/// A line of a page and its height. The line is as wide as its place.
pub struct Leaf<'a, A> {
    item: Item<'a, A>,
    height: Height,
}

enum Height {
    Pixels(f32),
    /// As high as the text of a paragraph.
    Text(Measure),
}

impl<A> Leaf<'_, A> {
    fn height(&self, width: f32) -> f32 {
        match (&self.height, &self.item.line) {
            (Height::Text(measure), Line::Paragraph { text, .. }) => {
                measure.height(text::NOTE, text, width - 2. * layout::INSET)
            }
            (Height::Text(_), _) => layout::ROW,
            (Height::Pixels(height), _) => *height,
        }
    }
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
        let height = Height::Pixels(height);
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

    /// A wrapped note, as high as its text.
    pub fn paragraph(text: String, tone: Tone, measure: &Measure) -> Self {
        let item = Item::still(Line::Paragraph { text, tone });
        let height = Height::Text(measure.clone());
        Body::Leaf(Leaf { item, height }).into()
    }

    /// Lay the tree out from its top left corner.
    pub fn list(self, origin: Point, width: f32) -> List<'a, A> {
        let measure = |leaf: &Leaf<'a, A>, width| offset(width, leaf.height(width));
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
