//! What a program declared, as the [`Package`] the panel shows, and the lines
//! of its source for problems found later.
use air_package::screen::{Align, Container, Element, Justify, Node, Screen, Size};
use air_package::{api2, Manifest, Package, Problem, Quick, QuickKind, Settings, Text};
use std::collections::BTreeMap;
use std::path::Path;

/// The line of the source behind each pointer.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    pub entry: String,
    /// The lines of the settings.
    pub settings: BTreeMap<String, u32>,
    /// The lines of the nodes of each built screen.
    pub screens: BTreeMap<usize, BTreeMap<String, u32>>,
}

fn text(value: &serde_json::Value) -> Option<Text> {
    Some(Text {
        en: value["en"].as_str()?.to_owned(),
        ru: value["ru"].as_str()?.to_owned(),
    })
}

fn empty() -> Node {
    Node {
        element: Element::Column(Container {
            gap: 0.,
            justify: Justify::Start,
            align: Align::Stretch,
            children: Vec::new(),
        }),
        size: Size::Fit,
        when: None,
        path: "/body".into(),
    }
}

/// The package of the add-on in `dir` with the declarations of its program.
/// The bodies of the screens stay empty until they are built.
pub fn package(
    dir: &Path,
    manifest: &api2::Manifest,
    declared: &serde_json::Value,
    lines: &Lines,
) -> Result<Package, Vec<Problem>> {
    let entry = &manifest.entry;
    let mut package = Package {
        dir: dir.to_owned(),
        manifest: Manifest {
            id: manifest.id.clone(),
            version: manifest.version,
            name: manifest.name.clone(),
            icon: manifest.icon.clone(),
            screens: Vec::new(),
            settings: None,
            quick: Vec::new(),
        },
        settings: Settings::default(),
        screens: Vec::new(),
    };
    if declared["settings"]
        .as_array()
        .is_some_and(|s| !s.is_empty())
    {
        let schema = serde_json::json!({ "items": declared["settings"] });
        package.settings = Settings::build(entry, &schema).map_err(|problems| {
            let place = |problem| lines.setting(problem);
            problems.into_iter().map(place).collect::<Vec<_>>()
        })?;
        package.manifest.settings = Some(entry.clone());
    }
    let list = |key: &str| declared[key].as_array().map_or(&[][..], Vec::as_slice);
    let (screens, quick) = (list("screens"), list("quick"));
    let problem = |message: String| Problem {
        code: "lua",
        file: format!("{entry}:0"),
        path: String::new(),
        message,
    };
    let limit = |what: &str, n: usize, most: usize| {
        (n > most).then(|| problem(format!("at most {most} {what}")))
    };
    let many: Vec<_> = [
        limit("screens", screens.len(), air_package::manifest::MAX_SCREENS),
        limit("tiles", quick.len(), air_package::manifest::MAX_QUICK),
        screens
            .is_empty()
            .then(|| problem("air.screen declares no screen".into())),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !many.is_empty() {
        return Err(many);
    }
    for screen in screens {
        package.screens.push(Screen {
            id: screen["id"].as_str().unwrap_or_default().to_owned(),
            file: entry.clone(),
            title: text(&screen["title"]).unwrap_or_else(|| manifest.name.clone()),
            body: empty(),
        });
    }
    for tile in quick {
        let word = |key: &str| tile[key].as_str().unwrap_or_default().to_owned();
        let target = word("target");
        package.manifest.quick.push(Quick {
            id: word("id"),
            kind: if word("kind") == "open" {
                QuickKind::Open { screen: target }
            } else {
                QuickKind::Toggle { setting: target }
            },
            icon: word("icon"),
        });
    }
    let problems = package.icon_problems();
    if problems.is_empty() {
        Ok(package)
    } else {
        Err(problems)
    }
}

impl Lines {
    /// The problem of a built screen with the line that made the component
    /// in place of its pointer.
    pub fn locate(&self, screen: usize, problem: Problem) -> Problem {
        if problem.file != self.entry {
            return problem;
        }
        if problem.path.starts_with("/items") {
            return self.setting(problem);
        }
        match self.screens.get(&screen) {
            Some(lines) => locate(&self.entry, lines, problem, "", ""),
            None => problem,
        }
    }

    pub fn locate_all(&self, screen: usize, problems: Vec<Problem>) -> Vec<Problem> {
        let place = |problem| self.locate(screen, problem);
        problems.into_iter().map(place).collect()
    }

    fn setting(&self, problem: Problem) -> Problem {
        locate(&self.entry, &self.settings, problem, "/items", "/settings")
    }
}

/// `problem` with the line of the closest component above its pointer. The
/// pointers of `lines` begin with `to` where those of problems have `from`.
fn locate(
    entry: &str,
    lines: &BTreeMap<String, u32>,
    problem: Problem,
    from: &str,
    to: &str,
) -> Problem {
    let mut at = match problem.path.strip_prefix(from) {
        Some(rest) => format!("{to}{rest}"),
        None => problem.path.clone(),
    };
    let field = problem.path.rsplit('/').next().unwrap_or_default();
    let mut named = problem.message.clone();
    // An index says nothing in the source.
    if !field.is_empty() && !field.bytes().all(|b| b.is_ascii_digit()) {
        named = format!("{field}: {named}");
    }
    loop {
        if let Some(line) = lines.get(&at) {
            return Problem {
                file: format!("{entry}:{line}"),
                path: String::new(),
                message: named,
                ..problem
            };
        }
        let Some(end) = at.rfind('/') else {
            return problem;
        };
        at.truncate(end);
    }
}
