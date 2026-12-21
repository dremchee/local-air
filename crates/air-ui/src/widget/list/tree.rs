//! A page as a tree of lines in columns. A line can have any height, a
//! column that holds nothing takes no space, and the page names no
//! coordinates. The tree is laid out into a `List`, which paints it, scrolls
//! it, answers its taps and, through `Rows`, moves it.
use super::{Item, Line, List, Tone};
use crate::{
    container::Grid,
    geometry::{Area, Point},
    layout, text,
};

pub enum Node<'a, A> {
    Line {
        item: Item<'a, A>,
        height: f32,
    },
    Column {
        gap: f32,
        children: Vec<Node<'a, A>>,
    },
}

/// A line one settings row high.
impl<'a, A> From<Item<'a, A>> for Node<'a, A> {
    fn from(item: Item<'a, A>) -> Self {
        Self::line(item, layout::ROW)
    }
}

impl<'a, A> Node<'a, A> {
    pub const fn line(item: Item<'a, A>, height: f32) -> Self {
        Self::Line { item, height }
    }

    /// Children one under another with the usual gap.
    pub const fn column(children: Vec<Self>) -> Self {
        Self::Column {
            gap: layout::GAP,
            children,
        }
    }

    /// A wrapped note with room for `lines`. Touch handling has no fonts to
    /// measure the text, so the page says how much space to keep.
    pub fn paragraph(text: String, tone: Tone, lines: usize) -> Self {
        Self::line(
            Item::still(Line::Paragraph { text, tone }),
            text::NOTE.leading * lines as f32,
        )
    }

    fn height(&self) -> f32 {
        match self {
            Self::Line { height, .. } => *height,
            Self::Column { gap, children } => children
                .iter()
                .map(Self::height)
                .filter(|height| *height > 0.)
                .reduce(|sum, height| sum + gap + height)
                .unwrap_or(0.),
        }
    }

    /// Lay the tree out from its top left corner.
    pub fn list(self, origin: Point, width: f32) -> List<'a, A> {
        let mut items = Vec::new();
        let mut places = Vec::new();
        self.place(
            Area::new(origin.x, origin.y, width, 0.),
            &mut |item, area| {
                items.push(item);
                places.push(area);
            },
        );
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

    fn place(self, at: Area, out: &mut impl FnMut(Item<'a, A>, Area)) {
        match self {
            Self::Line { item, height } => {
                out(item, Area::new(at.min.x, at.min.y, at.width(), height));
            }
            Self::Column { gap, children } => {
                let mut top = 0.;
                for child in children {
                    let height = child.height();
                    if height > 0. {
                        child.place(at.lowered(top), out);
                        top += height + gap;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
