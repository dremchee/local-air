//! Add-on screens: the checked tree of a screen laid out with the air-ui
//! containers and painted with the stock text styles, readings and icons.
//! Every frame measures the visible nodes, then places them. Nodes hidden by
//! a setting take no space.
//!
//! The panel and the SDK preview share this code, so a preview shows what
//! the CGS1 draws. Each of them supplies the readings and the icon textures
//! through [`Host`].
mod canvas;

pub use canvas::{hit, Region};

use air_package::screen::{self, Element, Node, Size, TextStyle};
use air_package::{Package, Value};
use air_ui::color;
use air_ui::container::{Align, Child, Column, Justify, Row};
use air_ui::text::Style;
use air_ui::widget::{reading::Size as ReadingSize, Reading};
use egui::{pos2, vec2, Color32, FontId, Painter, Pos2, Rect, TextureId, Vec2};

/// Where a screen body goes: below the header, inside the side margins.
pub const BODY: Rect = Rect::from_min_max(pos2(30., 130.), pos2(690., 700.));
/// Where a screen body goes in the home carousel, below the status bar.
pub const CAROUSEL_BODY: Rect = Rect::from_min_max(pos2(30., 90.), pos2(690., 700.));

/// A reading as the home screen shows it.
pub struct Shown {
    pub name: String,
    /// Lowered text after the name, such as the 2 of CO₂.
    pub subscript: Option<&'static str>,
    /// The formatted value, empty without a current one.
    pub value: String,
    pub unit: String,
    /// The color of the air quality bar.
    pub bar: Color32,
}

/// What a screen needs from the program that shows it.
pub trait Host {
    /// The reading of a sensor key such as `co2`.
    fn reading(&self, key: &str) -> Option<Shown>;
    /// The texture of an icon file of the add-on, rasterized at `size`.
    fn icon(&self, file: &str, size: u32) -> Option<TextureId>;
}

/// One screen of an add-on with the values of its settings.
pub struct View<'a> {
    pub package: &'a Package,
    /// One value per setting, in the order of the schema.
    pub values: &'a [Value],
    pub russian: bool,
    pub host: &'a dyn Host,
}

fn style(style: TextStyle) -> Style {
    match style {
        TextStyle::Title => Style {
            size: 40.,
            leading: 52.,
        },
        TextStyle::Label => Style {
            size: air_ui::text::LABEL,
            leading: 40.,
        },
        TextStyle::Body => air_ui::text::BODY,
        TextStyle::Note => air_ui::text::NOTE,
    }
}

fn justify(justify: screen::Justify) -> Justify {
    match justify {
        screen::Justify::Start => Justify::Start,
        screen::Justify::Center => Justify::Center,
        screen::Justify::End => Justify::End,
        screen::Justify::SpaceBetween => Justify::SpaceBetween,
    }
}

fn align(align: screen::Align) -> Align {
    match align {
        screen::Align::Start => Align::Start,
        screen::Align::Center => Align::Center,
        screen::Align::End => Align::End,
        screen::Align::Stretch => Align::Stretch,
    }
}

/// The size of a reading, its bar included.
fn reading_size(large: bool) -> Vec2 {
    if large {
        vec2(660., 300.)
    } else {
        vec2(315., 104.)
    }
}

