//! Package screens: a tree of columns, rows and grids holding text, sensor
//! readings and icons. Sizes are whole pixels on the 720 × 720 LCD, styles
//! are named, and the panel lays the tree out with the air-ui containers.
//! Settings reach a screen in three ways: `{id}` in a text shows a setting's
//! value, a reading can follow a choice setting, and `when` or `unless`
//! shows a node only while a toggle setting is on or off. An add-on program
//! builds the same tree and may add drawings to it.
use crate::canvas::{Canvas, Command};
use crate::json::{self, optional, required, Node as Json};
use crate::settings::{Kind, Settings};
use crate::{Problem, Text};
use air_sensors::Sensor;

/// Nodes in one screen, containers included.
pub const MAX_NODES: usize = 48;
/// Containers inside containers.
pub const MAX_DEPTH: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// The file name without `.json`.
    pub id: String,
    /// The file inside the package, for problems found later.
    pub file: String,
    pub title: Text,
    pub body: Node,
}

/// One element of a screen and how its parent sizes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub element: Element,
    pub size: Size,
    /// Shown only while this toggle setting has this value.
    pub when: Option<(usize, bool)>,
    /// The JSON pointer of the node.
    pub path: String,
}

/// The length of a node along its parent's main axis. A grid ignores it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    /// As large as the node measures.
    Fit,
    /// Pixels.
    Fixed(f32),
    /// A share of the space the other children leave.
    Fill(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    Column(Container),
    Row(Container),
    Grid {
        columns: usize,
        gap: f32,
        children: Vec<Node>,
    },
    Text {
        text: Text,
        style: TextStyle,
        muted: bool,
        center: bool,
    },
    Reading {
        source: Source,
        large: bool,
    },
    Icon {
        file: String,
        size: f32,
    },
    /// A drawing of an add-on program.
    Canvas(Canvas),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub gap: f32,
    pub justify: Justify,
    pub align: Align,
    pub children: Vec<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Stretch,
}

/// The named text styles of the LCD UI kit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStyle {
    Title,
    Label,
    Body,
    Note,
}

/// The sensors a screen can show, by their data names.
pub const READINGS: [&str; 5] = [
    Sensor::Co2.key(),
    Sensor::Pm25.key(),
    Sensor::Tvoc.key(),
    Sensor::Temperature.key(),
    Sensor::Humidity.key(),
];

/// Which reading a reading element shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// One of [`READINGS`].
    Fixed(&'static str),
    /// The option picked in this choice setting, whose option ids are
    /// reading names.
    Setting(usize),
}

impl Source {
    /// The reading name for the current values of the settings.
    pub fn key(self, settings: &Settings, values: &[crate::Value]) -> Option<&'static str> {
        match self {
            Self::Fixed(key) => Some(key),
            Self::Setting(index) => {
                let Kind::Choice { options, .. } = &settings.items.get(index)?.kind else {
                    return None;
                };
                let crate::Value::Choice(option) = values.get(index)? else {
                    return None;
                };
                let id = &options.get(*option)?.0;
                READINGS.into_iter().find(|key| key == id)
            }
        }
    }
}

impl Node {
    /// Whether the node shows for the current values of the settings.
    pub fn shown(&self, values: &[crate::Value]) -> bool {
        self.when
            .is_none_or(|(setting, on)| values.get(setting) == Some(&crate::Value::Toggle(on)))
    }

    /// Every icon file of the tree, with its size and JSON pointer.
    pub fn icons(&self) -> Vec<(String, f32, String)> {
        let mut icons = Vec::new();
        match &self.element {
            Element::Icon { file, size } => {
                icons.push((file.clone(), *size, format!("{}/icon/file", self.path)));
            }
            Element::Canvas(canvas) => {
                for (index, command) in canvas.commands.iter().enumerate() {
                    if let Command::Icon { file, size, .. } = command {
                        icons.push((file.clone(), *size, format!("{}/canvas/{index}", self.path)));
                    }
                }
            }
            _ => {}
        }
        icons.extend(self.children().iter().flat_map(Node::icons));
        icons
    }

    /// The children of a container, none for an element.
    pub fn children(&self) -> &[Node] {
        match &self.element {
            Element::Column(c) | Element::Row(c) => &c.children,
            Element::Grid { children, .. } => children,
            _ => &[],
        }
    }
}

