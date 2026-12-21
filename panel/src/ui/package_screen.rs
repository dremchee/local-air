//! Package screens: the checked tree of a screen laid out with the air-ui
//! containers and painted with the stock text styles, readings and icons.
//! Every frame measures the visible nodes, then places them. Nodes hidden by
//! a setting take no space.
use super::*;
use crate::app::packages::Installed;
use air_package::screen::{self, Element, Node, Size, TextStyle};
use air_ui::container::{Align, Child, Column, Justify, Row};
use air_ui::text::Style;
use air_ui::widget::{reading::Size as ReadingSize, Reading};
use egui::Vec2;
use std::collections::BTreeMap;

/// Where a screen body goes: below the header, inside the side margins.
pub(super) const BODY: Rect = Rect::from_min_max(pos2(30., 130.), pos2(690., 700.));
/// Where a screen body goes in the home carousel, below the status bar.
pub(super) const CAROUSEL_BODY: Rect = Rect::from_min_max(pos2(30., 90.), pos2(690., 700.));

/// Rasterized screen icons by package, file and size.
pub(super) type ScreenIcons = BTreeMap<(usize, String, u32), TextureHandle>;

/// Every icon of a package screen, with where it is.
fn icons(node: &Node, out: &mut Vec<(String, f32, String)>) {
    if let Element::Icon { file, size } = &node.element {
        out.push((file.clone(), *size, node.path.clone()));
    }
    for child in node.children() {
        icons(child, out);
    }
}

/// Screen icons that do not draw as SVG.
pub(super) fn icon_problems(package: &air_package::Package) -> Vec<air_package::Problem> {
    let mut problems = Vec::new();
    for screen in &package.screens {
        let mut found = Vec::new();
        icons(&screen.body, &mut found);
        for (file, size, path) in found {
            let Ok(bytes) = std::fs::read(package.dir.join(&file)) else {
                continue;
            };
            if let Err(error) = icons::rasterize_icon(&bytes, size as u32) {
                problems.push(air_package::Problem {
                    code: "bad_icon",
                    file: screen.file.clone(),
                    path: format!("{path}/icon/file"),
                    message: format!("{file}: {error}"),
                });
            }
        }
    }
    problems
}

