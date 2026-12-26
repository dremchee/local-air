//! The add-on of the simulator: a program, or the folder of a cargo project
//! that is built again after every change.
use crate::{
    log,
    notice::{Kind, Notices, Topic},
    package,
};
use air_display::{app::App, services::addon::Host, Result};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// How often to look for changed files.
const LOOK: Duration = Duration::from_millis(500);
/// Lines of a failed build that reach the log.
const ERRORS: usize = 40;

/// Put the output of a failed build into the log as one message that starts
/// with the first error.
fn log_errors(output: &str) {
    let lines: Vec<_> = output.lines().collect();
    let first = lines.iter().position(|line| line.starts_with("error"));
    let lines = &lines[first.unwrap_or(0)..];
    let text = lines[..lines.len().min(ERRORS)].join("\n");
    eprintln!("{text}");
    log::push("build", &text);
}

/// Where the folder chosen in the window is kept between runs.
fn remembered() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join("Library/Application Support/Local Air Preview/project"))
}

/// An empty file records an explicit close, so even the sample add-on stays closed.
pub fn remember(dir: Option<&Path>) -> Result<()> {
    let file = remembered().ok_or("missing simulator settings folder")?;
    save_choice(&file, dir)
}

fn save_choice(file: &Path, dir: Option<&Path>) -> Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = dir.map_or(&[][..], |p| p.as_os_str().as_encoded_bytes());
    fs::write(file, bytes)?;
    Ok(())
}

fn saved_choice(file: Option<&Path>, fallback: Option<PathBuf>) -> Option<PathBuf> {
    match file.and_then(|path| fs::read_to_string(path).ok()) {
        Some(path) if path.is_empty() => None,
        Some(path) if Path::new(&path).is_dir() => Some(path.into()),
        _ => fallback,
    }
}

/// A project requested explicitly on this launch takes precedence.
pub fn at_start() -> Option<PathBuf> {
    let env = |name| std::env::var_os(name).map(PathBuf::from);
    env("LOCAL_AIR_ADDON")
        .or_else(|| saved_choice(remembered().as_deref(), env("LOCAL_AIR_DEFAULT_ADDON")))
}

pub struct Project {
    /// The folder or the program that was opened.
    path: PathBuf,
    dir: Option<PathBuf>,
    host: Option<Host>,
    /// The newest file and the number of files at the last build.
    built: Option<(SystemTime, usize)>,
    looked: Option<Instant>,
    build: Option<Receiver<std::result::Result<PathBuf, String>>>,
    /// Packing for the monitor.
    job: Option<Receiver<std::result::Result<String, String>>>,
    /// The last build failed.
    failed: bool,
}

