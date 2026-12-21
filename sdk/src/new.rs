//! `lair new`: write a project from a template.
use std::{fs, io, path::Path};

/// A template: its name and its files with their contents.
pub struct Template {
    pub name: &'static str,
    files: &'static [(&'static str, &'static str)],
}

pub const TEMPLATES: &[Template] = &[
    Template {
        name: "basic",
        files: &[
            (
                "manifest.json",
                include_str!("../templates/basic/manifest.json"),
            ),
            (
                "settings.json",
                include_str!("../templates/basic/settings.json"),
            ),
            (
                "screens/main.json",
                include_str!("../templates/basic/screens/main.json"),
            ),
            (
                "assets/icon.svg",
                include_str!("../templates/basic/assets/icon.svg"),
            ),
        ],
    },
    Template {
        name: "lua",
        files: &[
            (
                "manifest.json",
                include_str!("../templates/lua/manifest.json"),
            ),
            ("main.lua", include_str!("../templates/lua/main.lua")),
        ],
    },
    // The working example of the repository, so it has one source.
    Template {
        name: "rooms",
        files: &[
            (
                "manifest.json",
                include_str!("../examples/rooms/manifest.json"),
            ),
            (
                "settings.json",
                include_str!("../examples/rooms/settings.json"),
            ),
            (
                "screens/climate.json",
                include_str!("../examples/rooms/screens/climate.json"),
            ),
            (
                "assets/rooms.svg",
                include_str!("../examples/rooms/assets/rooms.svg"),
            ),
            (
                "assets/compact.svg",
                include_str!("../examples/rooms/assets/compact.svg"),
            ),
        ],
    },
];

pub fn template(name: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.name == name)
}

/// A reverse domain id for a project folder, such as `home.my_air` for
/// `My-Air`.
pub fn default_id(dir: &Path) -> String {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut part: String = name
        .chars()
        .map(|c| match c.to_ascii_lowercase() {
            c @ ('a'..='z' | '0'..='9') => c,
            _ => '_',
        })
        .collect();
    if !part.starts_with(|c: char| c.is_ascii_lowercase()) {
        part.insert_str(0, "addon_");
    }
    part.truncate(32);
    format!("home.{part}")
}

/// Write `template` into `dir`, which must not exist or be empty, with
/// its id and name. Hidden files such as `.DS_Store` or `.git` do not
/// count: the panel never reads them.
pub fn write(template: &Template, dir: &Path, id: &str, name: &str) -> io::Result<()> {
    let visible = |entries: fs::ReadDir| {
        entries
            .flatten()
            .any(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
    };
    if fs::read_dir(dir).is_ok_and(visible) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} is not empty", dir.display()),
        ));
    }
    // The id and name go into JSON strings.
    let quoted = |text: &str| {
        let json = serde_json::to_string(text).expect("a string serializes");
        json[1..json.len() - 1].to_owned()
    };
    let (id, name) = (quoted(id), quoted(name));
    for (path, text) in template.files {
        let text = if *path == "manifest.json" && template.name == "rooms" {
            text.replace("\"home.rooms\"", &format!("\"{id}\""))
        } else {
            text.replace("__ID__", &id).replace("__NAME__", &name)
        };
        let target = dir.join(path);
        fs::create_dir_all(target.parent().expect("a file has a folder"))?;
        fs::write(target, text)?;
    }
    Ok(())
}