impl Egui {
    /// Rasterize the icons of every screen of the installed packages.
    pub(super) fn load_screen_icons(&mut self) {
        let mut loaded = ScreenIcons::new();
        for (index, installed) in self.nav.packages.installed.iter().enumerate() {
            for screen in &installed.package.screens {
                let mut found = Vec::new();
                icons(&screen.body, &mut found);
                for (file, size, _) in found {
                    let key = (index, file, size as u32);
                    if loaded.contains_key(&key) {
                        continue;
                    }
                    let bytes =
                        std::fs::read(installed.package.dir.join(&key.1)).unwrap_or_default();
                    let Ok(pixels) = icons::rasterize_icon(&bytes, key.2) else {
                        continue;
                    };
                    let size = [pixels.width() as usize, pixels.height() as usize];
                    let image = egui::ColorImage::from_rgba_premultiplied(size, pixels.data());
                    let texture = self.ctx.load_texture(
                        "package-screen",
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    loaded.insert(key, texture);
                }
            }
        }
        self.screen_icons = loaded;
    }

    /// A package screen under the stock header with its title.
    pub(super) fn package_screen(&self, p: &Painter, package: usize, screen: usize) -> bool {
        let Some(installed) = self.nav.packages.installed.get(package) else {
            return false;
        };
        let Some(title) = installed.package.screens.get(screen).map(|s| &s.title) else {
            return false;
        };
        let russian = self.nav.screen.prefs.locale == crate::locale::Locale::Ru;
        self.page_header(p, title.get(russian));
        self.screen_body(p, package, screen, BODY);
        true
    }

    /// A package screen of the home carousel, without its title.
    pub(super) fn carousel_screen(&self, p: &Painter, place: usize) {
        if let Some(at) = self.nav.packages.carousel().get(place) {
            self.screen_body(p, at.package, at.screen, CAROUSEL_BODY);
        }
    }

    fn screen_body(&self, p: &Painter, package: usize, screen: usize, area: Rect) {
        let Some(installed) = self.nav.packages.installed.get(package) else {
            return;
        };
        let Some(screen) = installed.package.screens.get(screen) else {
            return;
        };
        let view = View {
            ui: self,
            installed,
            package,
            russian: self.nav.screen.prefs.locale == crate::locale::Locale::Ru,
        };
        let body = p.with_clip_rect(area.intersect(p.clip_rect()));
        if !screen.body.shown(&installed.values) {
            return;
        }
        let size = view.measure(&body, &screen.body, area.width());
        let area = match screen.body.element {
            Element::Column(_) | Element::Row(_) | Element::Grid { .. } => area,
            _ => Rect::from_min_size(area.min, vec2(area.width(), size.y)),
        };
        view.paint(&body, &screen.body, area);
    }
}

struct View<'a> {
    ui: &'a Egui,
    installed: &'a Installed,
    package: usize,
    russian: bool,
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
    fn visible<'n>(&self, children: &'n [Node]) -> Vec<&'n Node> {
        children
            .iter()
            .filter(|child| child.shown(&self.installed.values))
            .collect()
    }

    /// A text with its `{id}` replaced by the values of the settings.
    fn text(&self, text: &air_package::Text) -> String {
        let package = &self.installed.package;
        screen::fill(text.get(self.russian), |id| {
            let index = package.settings.items.iter().position(|s| s.id == id);
            index
                .map(|index| {
                    package.settings.items[index].show(&self.installed.values[index], self.russian)
                })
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

    fn paint(&self, p: &Painter, node: &Node, area: Rect) {
        match &node.element {
            Element::Column(c) => {
                let nodes = self.visible(&c.children);
                let children = self.children(p, &nodes, area.width(), false);
                let column = Column {
                    gap: c.gap,
                    justify: justify(c.justify),
                    align: align(c.align),
                };
                for (node, rect) in nodes.iter().zip(column.place(area, &children)) {
                    self.paint(p, node, rect);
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
                for (node, rect) in nodes.iter().zip(row.place(area, &children)) {
                    self.paint(p, node, rect);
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
                        self.paint(p, node, rect);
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
                let package = &self.installed.package;
                let Some(key) = source.key(&package.settings, &self.installed.values) else {
                    return;
                };
                let Some(index) = crate::KEYS.iter().position(|k| *k == key) else {
                    return;
                };
                self.reading(p, index, *large, area.min);
            }
            Element::Icon { file, size } => {
                let key = (self.package, file.clone(), *size as u32);
                let Some(texture) = self.ui.screen_icons.get(&key) else {
                    return;
                };
                let icon = air_ui::icon::Icon {
                    texture: texture.id(),
                    size: vec2(*size, *size),
                    tint: Color32::WHITE,
                };
                let at = pos2(area.left(), area.center().y - size / 2.);
                icon.paint(p, at.round());
            }
        }
    }

    /// A reading as the home screen shows it, with its air quality bar.
    fn reading(&self, p: &Painter, i: usize, large: bool, at: Pos2) {
        let ui = self.ui;
        let prefs = &ui.nav.screen.prefs;
        let locale = prefs.locale;
        let value = &ui.values[i];
        let (bar, _) = value
            .value
            .map(|v| quality::grade(crate::KEYS[i], v, prefs.units.china))
            .unwrap_or((color::READING_INACTIVE, value.message()));
        let active = !value.display.is_empty();
        let shown = if active { value.display.as_str() } else { "--" };
        let size = if large {
            ReadingSize::Large
        } else {
            ReadingSize::Small
        };
        Reading {
            size,
            name: locale.text(NAMES[i]),
            subscript: (i == 2).then_some("2"),
            value: shown,
            unit: prefs.units.localized_label(i, locale),
            active,
        }
        .paint(p, at.x, at.y);
        Reading::bar(p, size, at.x, at.y, bar);
    }
}
