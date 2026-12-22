//! Extension packages of API version 1: descriptions, strings and icons,
//! without code. See `EXTENSIONS.md`. This crate reads a package directory
//! and checks it. It knows nothing about painting: the panel turns the
//! checked package into air-ui components.
//!
//! Every problem names its file and the JSON pointer of the failing value,
//! so an author or an agent can fix the package without reading Rust.
pub mod api2;
pub mod canvas;
mod json;
pub mod manifest;
pub mod screen;
pub mod settings;

pub use manifest::{Manifest, Quick, QuickKind, Version};
pub use screen::{Node, Screen};
pub use settings::{Kind, Setting, Settings, Value};

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

/// The only API version this build reads.
pub const API: u64 = 1;
/// The largest JSON file of a package.
pub const MAX_JSON: u64 = 64 * 1024;
/// The largest icon of a package.
pub const MAX_ICON: u64 = 256 * 1024;

/// One reason a package cannot be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// A stable code, such as `missing_field` or `bad_value`.
    pub code: &'static str,
    /// The file inside the package, such as `manifest.json`.
    pub file: String,
    /// The JSON pointer of the failing value, empty for the whole file.
    pub path: String,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if !self.path.is_empty() {
            write!(f, " {}", self.path)?;
        }
        write!(f, ": {} ({})", self.message, self.code)
    }
}

/// A string the user sees, in English and Russian. Other languages of the
/// panel show the English text.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Text {
    pub en: String,
    pub ru: String,
}

impl Text {
    pub fn get(&self, russian: bool) -> &str {
        if russian {
            &self.ru
        } else {
            &self.en
        }
    }
}

/// A checked package.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub settings: Settings,
    /// In the order of the manifest.
    pub screens: Vec<Screen>,
}

impl Package {
    /// Read and check the package in `dir`. All problems found are
    /// returned together.
    pub fn load(dir: &Path) -> Result<Self, Vec<Problem>> {
        let mut problems = Vec::new();
        let manifest = json::read(dir, "manifest.json", &mut problems)
            .and_then(|value| Manifest::parse(&value, &mut problems));
        let Some(manifest) = manifest else {
            return Err(problems);
        };
        let before = problems.len();
        let settings = match &manifest.settings {
            Some(file) => json::read(dir, file, &mut problems)
                .and_then(|value| Settings::parse(file, &value, &mut problems)),
            None => Some(Settings::default()),
        };
        // Screens refer to settings: broken settings are reported once,
        // not again by every screen that uses them.
        let settings_ok = problems.len() == before;
        // Unreadable settings are one problem, not one more per quick button.
        manifest.check_files(dir, settings.as_ref(), &mut problems);
        let mut screens = Vec::new();
        if let Some(settings) = settings.as_ref().filter(|_| settings_ok) {
            for file in &manifest.screens {
                let screen = json::read(dir, file, &mut problems)
                    .and_then(|value| Screen::parse(file, &value, settings, &mut problems));
                screens.extend(screen);
            }
        }
        for screen in &screens {
            check_icons(dir, screen, &screen.body, &mut problems);
        }
        let settings = settings.unwrap_or_default();
        if problems.is_empty() {
            Ok(Self {
                dir: dir.to_owned(),
                manifest,
                settings,
                screens,
            })
        } else {
            Err(problems)
        }
    }
}

impl Package {
    /// The files the package uses, `manifest.json` included.
    pub fn files(&self) -> BTreeSet<String> {
        let manifest = &self.manifest;
        let mut files = BTreeSet::from(["manifest.json".to_owned()]);
        files.extend(manifest.settings.iter().cloned());
        files.extend(manifest.screens.iter().cloned());
        files.extend(manifest.icon.iter().cloned());
        files.extend(manifest.quick.iter().map(|quick| quick.icon.clone()));
        for screen in &self.screens {
            files.extend(screen.body.icons().into_iter().map(|(file, ..)| file));
        }
        files
    }

    /// Problems of the icon files the package names. [`Package::load`] finds
    /// them for a package made of files, a program calls this for its own.
    pub fn icon_problems(&self) -> Vec<Problem> {
        let mut problems = Vec::new();
        let quick = self.manifest.quick.iter().map(|quick| &quick.icon);
        for file in self.manifest.icon.iter().chain(quick) {
            inside(&self.dir, file, MAX_ICON, &mut problems);
        }
        for screen in &self.screens {
            check_icons(&self.dir, screen, &screen.body, &mut problems);
        }
        problems
    }

