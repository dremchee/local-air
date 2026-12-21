//! Extension packages installed from the web panel. The browser sends the
//! files of a package folder as text. The panel checks them in a hidden
//! folder and only then puts the package in place of the installed one.
//! See `EXTENSIONS.md`.
use super::settings::Reply;
use crate::app::{
    nav::Navigation,
    packages::{MAX_PACKAGES, ROOT},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// The largest upload: every file of a package as JSON text.
pub(super) const MAX_BYTES: usize = 1 << 20;
const MAX_FILES: usize = 64;
const STAGING: &str = ".incoming";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Upload {
    files: BTreeMap<String, String>,
}

/// A path inside a package: up to four plain names, none of them hidden.
fn valid_path(path: &str) -> bool {
    path.len() <= 128 && path.split('/').count() <= 4 && path.split('/').all(valid_name)
}

/// A file or folder name that cannot leave its folder or hide itself.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn problems(found: &[air_package::Problem]) -> Value {
    let errors: Vec<_> = found
        .iter()
        .map(|p| json!({"code": p.code, "file": p.file, "path": p.path, "message": p.message}))
        .collect();
    json!({"ok": false, "errors": errors})
}

fn sync(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

/// The installed package folders in `root`.
fn installed(root: &Path) -> usize {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| valid_name(&entry.file_name().to_string_lossy()))
        .count()
}

/// Install or update the package in `body` in `root`. A package with
/// problems leaves the installed one as it was and answers with every
/// problem, each with its file and JSON pointer.
pub(super) fn install(root: &Path, body: &[u8]) -> Reply {
    let upload: Upload = serde_json::from_slice(body).map_err(|_| 422u16)?;
    if upload.files.is_empty()
        || upload.files.len() > MAX_FILES
        || !upload.files.keys().all(|path| valid_path(path))
    {
        return Err(422);
    }
    fs::create_dir_all(root).map_err(|_| 500u16)?;
    let staging = root.join(STAGING);
    let _ = fs::remove_dir_all(&staging);
    let result = stage(&staging, &upload).and_then(|()| check_and_place(root, &staging));
    let _ = fs::remove_dir_all(&staging);
    result
}

fn stage(staging: &Path, upload: &Upload) -> Result<(), u16> {
    for (path, text) in &upload.files {
        let target = staging.join(path);
        let dir = target.parent().ok_or(422u16)?;
        fs::create_dir_all(dir).map_err(|_| 500u16)?;
        fs::write(&target, text).map_err(|_| 500u16)?;
    }
    Ok(())
}