impl Project {
    /// A program, or the folder of a project. An empty folder becomes one.
    pub fn open(path: &Path) -> Result<Self> {
        let mut project = Self {
            path: path.into(),
            dir: None,
            host: None,
            built: None,
            looked: None,
            build: None,
            job: None,
            failed: false,
        };
        if !path.is_dir() {
            project.host = Some(Host::new(path.into()));
            return Ok(project);
        }
        if !path.join("Cargo.toml").exists() {
            create(path)?;
        }
        project.dir = Some(path.into());
        Ok(project)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The folder of a project. A program has none.
    pub fn folder(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn building(&self) -> bool {
        self.build.is_some()
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn packing(&self) -> bool {
        self.job.is_some()
    }

    /// Pack the project for the monitor, and put it there with `upload`.
    pub fn pack(&mut self, upload: bool, notices: &mut Notices) {
        let Some(dir) = self.dir.clone().filter(|_| self.job.is_none()) else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let done = package::pack(&dir).and_then(|(file, program, manifest)| {
                let name = file.file_name().unwrap_or_default();
                let name = name.to_string_lossy();
                let size = fs::metadata(&file).map_or(0, |m| m.len());
                let size = size as f64 / 1e6;
                if !upload {
                    return Ok(format!("Packed {name}, {size:.1} MB"));
                }
                package::upload(&program, &manifest)?;
                Ok(format!("{name} is on the monitor"))
            });
            let _ = tx.send(done);
        });
        self.job = Some(rx);
        let doing = match upload {
            true => "Packing and uploading the add-on…",
            false => "Packing the add-on…",
        };
        notices.show(Topic::Package, Kind::Info, doing);
    }

    fn finish_job(&mut self, notices: &mut Notices) -> bool {
        let Some(Ok(done)) = self.job.as_ref().map(Receiver::try_recv) else {
            return false;
        };
        self.job = None;
        let kind = match done {
            Ok(_) => Kind::Success,
            Err(_) => Kind::Error,
        };
        let said = done.unwrap_or_else(|errors| {
            log_errors(&errors);
            let last = errors.lines().rfind(|line| !line.trim().is_empty());
            last.unwrap_or("packing failed").trim().into()
        });
        air_journal::report!("add-on: {said}");
        notices.show(Topic::Package, kind, said);
        true
    }

    /// Build again although no file changed.
    pub fn rebuild(&mut self) {
        self.built = None;
        self.looked = None;
    }

    /// Call often. True when the display needs a new frame.
    pub fn pump(&mut self, app: &mut App, notices: &mut Notices) -> bool {
        let built = self.finish_job(notices) | self.watch(app, notices);
        let drew = self.host.as_mut().is_some_and(|host| host.pump(app));
        built || drew
    }

    fn watch(&mut self, app: &mut App, notices: &mut Notices) -> bool {
        let Some(dir) = &self.dir else {
            return false;
        };
        if let Some(build) = &self.build {
            let Ok(result) = build.try_recv() else {
                return false;
            };
            self.build = None;
            match result {
                // The host sees a new file by itself.
                Ok(program) => {
                    air_journal::report!("add-on built");
                    if std::mem::take(&mut self.failed) {
                        notices.show(Topic::Build, Kind::Success, "The add-on builds again");
                    }
                    self.host.get_or_insert_with(|| Host::new(program));
                }
                Err(errors) => {
                    log_errors(&errors);
                    self.host = None;
                    self.failed = true;
                    notices.show(Topic::Build, Kind::Error, "The build failed");
                    app.addons
                        .open_mut()
                        .show_message("The build failed, see Logs");
                }
            }
            return true;
        }
        if self.looked.is_some_and(|at| at.elapsed() < LOOK) {
            return false;
        }
        self.looked = Some(Instant::now());
        let mut state = (SystemTime::UNIX_EPOCH, 0);
        scan(dir, &mut state);
        if self.built == Some(state) {
            return false;
        }
        self.built = Some(state);
        let name = dir.file_name().unwrap_or(dir.as_os_str());
        air_journal::report!("building {}", name.to_string_lossy());
        let (tx, rx) = mpsc::channel();
        let dir = dir.clone();
        thread::spawn(move || {
            // The simulator may have switched to another project.
            let _ = tx.send(build(&dir, &[]));
        });
        self.build = Some(rx);
        if self.host.is_none() {
            app.addons.open_mut().show_message("Building…");
        }
        true
    }
}

/// The sources: everything but hidden files, the build folder and the lock
/// file that the build writes.
fn scan(dir: &Path, state: &mut (SystemTime, usize)) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name == "target" || name == "Cargo.lock" {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            scan(&entry.path(), state);
        } else if let Ok(modified) = meta.modified() {
            state.0 = state.0.max(modified);
            state.1 += 1;
        }
    }
}

/// An app opened from the Finder has no cargo in its PATH.
pub fn cargo() -> PathBuf {
    let home = std::env::var_os("HOME").map(|home| Path::new(&home).join(".cargo/bin/cargo"));
    home.filter(|path| path.exists())
        .unwrap_or_else(|| "cargo".into())
}

