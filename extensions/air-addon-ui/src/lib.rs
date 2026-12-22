//! Add-on screens: the checked tree of a screen laid out as an air-ui
//! [`tree`], like the settings pages, and painted with the stock text styles,
//! readings and icons. Every frame measures the visible nodes, then places
//! them. Nodes hidden by a setting take no space.
//!
//! The panel and the SDK preview share this code, so a preview shows what
//! the CGS1 draws. Each of them supplies the readings and the icon textures
//! through [`Host`].
mod canvas;

pub use canvas::{hit, Region};

use air_package::screen::{self, Element, Node, TextStyle};
use air_package::{Package, Value};
use air_ui::color;
use air_ui::container::{Align, Column, Justify, Row};
use air_ui::geometry::{offset, Offset};
use air_ui::text::Style;
use air_ui::tree::{self, Body, Size};
use air_ui::widget::{reading::Size as ReadingSize, Reading};
use egui::{pos2, vec2, Color32, FontId, Painter, Pos2, Rect, TextureId};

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
        let measure = |element: &&Element, width| self.measure(&body, element, width);
        let tree = self.tree(&screen.body);
        let area = match tree.body {
            Body::Leaf(element) => {
                let height = measure(&element, area.width()).y;
                Rect::from_min_size(area.min, vec2(area.width(), height))
            }
            _ => area,
        };
        for (element, place) in tree.place(area.into(), &measure) {
            self.paint(&body, element, place.into(), &mut regions);
        }
        regions
    }

    /// The nodes that show for the current settings, with the elements as
    /// the leaves.
    fn tree<'n>(&self, node: &'n Node) -> tree::Node<&'n Element> {
        let children = |nodes: &'n [Node]| {
            let shown = nodes.iter().filter(|child| child.shown(self.values));
            shown.map(|child| self.tree(child)).collect()
        };
        let body = match &node.element {
            Element::Column(c) => Body::Column(
                Column {
                    gap: c.gap,
                    justify: justify(c.justify),
                    align: align(c.align),
                },
                children(&c.children),
            ),
            Element::Row(c) => Body::Row(
                Row {
                    gap: c.gap,
                    justify: justify(c.justify),
                    align: align(c.align),
                },
                children(&c.children),
            ),
            Element::Grid {
                columns,
                gap,
                children: nodes,
            } => Body::Grid {
                columns: *columns,
                gap: *gap,
                children: children(nodes),
            },
            Element::Text { .. }
            | Element::Reading { .. }
            | Element::Icon { .. }
            | Element::Canvas(_) => Body::Leaf(&node.element),
        };
        let size = match node.size {
            screen::Size::Fit => Size::Fit,
            screen::Size::Fixed(length) => Size::Fixed(length),
            screen::Size::Fill(weight) => Size::Fill(weight),
        };
        tree::Node { size, body }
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

    /// The size an element takes when it fits its content within `width`.
    fn measure(&self, p: &Painter, element: &Element, width: f32) -> Offset {
        match element {
            Element::Text { text, style: s, .. } => {
                let text = self.text(text);
                let s = style(*s);
                let line = p
                    .layout_no_wrap(text.clone(), FontId::proportional(s.size), Color32::WHITE)
                    .size()
                    .x;
                let block = s.layout(p, &text, width, Color32::WHITE);
                offset(line.min(width).ceil(), block.height)
            }
            Element::Reading { large: true, .. } => offset(660., 300.),
            Element::Reading { large: false, .. } => offset(315., 104.),
            Element::Icon { size, .. } => offset(*size, *size),
            Element::Canvas(canvas) => {
                let scale = (width / canvas.width).min(1.);
                offset(canvas.width * scale, canvas.height * scale)
            }
            // The tree measures containers from their leaves.
            Element::Column(_) | Element::Row(_) | Element::Grid { .. } => offset(0., 0.),
        }
    }

    fn paint(&self, p: &Painter, element: &Element, area: Rect, regions: &mut Vec<Region>) {
        match element {
            Element::Column(_) | Element::Row(_) | Element::Grid { .. } => {}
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