    /// Every string the panel may show, with where it is: the panel checks
    /// that its fonts can draw them.
    pub fn visible_texts(&self) -> Vec<(String, String, &str)> {
        let mut texts = Vec::new();
        fn text<'a>(
            texts: &mut Vec<(String, String, &'a str)>,
            file: &str,
            path: String,
            value: &'a Text,
        ) {
            texts.push((file.to_owned(), format!("{path}/en"), value.en.as_str()));
            texts.push((file.to_owned(), format!("{path}/ru"), value.ru.as_str()));
        }
        text(
            &mut texts,
            "manifest.json",
            "/name".into(),
            &self.manifest.name,
        );
        let file = self.manifest.settings.as_deref().unwrap_or_default();
        for (index, setting) in self.settings.items.iter().enumerate() {
            let path = format!("/items/{index}");
            text(&mut texts, file, format!("{path}/label"), &setting.label);
            if let Kind::Choice { options, .. } = &setting.kind {
                for (option, (_, label)) in options.iter().enumerate() {
                    text(
                        &mut texts,
                        file,
                        format!("{path}/options/{option}/label"),
                        label,
                    );
                }
            }
        }
        for (index, setting) in self.settings.items.iter().enumerate() {
            let path = format!("/items/{index}");
            match &setting.kind {
                Kind::Number {
                    unit: Some(unit), ..
                } => texts.push((file.to_owned(), format!("{path}/unit"), unit.as_str())),
                Kind::Text { default, .. } => {
                    texts.push((file.to_owned(), format!("{path}/default"), default.as_str()))
                }
                _ => {}
            }
        }
        fn screen_texts<'a>(
            texts: &mut Vec<(String, String, &'a str)>,
            file: &str,
            node: &'a screen::Node,
        ) {
            if let screen::Element::Text { text: value, .. } = &node.element {
                text(texts, file, format!("{}/text/value", node.path), value);
            }
            if let screen::Element::Canvas(canvas) = &node.element {
                for (index, command) in canvas.commands.iter().enumerate() {
                    if let canvas::Command::Text { text: value, .. } = command {
                        let path = format!("{}/canvas/{index}", node.path);
                        text(texts, file, path, value);
                    }
                }
            }
            for child in node.children() {
                screen_texts(texts, file, child);
            }
        }
        for screen in &self.screens {
            text(&mut texts, &screen.file, "/title".into(), &screen.title);
            screen_texts(&mut texts, &screen.file, &screen.body);
        }
        texts
    }
}

/// Icons of a screen must stay inside the package.
fn check_icons(dir: &Path, screen: &Screen, node: &screen::Node, problems: &mut Vec<Problem>) {
    for (file, _, path) in node.icons() {
        let before = problems.len();
        inside(dir, &file, MAX_ICON, problems);
        for problem in &mut problems[before..] {
            problem.file = screen.file.clone();
            problem.path = path.clone();
        }
    }
}

/// The path of `file` inside `dir`, if it names a regular file that stays
/// inside the package and is at most `limit` bytes.
pub(crate) fn inside(
    dir: &Path,
    file: &str,
    limit: u64,
    problems: &mut Vec<Problem>,
) -> Option<PathBuf> {
    let problem = |code, message: String| Problem {
        code,
        file: file.to_owned(),
        path: String::new(),
        message,
    };
    let relative = Path::new(file);
    if file.is_empty()
        || file.contains('\\')
        || !relative
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        problems.push(problem(
            "bad_path",
            "a path inside the package, such as screens/main.json, is expected".into(),
        ));
        return None;
    }
    let path = dir.join(relative);
    // Links could point outside the package, so every part must be real.
    let mut walked = dir.to_owned();
    for part in relative.components() {
        walked.push(part);
        match std::fs::symlink_metadata(&walked) {
            Ok(meta) if meta.file_type().is_symlink() => {
                problems.push(problem("link", "links are not allowed".into()));
                return None;
            }
            Ok(_) => {}
            Err(_) => {
                problems.push(problem("missing_file", "the file does not exist".into()));
                return None;
            }
        }
    }
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() {
        problems.push(problem("not_a_file", "a file is expected".into()));
        return None;
    }
    if meta.len() > limit {
        problems.push(problem(
            "too_large",
            format!(
                "the file has {} bytes, at most {limit} are allowed",
                meta.len()
            ),
        ));
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod tests;
