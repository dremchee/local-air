//! The proposed contract of API 2: what a package asks of its host, and what
//! the host checks before it acts. See `docs/LUA-CANVAS.md`. No build runs
//! such packages: [`crate::Package::load`] rejects this API. Nothing here
//! depends on an interpreter.
use crate::json::{self, child, optional, required, Node};
use crate::manifest::{package_id, reads_api, FILE};
use crate::{inside, Problem, Text, Version, MAX_ICON};
use air_sensors::Sensor;
use std::path::Path;

pub const API: u64 = 2;
/// The largest entry source file.
pub const MAX_ENTRY: u64 = 64 * 1024;

/// A feature of the host. Having it never grants access to data or actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Lua,
    Ui,
    Canvas,
    Fullscreen,
    Animation,
    HistoryOpen,
    Screensaver,
}

impl Capability {
    pub const ALL: [Self; 7] = [
        Self::Lua,
        Self::Ui,
        Self::Canvas,
        Self::Fullscreen,
        Self::Animation,
        Self::HistoryOpen,
        Self::Screensaver,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Lua => "lua",
            Self::Ui => "ui",
            Self::Canvas => "canvas",
            Self::Fullscreen => "fullscreen",
            Self::Animation => "animation",
            Self::HistoryOpen => "history.open",
            Self::Screensaver => "screensaver",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }
}

/// An action that needs a permission of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    OpenHistory,
}

impl Action {
    /// The feature that carries the action out. Both share one name.
    const fn capability(self) -> Capability {
        match self {
            Self::OpenHistory => Capability::HistoryOpen,
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        [Self::OpenHistory]
            .into_iter()
            .find(|a| a.capability().key() == key)
    }
}

/// Access to data and actions. A package declares what it wants. The owner
/// grants all of it or less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    pub sensors: Vec<Sensor>,
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    pub version: Version,
    pub name: Text,
    pub icon: Option<String>,
    /// A source file inside the package.
    pub entry: String,
    pub requires: Vec<Capability>,
    pub permissions: Permissions,
}

impl Manifest {
    /// Read and check the package in `dir` for a host with the features in
    /// `host`. The entry is only read as text.
    pub fn load(dir: &Path, host: &[Capability]) -> Result<Self, Vec<Problem>> {
        let mut problems = Vec::new();
        let manifest = json::read(dir, FILE, &mut problems)
            .and_then(|value| Self::parse(&value, host, &mut problems));
        if let Some(manifest) = &manifest {
            manifest.check_files(dir, &mut problems);
        }
        manifest.filter(|_| problems.is_empty()).ok_or(problems)
    }

    fn parse(
        value: &serde_json::Value,
        host: &[Capability],
        problems: &mut Vec<Problem>,
    ) -> Option<Self> {
        let node = Node::root(FILE, value);
        if !reads_api(&node, API, problems) {
            return None;
        }
        let map = node.object(
            &[
                "id",
                "version",
                "api",
                "name",
                "icon",
                "entry",
                "requires",
                "permissions",
            ],
            problems,
        )?;
        let id = required(&node, map, "id", problems, package_id);
        let version = required(&node, map, "version", problems, Version::read);
        let name = required(&node, map, "name", problems, |n, p| n.text(p));
        let icon = optional(&node, map, "icon", problems, |n, p| {
            n.str(p).map(str::to_owned)
        });
        let entry = required(&node, map, "entry", problems, |n, p| {
            let entry = n.str(p)?;
            if !entry.ends_with(".lua") {
                p.push(n.problem("bad_path", "a .lua file such as main.lua is expected"));
                return None;
            }
            Some(entry.to_owned())
        });
        let requires = required(&node, map, "requires", problems, |n, p| {
            let requires = list(n, p, |item, p| {
                let found = Capability::from_key(item.str(p)?);
                match found {
                    None => p.push(item.problem("unknown_capability", "no host has this feature")),
                    Some(c) if !host.contains(&c) => p.push(
                        item.problem("unsupported_capability", "this host lacks the feature"),
                    ),
                    Some(_) => {}
                }
                found
            })?;
            if !requires.contains(&Capability::Lua) {
                p.push(n.problem("missing_capability", "a Lua entry requires lua"));
            }
            Some(requires)
        });
        let permissions = required(&node, map, "permissions", problems, |n, p| {
            let map = n.object(&["sensors", "actions"], p)?;
            let sensors = required(&n, map, "sensors", p, |n, p| {
                list(n, p, |item, p| {
                    let sensor = Sensor::from_key(item.str(p)?);
                    if sensor.is_none() {
                        p.push(item.problem("bad_value", "a sensor key such as co2 is expected"));
                    }
                    sensor
                })
            });
            let actions = optional(&n, map, "actions", p, |n, p| {
                list(n, p, |item, p| {
                    let action = Action::from_key(item.str(p)?);
                    match action {
                        None => p.push(item.problem("bad_value", "unknown action")),
                        Some(a)
                            if requires
                                .as_ref()
                                .is_some_and(|r| !r.contains(&a.capability())) =>
                        {
                            p.push(item.problem(
                                "missing_capability",
                                format!("add {} to requires", a.capability().key()),
                            ));
                        }
                        Some(_) => {}
                    }
                    action
                })
            });
            Some(Permissions {
                sensors: sensors?,
                actions: actions.unwrap_or_default(),
            })
        });
        Some(Self {
            id: id?,
            version: version?,
            name: name?,
            icon,
            entry: entry?,
            requires: requires?,
            permissions: permissions?,
        })
    }

