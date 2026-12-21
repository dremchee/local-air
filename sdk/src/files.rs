//! The files of an add-on folder that `lair install` sends: what the panel
//! reads, without hidden files, links and archives made by `lair pack`.
use std::{fs, path::Path};

/// The largest file of an add-on.
const MAX_FILE: u64 = 1 << 20;
/// How many files an add-on holds at most.
const MAX_FILES: usize = 64;

/// The files of the add-on, as sorted paths with `/`, skipping hidden
/// files and links.
pub fn files(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut dirs = vec![(dir.to_owned(), String::new())];
    while let Some((at, prefix)) = dirs.pop() {
        let Ok(entries) = fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if name.starts_with('.') || entry.file_type().is_ok_and(|t| t.is_symlink()) {
                continue;
            }
            let path = format!("{prefix}{name}");
            if meta.is_dir() {
                if prefix.matches('/').count() < 3 {
                    dirs.push((entry.path(), format!("{path}/")));
                }
            } else if meta.len() <= MAX_FILE && !name.ends_with(".lair") {
                found.push(path);
            }
        }
    }
    found.sort();
    found.truncate(MAX_FILES);
    found
}