/// Replace every `{id}` in `text` with `value(id)`. Ids were checked when the
/// screen was read. `{{` is a plain `{` in the text of a program.
pub fn fill(text: &str, mut value: impl FnMut(&str) -> String) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        if rest[start + 1..].starts_with('{') {
            out.push('{');
            rest = &rest[start + 2..];
            continue;
        }
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        out.push_str(&value(&rest[start + 1..start + end]));
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out
}

struct Reader<'s> {
    settings: &'s Settings,
    nodes: usize,
    /// The drawings a `canvas` node names by index. A screen file has none.
    canvases: Option<&'s [Canvas]>,
}

impl Node {
    /// The tree an add-on program built, written like the body of a screen
    /// file. Its texts are literal and `{"canvas": 0}` places the first of
    /// `canvases`.
    pub fn build(
        file: &str,
        body: &serde_json::Value,
        settings: &Settings,
        canvases: &[Canvas],
    ) -> Result<Self, Vec<Problem>> {
        let mut problems = Vec::new();
        let mut reader = Reader {
            settings,
            nodes: 0,
            canvases: Some(canvases),
        };
        let root = Json {
            file,
            path: "/body",
            value: body,
        };
        reader
            .node(root, 0, &mut problems)
            .filter(|_| problems.is_empty())
            .ok_or(problems)
    }
}

impl Screen {
    pub(crate) fn parse(
        file: &str,
        value: &serde_json::Value,
        settings: &Settings,
        problems: &mut Vec<Problem>,
    ) -> Option<Self> {
        let root = Json::root(file, value);
        let map = root.object(&["title", "body"], problems)?;
        let title = required(&root, map, "title", problems, |n, p| n.text(p));
        let mut reader = Reader {
            settings,
            nodes: 0,
            canvases: None,
        };
        let body = required(&root, map, "body", problems, |n, p| reader.node(n, 0, p));
        let id = file.rsplit('/').next()?.strip_suffix(".json")?.to_owned();
        Some(Self {
            id,
            file: file.to_owned(),
            title: title?,
            body: body?,
        })
    }
}

const ELEMENTS: [&str; 6] = ["column", "row", "grid", "text", "reading", "icon"];