/// Build the project with `extra` arguments and return its program.
pub fn build(dir: &Path, extra: &[&str]) -> std::result::Result<PathBuf, String> {
    let out = Command::new(cargo())
        .current_dir(dir)
        // Let the rust-toolchain.toml of the project choose.
        .env_remove("RUSTUP_TOOLCHAIN")
        .args(["build", "--message-format=json-render-diagnostics"])
        // egui draws slowly without it, the add-on itself stays quick to build.
        .args(["--config", "profile.dev.package.\"*\".opt-level=2"])
        .args(extra)
        .output()
        .map_err(|e| format!("cargo: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|m| m["target"]["kind"][0] == "bin")
        .filter_map(|m| m["executable"].as_str().map(PathBuf::from))
        .next_back()
        .ok_or_else(|| "the project has no program".into())
}

/// The library that speaks the protocol of this simulator: of its release, or
/// of the checkout it was built in.
fn library() -> Result<String> {
    if let Some(tag) = option_env!("LOCAL_AIR_TAG") {
        return Ok(format!(
            "{{ git = \"https://github.com/dremchee/local-air\", tag = \"{tag}\" }}"
        ));
    }
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/addon");
    let path = local.canonicalize()?.display().to_string();
    Ok(format!("{{ path = {} }}", toml::Value::String(path)))
}

/// Write a first add-on into an empty folder.
fn create(dir: &Path) -> Result<()> {
    let hidden = |name: std::ffi::OsString| name.to_string_lossy().starts_with('.');
    if fs::read_dir(dir)?.flatten().any(|e| !hidden(e.file_name())) {
        return Err("the folder has no Cargo.toml and is not empty".into());
    }
    let name: String = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let name = format!("addon-{}", name.trim_matches('-'));
    let library = library()?;
    // The Rust of this repository, whatever the default of the computer is.
    let channel = include_str!("../../../../rust-toolchain.toml")
        .lines()
        .find(|line| line.starts_with("channel"))
        .ok_or("no channel in rust-toolchain.toml")?;
    fs::write(
        dir.join("rust-toolchain.toml"),
        format!("[toolchain]\n{channel}\n"),
    )?;
    fs::create_dir_all(dir.join("src"))?;
    fs::write(
        dir.join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [dependencies]\nair-addon = {library}\n\n\
             # A project of its own, wherever the folder is.\n[workspace]\n"
        ),
    )?;
    fs::write(dir.join("src/main.rs"), include_str!("../template/main.rs"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use air_display::nav::Page;

    #[test]
    fn closing_remembers_no_project_even_with_a_default() {
        let dir = std::env::temp_dir().join(format!("preview-choice-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("choice");
        let start = || saved_choice(Some(&file), Some("pulse".into()));
        assert_eq!(start(), Some("pulse".into()));
        save_choice(&file, Some(&dir)).unwrap();
        assert_eq!(start().as_deref(), Some(dir.as_path()));
        save_choice(&file, None).unwrap();
        assert_eq!(start(), None);
        save_choice(&file, Some(&dir)).unwrap();
        assert_eq!(start().as_deref(), Some(dir.as_path()));
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    #[ignore = "builds a new project with cargo, which takes a minute"]
    fn an_empty_folder_becomes_a_running_add_on() {
        let dir = std::env::temp_dir().join(format!("local-air-project-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut project = Project::open(&dir).unwrap();
        let mut demo = crate::Demo::usb().unwrap();
        let ui = &mut demo.ui;
        let until = Instant::now() + Duration::from_secs(600);
        while ui.app.addons.open().manifest.is_none() {
            assert!(Instant::now() < until, "{:?}", ui.app.addons.open().error);
            project.pump(&mut ui.app, &mut Notices::default());
            assert!(ui.app.addons.open().error.as_deref() != Some("The build failed, see Logs"));
            std::thread::sleep(Duration::from_millis(50));
        }
        demo.addon = Some(project);
        demo.ui.app.navigation.page = Page::AddonMenu;
        demo.close_project();
        assert!(demo.addon.is_none());
        assert!(demo.ui.app.addons.open().manifest.is_none());
        assert_eq!(demo.ui.app.navigation.page, Page::Sensors);
        assert!(dir.join("Cargo.toml").is_file());
        assert!(dir.join("src/main.rs").is_file());
        fs::remove_dir_all(&dir).unwrap();
    }
}
