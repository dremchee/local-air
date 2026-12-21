//! The add-on emulator: the window shows one add-on folder as the only
//! installed add-on, loads it again after every save and reports its
//! problems in the terminal and the title. Keys change the readings.
use crate::log::{self, Entry};
use air_display::{app::packages::Registry, Preview, KEYS};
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
    checked: Instant,
    /// The title line: the add-on and whether it loaded.
    pub status: String,
    /// Every load since the start, for the side panel.
    pub log: Vec<Entry>,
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
            checked: Instant::now(),
            status: String::new(),
            log: Vec::new(),
            reading: 2,
        }
    }

    /// Load the add-on again when a file changed. True when it did.
    pub fn poll(&mut self, ui: &mut Preview, now: Instant) -> bool {
        if self.signature.is_some() && now < self.checked + CHECK {
            return false;
        }
        self.checked = now;
        let signature = signature(&self.dir);
        if self.signature == Some(signature) {
            return false;
        }
        let first = self.signature.is_none();
        self.signature = Some(signature);
        let mut registry = Registry::load([self.dir.clone()]);
        registry.store_in(&self.store);
        ui.egui.replace_packages(&mut ui.app, registry);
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
            log::push(
                &mut self.log,
                Entry {
                    time: log::now(),
                    title: if first { "Loaded" } else { "Reloaded" },
                    error: false,
                    details: vec![[name.clone(), format!("{screens} screen{plural}")]],
                },
            );
            name
        } else {
            let problems: Vec<_> = packages
                .failed
                .iter()
                .flat_map(|failed| &failed.problems)
                .collect();
            eprintln!("The add-on did not load:");
            for p in &problems {
                let path = if p.path.is_empty() {
                    String::new()
                } else {
                    format!(" {}", p.path)
                };
                eprintln!("  {}{path}: {} ({})", p.file, p.message, p.code);
            }
            let status = format!("problems: {}", problems.len());
            let details = problems
                .iter()
                .flat_map(|p| {
                    [
                        [p.file.to_string(), p.path.to_string()],
                        [p.message.to_string(), p.code.to_string()],
                    ]
                })
                .collect();
            log::push(
                &mut self.log,
                Entry {
                    time: log::now(),
                    title: "Load failed",
                    error: true,
                    details,
                },
            );
            status
        };
        true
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

    /// The selected reading and its value, for the title.
    pub fn reading_line(&self, state: &Value) -> String {
        let key = KEYS[self.reading];
        match state["sensors"][key]["value"].as_f64() {
            Some(value) => format!("{key} {value:.1}"),
            None => format!("{key} --"),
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
        assert_eq!((loaded.title, loaded.error), ("Loaded", false));
        assert_eq!(loaded.details, [["home.rooms 1.0.0", "1 screen"]]);
        assert_eq!((failed.title, failed.error), ("Load failed", true));
        assert_eq!(failed.details[0][0], "settings.json");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keys_change_the_selected_reading() {
        let mut addon = Addon::new(PathBuf::new());
        addon.reading = KEYS.iter().position(|k| *k == "co2").unwrap();
        let mut state = json!({"sensors": {"co2": {"raw": 640.0, "value": 640.0}}});
        addon.change(&mut state, 2);
        assert_eq!(addon.reading_line(&state), "co2 740.0");
        addon.change(&mut state, 0);
        assert_eq!(addon.reading_line(&state), "co2 --");
        addon.change(&mut state, 1);
        assert_eq!(addon.reading_line(&state), "co2 --");
        addon.change(&mut state, 0);
        assert_eq!(addon.reading_line(&state), "co2 740.0");
    }
}
