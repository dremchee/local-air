//! The add-on emulator: the window shows one add-on folder as the only
//! installed add-on, loads it again after every save and reports its
//! problems in the terminal and the title. Keys change the readings.
use crate::{
    install::Installer,
    log::{self, Entry, Events},
    program::{Program, Progress},
};
use air_display::{
    app::packages::{Failed, Registry},
    Preview, KEYS,
};
use air_package::Problem;
use serde_json::Value;
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const CHECK: Duration = Duration::from_millis(500);

pub struct Addon {
    dir: PathBuf,
    /// Setting values, kept across reloads and runs of the emulator.
    store: PathBuf,
    signature: Option<u64>,
    /// The running code of an add-on with API 2.
    program: Option<Program>,
    /// A saved version that is still starting.
    next: Option<Program>,
    /// A version loaded or failed since the start.
    settled: bool,
    checked: Instant,
    /// The title line: the add-on and whether it loaded.
    pub status: String,
    /// Every load since the start, for the side panel.
    pub log: Vec<Entry>,
    /// Present when `lair dev` opened the window.
    installer: Option<Installer>,
    /// The button was clicked since the last poll.
    clicked: bool,
    /// The reading the arrow keys change, in card order.
    pub reading: usize,
}

/// A hash of the names, sizes and times of the visible files in `dir`.
fn signature(dir: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    let mut dirs = vec![dir.to_owned()];
    let mut found = Vec::new();
    while let Some(at) = dirs.pop() {
        for entry in fs::read_dir(&at).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                dirs.push(entry.path());
            } else {
                found.push((entry.path(), meta.len(), meta.modified().ok()));
            }
        }
    }
    found.sort();
    found.hash(&mut hasher);
    hasher.finish()
}

impl Addon {
    pub fn new(dir: PathBuf) -> Self {
        let store = std::env::temp_dir().join("local-air-emulator");
        Self {
            dir,
            store,
            signature: None,
            program: None,
            next: None,
            settled: false,
            checked: Instant::now(),
            status: String::new(),
            log: Vec::new(),
            installer: std::env::var_os("LAIR")
                .map(PathBuf::from)
                .filter(|lair| lair.is_file())
                .map(Installer::new),
            clicked: false,
            reading: 2,
        }
    }

    /// Load the add-on again when a file changed and run its code. True when
    /// the display may have changed.
    pub fn poll(&mut self, ui: &mut Preview, now: Instant) -> bool {
        let reloaded = self.reload(ui, now) | self.prepare(ui, now);
        let ran = match &mut self.program {
            Some(program) => program.tick(ui, &mut self.log, now),
            None => {
                ui.app.packages.taps.clear();
                false
            }
        };
        let clicked = std::mem::take(&mut self.clicked);
        let installed = self.installer.as_mut().is_some_and(|installer| {
            if clicked {
                installer.click(&self.dir, now);
            }
            installer.poll(&mut self.log, now)
        });
        reloaded || ran || installed || clicked
    }