    fn check_files(&self, dir: &Path, problems: &mut Vec<Problem>) {
        if let Some(icon) = &self.icon {
            inside(dir, icon, MAX_ICON, problems);
        }
        let Some(path) = inside(dir, &self.entry, MAX_ENTRY, problems) else {
            return;
        };
        // Compiled Lua is not text either.
        let text = std::fs::read(path)
            .ok()
            .and_then(|b| String::from_utf8(b).ok());
        if text.is_none_or(|t| t.contains('\0')) {
            problems.push(Problem {
                code: "bad_source",
                file: self.entry.clone(),
                path: String::new(),
                message: "UTF-8 source text is expected".into(),
            });
        }
    }
}

/// An array without repeated values.
fn list<T: PartialEq>(
    node: Node<'_>,
    problems: &mut Vec<Problem>,
    read: impl Fn(Node<'_>, &mut Vec<Problem>) -> Option<T>,
) -> Option<Vec<T>> {
    let mut values = Vec::new();
    for (index, value) in node.array(problems)?.iter().enumerate() {
        let path = child(node.path, &index.to_string());
        let item = Node {
            file: node.file,
            path: &path,
            value,
        };
        let Some(value) = read(item, problems) else {
            continue;
        };
        if values.contains(&value) {
            problems.push(item.problem("duplicate", "this value is listed twice"));
        } else {
            values.push(value);
        }
    }
    Some(values)
}

/// The history charts a package may open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Period {
    Day,
    Month,
}

/// One thing a handler asks of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Read(Sensor),
    OpenHistory { sensor: Sensor, period: Period },
}

/// Why a request was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The instance was closed, disabled or replaced.
    Canceled,
    /// The request comes from an earlier revision of the package or grants.
    Stale,
    /// The manifest does not ask for it.
    Undeclared,
    /// The owner did not grant it.
    Denied,
}

/// A running add-on as its host sees it. The worker never holds this value,
/// so it cannot widen its own access.
pub struct Instance {
    declared: Permissions,
    granted: Permissions,
    revision: u64,
    active: bool,
}

impl Instance {
    pub fn new(manifest: &Manifest, granted: Permissions, revision: u64) -> Self {
        Self {
            declared: manifest.permissions.clone(),
            granted,
            revision,
            active: true,
        }
    }

    /// Change the grants. Requests queued before that become stale.
    pub fn grant(&mut self, granted: Permissions, revision: u64) {
        self.granted = granted;
        self.revision = revision;
    }

    pub fn cancel(&mut self) {
        self.active = false;
    }

    /// Check a whole batch before the first request in it has any effect.
    pub fn check(&self, revision: u64, batch: &[Request]) -> Result<(), Refusal> {
        if !self.active {
            return Err(Refusal::Canceled);
        }
        if revision != self.revision {
            return Err(Refusal::Stale);
        }
        for (access, refusal) in [
            (&self.declared, Refusal::Undeclared),
            (&self.granted, Refusal::Denied),
        ] {
            if !batch.iter().all(|request| access.allows(*request)) {
                return Err(refusal);
            }
        }
        Ok(())
    }
}

impl Permissions {
    fn allows(&self, request: Request) -> bool {
        match request {
            Request::Read(sensor) => self.sensors.contains(&sensor),
            Request::OpenHistory { sensor, .. } => {
                self.sensors.contains(&sensor) && self.actions.contains(&Action::OpenHistory)
            }
        }
    }
}

#[cfg(test)]
mod tests;
