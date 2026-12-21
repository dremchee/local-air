//! `manifest.json`: who the package is and what it adds to the panel.
use crate::json::{self, optional, required, valid_id, Node};
use crate::settings::{Kind, Settings};
use crate::{inside, Problem, Text, API, MAX_ICON};
use std::fmt;
use std::path::Path;

pub(crate) const FILE: &str = "manifest.json";
/// Screens and quick panel buttons one package may add.
pub const MAX_SCREENS: usize = 8;
pub const MAX_QUICK: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            (!part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit()))
                .then(|| part.parse().ok())
                .flatten()
        });
        let version = Self(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }

    pub(crate) fn read(node: Node<'_>, problems: &mut Vec<Problem>) -> Option<Self> {
        let version = Self::parse(node.str(problems)?);
        if version.is_none() {
            problems.push(node.problem("bad_version", "a version such as 1.0.0 is expected"));
        }
        version
    }
}

/// Whether the package is written for `api`. One of another API may mean
/// anything by its other fields, so they are not read.
pub(crate) fn reads_api(node: &Node<'_>, api: u64, problems: &mut Vec<Problem>) -> bool {
    let Some(map) = node.value.as_object() else {
        problems.push(node.problem("bad_type", "an object is expected"));
        return false;
    };
    required(node, map, "api", problems, |n, p| {
        let same = n.value.as_u64() == Some(api);
        if !same {
            p.push(n.problem(
                "unsupported_api",
                format!("this panel reads packages of api {api}"),
            ));
        }
        same.then_some(())
    })
    .is_some()
}