impl View<'_> {
    /// Paint the body of screen `screen` in `area`. The areas of its
    /// drawings that take a tap come back in the order they were painted.
    pub fn paint_screen(&self, p: &Painter, screen: usize, area: Rect) -> Vec<Region> {
        let mut regions = Vec::new();
        let Some(screen) = self.package.screens.get(screen) else {
            return regions;
        };
        let body = p.with_clip_rect(area.intersect(p.clip_rect()));
        if !screen.body.shown(self.values) {
            return regions;
        }
        let size = self.measure(&body, &screen.body, area.width());
        let area = match screen.body.element {
            Element::Column(_) | Element::Row(_) | Element::Grid { .. } => area,
            _ => Rect::from_min_size(area.min, vec2(area.width(), size.y)),
        };
        self.paint(&body, &screen.body, area, &mut regions);
        regions
    }

    fn visible<'n>(&self, children: &'n [Node]) -> Vec<&'n Node> {
        children
            .iter()
            .filter(|child| child.shown(self.values))
            .collect()
    }

    /// A text with its `{id}` replaced by the values of the settings.
    fn text(&self, text: &air_package::Text) -> String {
        let settings = &self.package.settings;
        screen::fill(text.get(self.russian), |id| {
            let index = settings.items.iter().position(|s| s.id == id);
            index
                .map(|index| settings.items[index].show(&self.values[index], self.russian))
                .unwrap_or_default()
        })
    }

    /// The size a node takes when it fits its content within `width`.
    fn measure(&self, p: &Painter, node: &Node, width: f32) -> Vec2 {
        match &node.element {
            Element::Text { text, style: s, .. } => {
                let text = self.text(text);
                let s = style(*s);
                let line = p
                    .layout_no_wrap(text.clone(), FontId::proportional(s.size), Color32::WHITE)
                    .size()
                    .x;
                let block = s.layout(p, &text, width, Color32::WHITE);
                vec2(line.min(width).ceil(), block.height)
            }
            Element::Reading { large, .. } => reading_size(*large),
            Element::Icon { size, .. } => vec2(*size, *size),
            Element::Canvas(canvas) => {
                let size = vec2(canvas.width, canvas.height);
                size * (width / size.x).min(1.)
            }
            Element::Column(c) => {
                let children = self.visible(&c.children);
                let sizes: Vec<_> = children.iter().map(|n| self.measure(p, n, width)).collect();
                let gaps = c.gap * children.len().saturating_sub(1) as f32;
                let height = children
                    .iter()
                    .zip(&sizes)
                    .map(|(n, size)| match n.size {
                        Size::Fit => size.y,
                        Size::Fixed(length) => length,
                        Size::Fill(_) => 0.,
                    })
                    .sum::<f32>();
                let wide = sizes.iter().map(|s| s.x).fold(0., f32::max);
                vec2(wide, height + gaps)
            }
            Element::Row(c) => {
                let children = self.visible(&c.children);
                let sizes: Vec<_> = children.iter().map(|n| self.measure(p, n, width)).collect();
                let gaps = c.gap * children.len().saturating_sub(1) as f32;
                let wide = children
                    .iter()
                    .zip(&sizes)
                    .map(|(n, size)| match n.size {
                        Size::Fit => size.x,
                        Size::Fixed(length) => length,
                        Size::Fill(_) => 0.,
                    })
                    .sum::<f32>();
                let high = sizes.iter().map(|s| s.y).fold(0., f32::max);
                vec2((wide + gaps).min(width), high)
            }
            Element::Grid {
                columns,
                gap,
                children,
            } => {
                let heights = self.grid_rows(p, *columns, *gap, children, width);
                let gaps = gap * heights.len().saturating_sub(1) as f32;
                vec2(width, heights.iter().sum::<f32>() + gaps)
            }
        }
    }

    /// The height of each row of a grid.
    fn grid_rows(
        &self,
        p: &Painter,
        columns: usize,
        gap: f32,
        children: &[Node],
        width: f32,
    ) -> Vec<f32> {
        let cell = (width - gap * (columns - 1) as f32) / columns as f32;
        self.visible(children)
            .chunks(columns)
            .map(|row| {
                row.iter()
                    .map(|n| self.measure(p, n, cell).y)
                    .fold(0., f32::max)
            })
            .collect()
    }

    /// The children of a column or row as container children.
    fn children(&self, p: &Painter, nodes: &[&Node], width: f32, horizontal: bool) -> Vec<Child> {
        nodes
            .iter()
            .map(|node| {
                let size = self.measure(p, node, width);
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

    fn paint(&self, p: &Painter, node: &Node, area: Rect, regions: &mut Vec<Region>) {
        match &node.element {
            Element::Column(c) => {
                let nodes = self.visible(&c.children);
                let children = self.children(p, &nodes, area.width(), false);
                let column = Column {
                    gap: c.gap,
                    justify: justify(c.justify),
                    align: align(c.align),
                };
                for (node, place) in nodes.iter().zip(column.place(area, &children)) {
                    self.paint(p, node, place.into(), regions);
                }
            }
            Element::Row(c) => {
                let nodes = self.visible(&c.children);
                let children = self.children(p, &nodes, area.width(), true);
                let row = Row {
                    gap: c.gap,
                    justify: justify(c.justify),
                    align: align(c.align),
                };
                for (node, place) in nodes.iter().zip(row.place(area, &children)) {
                    self.paint(p, node, place.into(), regions);
                }
            }
            Element::Grid {
                columns,
                gap,
                children,
            } => {
                let heights = self.grid_rows(p, *columns, *gap, children, area.width());
                let cell = (area.width() - gap * (columns - 1) as f32) / *columns as f32;
                let mut top = area.top();
                for (row, height) in self.visible(children).chunks(*columns).zip(heights) {
                    for (column, node) in row.iter().enumerate() {
                        let left = area.left() + column as f32 * (cell + gap);
                        let rect = Rect::from_min_size(pos2(left, top), vec2(cell, height));
                        let rect = Rect::from_min_max(rect.min.round(), rect.max.round());
                        self.paint(p, node, rect, regions);
                    }
                    top += height + gap;
                }
            }
            Element::Text {
                text,
                style: s,
                muted,
                center,
            } => {
                let text = self.text(text);
                let color = if *muted { color::MUTED } else { Color32::WHITE };
                let s = style(*s);
                if *center {
                    s.centered(p, &text, area.width(), color)
                        .paint(p, pos2(area.center().x, area.top()));
                } else {
                    s.layout(p, &text, area.width(), color).paint(p, area.min);
                }
            }
            Element::Reading { source, large } => {
                let Some(key) = source.key(&self.package.settings, self.values) else {
                    return;
                };
                if let Some(shown) = self.host.reading(key) {
                    reading(p, &shown, *large, area.min);
                }
            }
            Element::Icon { file, size } => {
                let Some(texture) = self.host.icon(file, *size as u32) else {
                    return;
                };
                let icon = air_ui::icon::Icon {
                    texture,
                    size: vec2(*size, *size),
                    tint: Color32::WHITE,
                };
                let at = pos2(area.left(), area.center().y - size / 2.);
                icon.paint(p, at.round());
            }
            Element::Canvas(canvas) => {
                regions.extend(canvas::paint(p, canvas, area, self.russian, self.host));
            }
        }
    }
}

/// A reading as the home screen shows it, with its air quality bar.
fn reading(p: &Painter, shown: &Shown, large: bool, at: Pos2) {
    let active = !shown.value.is_empty();
    let size = if large {
        ReadingSize::Large
    } else {
        ReadingSize::Small
    };
    Reading {
        size,
        name: &shown.name,
        subscript: shown.subscript,
        value: if active { &shown.value } else { "--" },
        unit: &shown.unit,
        active,
    }
    .paint(p, at.x, at.y);
    Reading::bar(p, size, at.x, at.y, shown.bar);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn icons_of_a_screen_come_with_their_size_and_pointer() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/examples/rooms");
        let package = Package::load(&dir).unwrap();
        assert_eq!(
            package.screens[0].body.icons(),
            [(
                "assets/rooms.svg".to_owned(),
                40.,
                "/body/column/children/3/row/children/0/icon/file".to_owned()
            )]
        );
    }
}