impl Reader<'_> {
    fn node(&mut self, node: Json<'_>, depth: usize, problems: &mut Vec<Problem>) -> Option<Node> {
        self.nodes += 1;
        if self.nodes == MAX_NODES + 1 {
            problems.push(node.problem("too_many", format!("at most {MAX_NODES} nodes")));
        }
        let mut elements = ELEMENTS.to_vec();
        if self.canvases.is_some() {
            elements.push("canvas");
        }
        let mut allowed = elements.clone();
        allowed.extend(["size", "fill", "when", "unless"]);
        let map = node.object(&allowed, problems)?;
        let kinds: Vec<&str> = elements
            .iter()
            .copied()
            .filter(|kind| map.contains_key(*kind))
            .collect();
        let [kind] = kinds[..] else {
            problems.push(node.problem(
                "bad_node",
                format!("exactly one of {} is expected", elements.join(", ")),
            ));
            return None;
        };
        if map.contains_key("size") && map.contains_key("fill") {
            problems.push(node.problem("bad_node", "size and fill exclude each other"));
        }
        let size = optional(&node, map, "size", problems, |n, p| {
            let size = n.number(p)?;
            if !(0. ..=720.).contains(&size) {
                p.push(n.problem("bad_value", "0 to 720 pixels"));
                return None;
            }
            Some(Size::Fixed(size as f32))
        })
        .or_else(|| {
            optional(&node, map, "fill", problems, |n, p| {
                let weight = n.number(p)?;
                if !(weight > 0. && weight <= 10.) {
                    p.push(n.problem("bad_value", "a weight above 0, at most 10"));
                    return None;
                }
                Some(Size::Fill(weight as f32))
            })
        })
        .unwrap_or(Size::Fit);
        if map.contains_key("when") && map.contains_key("unless") {
            problems.push(node.problem("bad_node", "when and unless exclude each other"));
        }
        let toggle = |n: Json<'_>, p: &mut Vec<Problem>| {
            let id = n.id(p)?;
            let index = self.settings.items.iter().position(|s| s.id == id);
            match index.map(|index| (index, &self.settings.items[index].kind)) {
                Some((index, Kind::Toggle { .. })) => Some(index),
                _ => {
                    p.push(n.problem("unknown_target", format!("there is no toggle setting {id}")));
                    None
                }
            }
        };
        let when = optional(&node, map, "when", problems, |n, p| {
            toggle(n, p).map(|i| (i, true))
        })
        .or_else(|| {
            optional(&node, map, "unless", problems, |n, p| {
                toggle(n, p).map(|i| (i, false))
            })
        });
        let element = required(&node, map, kind, problems, |n, p| match kind {
            "column" | "row" | "grid" => {
                if depth == MAX_DEPTH {
                    p.push(n.problem("too_deep", format!("at most {MAX_DEPTH} nested containers")));
                    return None;
                }
                self.container(n, kind, depth, p)
            }
            "text" => self.text(n, p),
            "reading" => self.reading(n, p),
            "canvas" => {
                let index = n.value.as_u64()? as usize;
                self.canvases?.get(index).cloned().map(Element::Canvas)
            }
            _ => icon(n, p),
        })?;
        Some(Node {
            element,
            size,
            when,
            path: node.path.to_owned(),
        })
    }

    fn container(
        &mut self,
        node: Json<'_>,
        kind: &str,
        depth: usize,
        problems: &mut Vec<Problem>,
    ) -> Option<Element> {
        let allowed: &[&str] = if kind == "grid" {
            &["columns", "gap", "children"]
        } else {
            &["gap", "justify", "align", "children"]
        };
        let map = node.object(allowed, problems)?;
        let gap = optional(&node, map, "gap", problems, |n, p| {
            let gap = n.number(p)?;
            if !(0. ..=60.).contains(&gap) {
                p.push(n.problem("bad_value", "0 to 60 pixels"));
                return None;
            }
            Some(gap as f32)
        })
        .unwrap_or(20.);
        let children = required(&node, map, "children", problems, |n, p| {
            let items = n.array(p)?;
            if items.is_empty() {
                p.push(n.problem("bad_count", "at least one child"));
            }
            let mut children = Vec::new();
            for (index, value) in items.iter().enumerate() {
                let path = json::child(n.path, &index.to_string());
                let child = Json {
                    file: n.file,
                    path: &path,
                    value,
                };
                children.extend(self.node(child, depth + 1, p));
            }
            Some(children)
        });
        if kind == "grid" {
            let columns = required(&node, map, "columns", problems, |n, p| {
                let columns = n.value.as_u64().filter(|c| (1..=4).contains(c));
                if columns.is_none() {
                    p.push(n.problem("bad_value", "1 to 4 columns"));
                }
                columns.map(|c| c as usize)
            });
            return Some(Element::Grid {
                columns: columns?,
                gap,
                children: children?,
            });
        }
        let word = |key: &str, words: &[&str], problems: &mut Vec<Problem>| {
            optional(&node, map, key, problems, |n, p| {
                let word = n.str(p)?;
                let index = words.iter().position(|w| *w == word);
                if index.is_none() {
                    p.push(n.problem("bad_value", format!("one of {}", words.join(", "))));
                }
                index
            })
        };
        let justify = match word(
            "justify",
            &["start", "center", "end", "space_between"],
            problems,
        ) {
            Some(1) => Justify::Center,
            Some(2) => Justify::End,
            Some(3) => Justify::SpaceBetween,
            _ => Justify::Start,
        };
        let align = match word("align", &["start", "center", "end", "stretch"], problems) {
            Some(0) => Align::Start,
            Some(1) => Align::Center,
            Some(2) => Align::End,
            _ => Align::Stretch,
        };
        let container = Container {
            gap,
            justify,
            align,
            children: children?,
        };
        Some(if kind == "row" {
            Element::Row(container)
        } else {
            Element::Column(container)
        })
    }

    fn text(&self, node: Json<'_>, problems: &mut Vec<Problem>) -> Option<Element> {
        let map = node.object(&["value", "style", "muted", "center"], problems)?;
        let text = required(&node, map, "value", problems, |n, p| {
            let mut text = n.text(p)?;
            if self.canvases.is_some() {
                text.en = text.en.replace('{', "{{");
                text.ru = text.ru.replace('{', "{{");
                return Some(text);
            }
            for (language, value) in [("en", &text.en), ("ru", &text.ru)] {
                let path = json::child(n.path, language);
                let at = Json {
                    file: n.file,
                    path: &path,
                    value: n.value,
                };
                self.placeholders(at, value, p);
            }
            Some(text)
        });
        let style = optional(&node, map, "style", problems, |n, p| {
            let style = match n.str(p)? {
                "title" => TextStyle::Title,
                "label" => TextStyle::Label,
                "body" => TextStyle::Body,
                "note" => TextStyle::Note,
                _ => {
                    p.push(n.problem("bad_value", "one of title, label, body, note"));
                    return None;
                }
            };
            Some(style)
        })
        .unwrap_or(TextStyle::Body);
        let muted = optional(&node, map, "muted", problems, |n, p| n.bool(p)).unwrap_or(false);
        let center = optional(&node, map, "center", problems, |n, p| n.bool(p)).unwrap_or(false);
        Some(Element::Text {
            text: text?,
            style,
            muted,
            center,
        })
    }

    /// Every `{id}` must name a setting.
    fn placeholders(&self, node: Json<'_>, text: &str, problems: &mut Vec<Problem>) {
        let mut rest = text;
        while let Some(start) = rest.find(['{', '}']) {
            if &rest[start..start + 1] == "}" {
                problems.push(node.problem("bad_text", "a } without {"));
                return;
            }
            let Some(end) = rest[start..].find('}') else {
                problems.push(node.problem("bad_text", "a { without }"));
                return;
            };
            let id = &rest[start + 1..start + end];
            if !self.settings.items.iter().any(|s| s.id == id) {
                problems.push(node.problem("unknown_target", format!("there is no setting {id}")));
            }
            rest = &rest[start + end + 1..];
        }
    }

    fn reading(&self, node: Json<'_>, problems: &mut Vec<Problem>) -> Option<Element> {
        let map = node.object(&["key", "setting", "size"], problems)?;
        let source = match (map.contains_key("key"), map.contains_key("setting")) {
            (true, false) => required(&node, map, "key", problems, |n, p| {
                let key = n.str(p)?;
                let found = READINGS.into_iter().find(|k| *k == key);
                if found.is_none() {
                    p.push(n.problem("bad_value", format!("one of {}", READINGS.join(", "))));
                }
                found.map(Source::Fixed)
            }),
            (false, true) => required(&node, map, "setting", problems, |n, p| {
                let id = n.id(p)?;
                let index = self.settings.items.iter().position(|s| s.id == id);
                let readings = index.is_some_and(|index| match &self.settings.items[index].kind {
                    Kind::Choice { options, .. } => options
                        .iter()
                        .all(|(option, _)| READINGS.contains(&option.as_str())),
                    _ => false,
                });
                if !readings {
                    p.push(n.problem(
                        "unknown_target",
                        format!("there is no choice setting {id} whose options are readings"),
                    ));
                    return None;
                }
                index.map(Source::Setting)
            }),
            _ => {
                problems.push(node.problem("bad_node", "exactly one of key, setting is expected"));
                None
            }
        };
        let large = optional(&node, map, "size", problems, |n, p| match n.str(p)? {
            "large" => Some(true),
            "small" => Some(false),
            _ => {
                p.push(n.problem("bad_value", "one of large, small"));
                None
            }
        })
        .unwrap_or(false);
        Some(Element::Reading {
            source: source?,
            large,
        })
    }
}

fn icon(node: Json<'_>, problems: &mut Vec<Problem>) -> Option<Element> {
    let map = node.object(&["file", "size"], problems)?;
    let file = required(&node, map, "file", problems, |n, p| {
        let file = n.str(p)?;
        if !file.ends_with(".svg") {
            p.push(n.problem("bad_icon", "icons are SVG files"));
            return None;
        }
        Some(file.to_owned())
    });
    let size = optional(&node, map, "size", problems, |n, p| {
        let size = n.number(p)?;
        if !(16. ..=240.).contains(&size) {
            p.push(n.problem("bad_value", "16 to 240 pixels"));
            return None;
        }
        Some(size as f32)
    })
    .unwrap_or(48.);
    Some(Element::Icon { file: file?, size })
}