/// The ID of a package, the same rule in every API.
pub(crate) fn package_id(node: Node<'_>, problems: &mut Vec<Problem>) -> Option<String> {
    let id = node.str(problems)?;
    let parts: Vec<_> = id.split('.').collect();
    if id.len() <= 64 && parts.len() >= 2 && parts.iter().all(|part| valid_id(part)) {
        Some(id.to_owned())
    } else {
        problems.push(node.problem(
            "bad_id",
            "a reverse domain name such as home.rooms is expected",
        ));
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickKind {
    /// Opens a screen of the package.
    Open { screen: String },
    /// Switches a toggle setting of the package.
    Toggle { setting: String },
}

/// A round quick panel button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quick {
    pub id: String,
    pub kind: QuickKind,
    /// An SVG on a 24 by 24 grid, like the stock buttons.
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// A reverse domain name such as `home.rooms`, the same in every version.
    pub id: String,
    pub version: Version,
    pub name: Text,
    pub icon: Option<String>,
    /// Screen files. A screen's id is its file name without `.json`.
    pub screens: Vec<String>,
    pub settings: Option<String>,
    pub quick: Vec<Quick>,
}

impl Manifest {
    pub(crate) fn parse(value: &serde_json::Value, problems: &mut Vec<Problem>) -> Option<Self> {
        let node = Node::root(FILE, value);
        if !reads_api(&node, API, problems) {
            return None;
        }
        let map = node.object(
            &[
                "id", "version", "api", "name", "icon", "screens", "settings", "quick",
            ],
            problems,
        )?;
        let before = problems.len();
        let id = required(&node, map, "id", problems, package_id);
        let version = required(&node, map, "version", problems, Version::read);
        let name = required(&node, map, "name", problems, |n, p| n.text(p));
        let icon = optional(&node, map, "icon", problems, |n, p| {
            n.str(p).map(str::to_owned)
        });
        let screens = optional(&node, map, "screens", problems, |n, p| {
            let files = n.array(p)?;
            if files.len() > MAX_SCREENS {
                p.push(n.problem("too_many", format!("at most {MAX_SCREENS} screens")));
            }
            let mut screens: Vec<String> = Vec::new();
            for (index, value) in files.iter().enumerate() {
                let path = json::child(n.path, &index.to_string());
                let item = Node {
                    file: n.file,
                    path: &path,
                    value,
                };
                let Some(file) = item.str(p) else { continue };
                match screen_id(file) {
                    Some(id) if screens.iter().any(|s| screen_id(s) == Some(id)) => {
                        p.push(item.problem("duplicate", format!("screen {id} is listed twice")))
                    }
                    Some(_) => screens.push(file.to_owned()),
                    None => p.push(item.problem(
                        "bad_path",
                        "a .json file whose name is an id, such as screens/climate.json, is expected",
                    )),
                }
            }
            Some(screens)
        });
        let settings = optional(&node, map, "settings", problems, |n, p| {
            n.str(p).map(str::to_owned)
        });
        let quick = optional(&node, map, "quick", problems, |n, p| {
            let items = n.array(p)?;
            if items.len() > MAX_QUICK {
                p.push(n.problem("too_many", format!("at most {MAX_QUICK} quick buttons")));
            }
            let mut quick: Vec<Quick> = Vec::new();
            for (index, value) in items.iter().enumerate() {
                let path = json::child(n.path, &index.to_string());
                let item = Node {
                    file: n.file,
                    path: &path,
                    value,
                };
                let Some(button) = Quick::parse(item, p) else {
                    continue;
                };
                if quick.iter().any(|q| q.id == button.id) {
                    p.push(
                        item.problem("duplicate", format!("button {} is listed twice", button.id)),
                    );
                } else {
                    quick.push(button);
                }
            }
            Some(quick)
        });
        if problems.len() > before {
            return None;
        }
        Some(Self {
            id: id?,
            version: version?,
            name: name?,
            icon,
            screens: screens.unwrap_or_default(),
            settings,
            quick: quick.unwrap_or_default(),
        })
    }

    /// The ids of the screens, in order.
    pub fn screen_ids(&self) -> impl Iterator<Item = &str> {
        self.screens.iter().filter_map(|file| screen_id(file))
    }

    /// Check what the manifest refers to: the files and the settings of
    /// quick buttons.
    pub(crate) fn check_files(
        &self,
        dir: &Path,
        settings: Option<&Settings>,
        problems: &mut Vec<Problem>,
    ) {
        let icon = |file: &str, problems: &mut Vec<Problem>| {
            if !file.ends_with(".svg") {
                problems.push(Problem {
                    code: "bad_path",
                    file: file.to_owned(),
                    path: String::new(),
                    message: "icons are SVG files".into(),
                });
            } else {
                inside(dir, file, MAX_ICON, problems);
            }
        };
        if let Some(file) = &self.icon {
            icon(file, problems);
        }
        for (index, button) in self.quick.iter().enumerate() {
            icon(&button.icon, problems);
            let problem = |message: String| Problem {
                code: "unknown_target",
                file: FILE.to_owned(),
                path: format!("/quick/{index}"),
                message,
            };
            match &button.kind {
                QuickKind::Open { screen } => {
                    if !self.screen_ids().any(|id| id == screen) {
                        problems.push(problem(format!("there is no screen {screen}")));
                    }
                }
                QuickKind::Toggle { setting } => {
                    let Some(settings) = settings else { continue };
                    let found = settings.items.iter().find(|s| &s.id == setting);
                    if !matches!(found.map(|s| &s.kind), Some(Kind::Toggle { .. })) {
                        problems.push(problem(format!("there is no toggle setting {setting}")));
                    }
                }
            }
        }
    }
}

impl Quick {
    fn parse(node: Node<'_>, problems: &mut Vec<Problem>) -> Option<Self> {
        let map = node.object(&["id", "kind", "screen", "setting", "icon"], problems)?;
        let id = required(&node, map, "id", problems, |n, p| n.id(p));
        let icon = required(&node, map, "icon", problems, |n, p| {
            n.str(p).map(str::to_owned)
        });
        let kind = required(&node, map, "kind", problems, |n, p| {
            let kind = n.str(p)?;
            if !matches!(kind, "open" | "toggle") {
                p.push(n.problem("bad_value", "open or toggle is expected"));
                return None;
            }
            Some(kind == "open")
        })?;
        let kind = if kind {
            QuickKind::Open {
                screen: required(&node, map, "screen", problems, |n, p| n.id(p))?,
            }
        } else {
            QuickKind::Toggle {
                setting: required(&node, map, "setting", problems, |n, p| n.id(p))?,
            }
        };
        Some(Self {
            id: id?,
            kind,
            icon: icon?,
        })
    }
}

/// `screens/climate.json` is screen `climate`.
fn screen_id(file: &str) -> Option<&str> {
    let name = file.rsplit('/').next()?.strip_suffix(".json")?;
    valid_id(name).then_some(name)
}