    /// What the side panel shows under Logs.
    pub fn events(&self) -> Events<'_> {
        Events {
            entries: &self.log,
            install: self.installer.as_ref().map(Installer::label),
        }
    }

    /// The install button was clicked.
    pub fn install(&mut self) {
        self.clicked = true;
    }

    fn reload(&mut self, ui: &mut Preview, now: Instant) -> bool {
        if self.signature.is_some() && now < self.checked + CHECK {
            return false;
        }
        self.checked = now;
        let signature = signature(&self.dir);
        if self.signature == Some(signature) {
            return false;
        }
        self.signature = Some(signature);
        self.next = None;
        if air_lua::runs(&self.dir) {
            match Program::start(&self.dir, now) {
                Ok(next) => {
                    self.next = Some(next);
                    return false;
                }
                Err(problems) => return self.refused(ui, problems),
            }
        }
        self.program = None;
        let mut registry = Registry::load([self.dir.clone()]);
        registry.store_in(&self.store);
        ui.egui.replace_packages(&mut ui.app, registry);
        self.report(ui)
    }

    /// See how far a starting program is.
    fn prepare(&mut self, ui: &mut Preview, now: Instant) -> bool {
        let Some(next) = &mut self.next else {
            return false;
        };
        match next.prepare(&self.store, ui, &mut self.log, now) {
            Progress::Waiting => false,
            Progress::Ready => {
                self.program = self.next.take();
                self.report(ui)
            }
            Progress::Failed(problems) => {
                self.next = None;
                self.refused(ui, problems)
            }
        }
    }

    /// The new version cannot run.
    fn refused(&mut self, ui: &mut Preview, problems: Vec<Problem>) -> bool {
        if self.program.is_some() {
            // The last working version stays on the display.
            self.failed(problems.iter());
            return true;
        }
        let name = self.folder();
        let mut registry = Registry::default();
        registry.failed.push(Failed { name, problems });
        ui.egui.replace_packages(&mut ui.app, registry);
        self.report(ui)
    }

    /// Whether a program works on an answer, so the window looks again soon.
    pub fn busy(&self) -> bool {
        let busy = |program: &Option<Program>| program.as_ref().is_some_and(Program::busy);
        busy(&self.next) || busy(&self.program)
    }

    /// Say what is installed now or why nothing is.
    fn report(&mut self, ui: &Preview) -> bool {
        let first = !std::mem::replace(&mut self.settled, true);
        let packages = &ui.app.packages;
        self.status = if let Some(installed) = packages.installed.first() {
            let manifest = &installed.package.manifest;
            eprintln!(
                "{} {} loaded: {} screens. Find it in Settings > Add-ons and in the home row.",
                manifest.id,
                manifest.version,
                installed.package.screens.len()
            );
            let name = format!("{} {}", manifest.id, manifest.version);
            let screens = installed.package.screens.len();
            let plural = if screens == 1 { "" } else { "s" };
            let event = if first { "Loaded" } else { "Reloaded" };
            let details = format!("{name}, {screens} screen{plural}");
            log::push(&mut self.log, event.into(), details, false);
            name
        } else {
            let problems: Vec<_> = packages
                .failed
                .iter()
                .flat_map(|failed| &failed.problems)
                .collect();
            let status = format!("problems: {}", problems.len());
            self.failed(problems.into_iter());
            status
        };
        true
    }

    fn failed<'a>(&mut self, problems: impl Iterator<Item = &'a Problem>) {
        eprintln!("The add-on did not load:");
        for problem in problems {
            eprintln!("  {problem}");
            log::problem(&mut self.log, "Load failed", problem);
        }
    }

    fn folder(&self) -> String {
        let folder = self.dir.file_name().unwrap_or_default();
        folder.to_string_lossy().into_owned()
    }

    /// Change the selected reading in `state` by `steps` of its step, or
    /// take its data away and give it back with `steps == 0`.
    pub fn change(&self, state: &mut Value, steps: i32) {
        let sensor = &mut state["sensors"][KEYS[self.reading]];
        let step = match KEYS[self.reading] {
            "temperature" => 0.5,
            "humidity" => 2.,
            "pm25" => 5.,
            _ => 50.,
        };
        let value = match (steps, sensor["value"].as_f64()) {
            (0, Some(_)) => Value::Null,
            (0, None) => sensor["raw"].clone(),
            (_, Some(value)) => (value + step * f64::from(steps)).max(0.).into(),
            (_, None) => return,
        };
        sensor["raw"] = if value.is_null() {
            sensor["raw"].clone()
        } else {
            value.clone()
        };
        sensor["value"] = value;
    }

    /// The add-on, or its folder while it does not load.
    pub fn name(&self) -> String {
        if self.status.is_empty() || self.status.starts_with("problems") {
            self.folder()
        } else {
            self.status.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn copy(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap().flatten() {
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    #[test]
    fn a_saved_edit_reloads_the_add_on() {
        let dir = std::env::temp_dir().join(format!("emulator-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        copy(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sdk/examples/rooms"),
            &dir,
        );
        let mut ui = Preview::new().unwrap();
        let mut addon = Addon::new(dir.clone());
        let start = Instant::now();
        assert!(addon.poll(&mut ui, start));
        assert_eq!(addon.status, "home.rooms 1.0.0");
        assert_eq!(ui.app.packages.installed.len(), 1);
        // Nothing changed: no reload, and none sooner than the check interval.
        assert!(!addon.poll(&mut ui, start + CHECK));
        fs::write(dir.join("settings.json"), "{").unwrap();
        assert!(!addon.poll(&mut ui, start + CHECK / 2));
        assert!(addon.poll(&mut ui, start + CHECK * 3));
        assert_eq!(addon.status, "problems: 1");
        assert!(ui.app.packages.installed.is_empty());
        let [loaded, failed] = &addon.log[..] else {
            panic!("expected two entries");
        };
        assert_eq!(loaded.event, "Loaded");
        assert_eq!(loaded.details, "home.rooms 1.0.0, 1 screen");
        assert!(!loaded.error);
        assert_eq!(failed.event, "Load failed, settings.json");
        assert!(failed.error);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keys_change_the_selected_reading() {
        let mut addon = Addon::new(PathBuf::new());
        addon.reading = KEYS.iter().position(|k| *k == "co2").unwrap();
        let mut state = json!({"sensors": {"co2": {"raw": 640.0, "value": 640.0}}});
        let value = |state: &Value| state["sensors"]["co2"]["value"].as_f64();
        addon.change(&mut state, 2);
        assert_eq!(value(&state), Some(740.));
        addon.change(&mut state, 0);
        assert_eq!(value(&state), None);
        addon.change(&mut state, 1);
        assert_eq!(value(&state), None);
        addon.change(&mut state, 0);
        assert_eq!(value(&state), Some(740.));
    }
}