fn check_and_place(root: &Path, staging: &Path) -> Reply {
    let package = match air_package::Package::load(staging) {
        Ok(package) => package,
        Err(found) => return Ok(problems(&found)),
    };
    let manifest = &package.manifest;
    let id = manifest.id.clone();
    if !valid_name(&id) {
        return Err(422);
    }
    let target = root.join(&id);
    if !target.exists() && installed(root) >= MAX_PACKAGES {
        return Ok(problems(&[air_package::Problem {
            code: "too_many",
            file: String::new(),
            path: String::new(),
            message: format!("at most {MAX_PACKAGES} packages"),
        }]));
    }
    // The previous version moves aside until the new one is in place.
    let old = root.join(format!(".old-{id}"));
    let _ = fs::remove_dir_all(&old);
    if target.exists() {
        fs::rename(&target, &old).map_err(|_| 500u16)?;
    }
    if fs::rename(staging, &target).is_err() {
        let _ = fs::rename(&old, &target);
        return Err(500);
    }
    let _ = fs::remove_dir_all(&old);
    sync(root).map_err(|_| 500u16)?;
    Ok(json!({"ok": true, "id": id, "version": manifest.version.to_string()}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Removal {
    name: String,
}

/// Remove an installed package or one that failed to load, by the name of
/// its folder. The values of its settings stay for a later installation.
pub(super) fn remove(root: &Path, body: &[u8]) -> Reply {
    let Removal { name } = serde_json::from_slice(body).map_err(|_| 422u16)?;
    if !valid_name(&name) {
        return Err(422);
    }
    let target = root.join(&name);
    if !fs::symlink_metadata(&target).is_ok_and(|m| m.is_dir()) {
        return Err(404);
    }
    let gone: PathBuf = root.join(format!(".removed-{name}"));
    let _ = fs::remove_dir_all(&gone);
    fs::rename(&target, &gone).map_err(|_| 500u16)?;
    let _ = fs::remove_dir_all(&gone);
    sync(root).map_err(|_| 500u16)?;
    Ok(json!({"ok": true}))
}

/// The installed packages and the ones that failed, as the Add-ons page
/// of the panel lists them.
pub(super) fn list(nav: &Navigation) -> Value {
    let russian = nav.screen.prefs.locale == crate::locale::Locale::Ru;
    let registry = &nav.packages;
    let installed: Vec<_> = registry
        .installed
        .iter()
        .map(|installed| {
            let package = &installed.package;
            let manifest = &package.manifest;
            let folder = package
                .dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            json!({
                "name": folder,
                "id": manifest.id,
                "title": manifest.name.get(russian),
                "version": manifest.version.to_string(),
                "screens": package.screens.len(),
                "settings": package.settings.items.len(),
                "quick": manifest.quick.len(),
            })
        })
        .collect();
    let failed: Vec<_> = registry
        .failed
        .iter()
        .map(|failed| json!({"name": failed.name, "errors": problems(&failed.problems)["errors"]}))
        .collect();
    json!({"installed": installed, "failed": failed})
}

/// The folder of installed packages next to the panel's settings.
pub(super) fn root(dir: &Path) -> PathBuf {
    dir.join(ROOT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rooms() -> BTreeMap<String, String> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../packages/rooms");
        [
            "manifest.json",
            "settings.json",
            "screens/climate.json",
            "assets/rooms.svg",
            "assets/compact.svg",
        ]
        .into_iter()
        .map(|file| (file.into(), fs::read_to_string(dir.join(file)).unwrap()))
        .collect()
    }

    fn body(files: &BTreeMap<String, String>) -> Vec<u8> {
        serde_json::to_vec(&json!({ "files": files })).unwrap()
    }

    // Tests run in parallel, so each one gets its own folder.
    fn root(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("air-addons-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_package_installs_updates_and_is_removed() {
        let root = root("update");
        let reply = install(&root, &body(&rooms())).unwrap();
        assert_eq!(
            reply,
            json!({"ok": true, "id": "home.rooms", "version": "1.0.0"})
        );
        assert!(root.join("home.rooms/screens/climate.json").is_file());
        // An update replaces the files and leaves nothing hidden behind.
        let mut files = rooms();
        let manifest = files.get_mut("manifest.json").unwrap();
        *manifest = manifest.replace("\"1.0.0\"", "\"1.1.0\"");
        files.remove("assets/compact.svg");
        let mut manifest: Value = serde_json::from_str(&files["manifest.json"]).unwrap();
        manifest["quick"].as_array_mut().unwrap().pop();
        files.insert("manifest.json".into(), manifest.to_string());
        let reply = install(&root, &body(&files)).unwrap();
        assert_eq!(reply["version"], "1.1.0");
        assert!(!root.join("home.rooms/assets/compact.svg").exists());
        let names: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, ["home.rooms"]);
        assert_eq!(
            remove(&root, br#"{"name":"home.rooms"}"#).unwrap(),
            json!({"ok": true})
        );
        assert_eq!(installed(&root), 0);
        assert_eq!(remove(&root, br#"{"name":"home.rooms"}"#), Err(404));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_broken_package_keeps_the_installed_one() {
        let root = root("broken");
        install(&root, &body(&rooms())).unwrap();
        let mut files = rooms();
        files.insert("settings.json".into(), "{".into());
        let reply = install(&root, &body(&files)).unwrap();
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["errors"][0]["code"], "bad_json");
        assert_eq!(reply["errors"][0]["file"], "settings.json");
        let installed = fs::read_to_string(root.join("home.rooms/settings.json")).unwrap();
        assert_eq!(installed, rooms()["settings.json"]);
        assert!(!root.join(STAGING).exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn paths_and_names_stay_inside_the_folder() {
        for bad in [
            "../x.json",
            "/etc/x",
            ".hidden",
            "a//b",
            "a/../b",
            "a\\b",
            "",
        ] {
            assert!(!valid_path(bad), "{bad}");
        }
        assert!(valid_path("screens/climate.json"));
        let root = root("paths");
        let mut files = rooms();
        files.insert("../escape.json".into(), "{}".into());
        assert_eq!(install(&root, &body(&files)), Err(422));
        assert_eq!(install(&root, br#"{"files":{}}"#), Err(422));
        assert_eq!(install(&root, b"{"), Err(422));
        for name in ["..", ".old-x", "a/b", ""] {
            let body = serde_json::to_vec(&json!({ "name": name })).unwrap();
            assert_eq!(remove(&root, &body), Err(422), "{name}");
        }
        let _ = fs::remove_dir_all(&root);
    }
}
