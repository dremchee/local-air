//! Installed extension packages: the checked ones with the values of their
//! settings, and the ones that failed with the reasons. See `EXTENSIONS.md`.
use air_package::{Package, Problem, Value};
use std::path::{Path, PathBuf};

/// Packages one panel loads. Later ones are reported as failed.
pub const MAX_PACKAGES: usize = 16;

pub struct Installed {
    pub package: Package,
    /// One value per setting, in the order of the schema.
    pub values: Vec<Value>,
}

pub struct Failed {
    /// The name of the package directory.
    pub name: String,
    pub problems: Vec<Problem>,
}

#[derive(Default)]
pub struct Registry {
    pub installed: Vec<Installed>,
    pub failed: Vec<Failed>,
    /// Where values are stored. Without it they last until the panel
    /// restarts.
    store: Option<PathBuf>,
}

fn problem(code: &'static str, message: impl Into<String>) -> Problem {
    Problem {
        code,
        file: String::new(),
        path: String::new(),
        message: message.into(),
    }
}

impl Registry {
    /// Every directory in `root` is a package, in name order. A missing
    /// `root` means no packages.
    pub fn scan(root: &Path) -> Self {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .collect();
        dirs.sort();
        Self::load(dirs)
    }

    /// Load the packages in `dirs`, in order.
    pub fn load(dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut registry = Self::default();
        for dir in dirs {
            let name = dir
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if registry.installed.len() + registry.failed.len() >= MAX_PACKAGES {
                registry.failed.push(Failed {
                    name,
                    problems: vec![problem(
                        "too_many",
                        format!("at most {MAX_PACKAGES} packages"),
                    )],
                });
                continue;
            }
            match Package::load(&dir) {
                Ok(package) if registry.find(&package.manifest.id).is_some() => {
                    registry.failed.push(Failed {
                        name,
                        problems: vec![problem(
                            "duplicate_id",
                            format!("{} is installed twice", package.manifest.id),
                        )],
                    })
                }
                Ok(package) => {
                    let values = package
                        .settings
                        .items
                        .iter()
                        .map(|setting| setting.default_value())
                        .collect();
                    registry.installed.push(Installed { package, values });
                }
                Err(problems) => registry.failed.push(Failed { name, problems }),
            }
        }
        registry
    }

    pub fn is_empty(&self) -> bool {
        self.installed.is_empty() && self.failed.is_empty()
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.installed
            .iter()
            .position(|installed| installed.package.manifest.id == id)
    }

    /// Move an installed package to the failed ones, such as when the
    /// panel cannot draw its text.
    pub fn fail(&mut self, index: usize, problems: Vec<Problem>) {
        let installed = self.installed.remove(index);
        let name = installed
            .package
            .dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.failed.push(Failed { name, problems });
    }

    /// Pick an option of a choice setting.
    pub fn choose(&mut self, package: usize, setting: usize, option: usize) -> bool {
        match self.value(package, setting) {
            Some(Value::Choice(_)) => self.set(package, setting, Value::Choice(option)),
            _ => false,
        }
    }

    /// Flip a toggle setting. Other settings are left alone.
    pub fn toggle(&mut self, package: usize, setting: usize) -> bool {
        match self.value(package, setting) {
            Some(&Value::Toggle(on)) => self.set(package, setting, Value::Toggle(!on)),
            _ => false,
        }
    }

    /// Move a number setting by `steps` steps, within its range.
    pub fn step(&mut self, package: usize, setting: usize, steps: i32) -> bool {
        let stepped = self.installed.get(package).and_then(|installed| {
            let value = installed.values.get(setting)?;
            let stepped = installed.package.settings.items[setting].stepped(value, steps)?;
            (stepped != *value).then_some(stepped)
        });
        stepped.is_some_and(|value| self.set(package, setting, value))
    }

    /// Set a time setting to minutes after midnight.
    pub fn set_time(&mut self, package: usize, setting: usize, minutes: u16) -> bool {
        match self.value(package, setting) {
            Some(Value::Time(_)) => self.set(package, setting, Value::Time(minutes)),
            _ => false,
        }
    }

    /// Set a text setting. Text over the limit or with line breaks is
    /// refused.
    pub fn set_text(&mut self, package: usize, setting: usize, text: &str) -> bool {
        match self.value(package, setting) {
            Some(Value::Text(_)) => self.set(package, setting, Value::Text(text.to_owned())),
            _ => false,
        }
    }

    fn value(&self, package: usize, setting: usize) -> Option<&Value> {
        self.installed.get(package)?.values.get(setting)
    }

    /// Change a value that fits the setting and store the package's values.
    /// A failed write keeps the new value until the panel restarts.
    fn set(&mut self, package: usize, setting: usize, value: Value) -> bool {
        let Some(installed) = self.installed.get_mut(package) else {
            return false;
        };
        if !installed
            .package
            .settings
            .items
            .get(setting)
            .is_some_and(|s| s.accepts(&value))
        {
            return false;
        }
        installed.values[setting] = value;
        if let Some(store) = &self.store {
            if let Err(error) = save(store, installed) {
                eprintln!("{} settings: {error}", installed.package.manifest.id);
            }
        }
        true
    }

    /// Read the stored values of every package from `store`, and store
    /// changes there from now on. Each package has `ID/settings.json` with
    /// its values by setting id, written like the defaults in its schema.
    pub fn store_in(&mut self, store: &Path) {
        for installed in &mut self.installed {
            let path = values_path(store, installed);
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            match serde_json::from_slice(&bytes) {
                Ok(json) => installed.values = installed.package.settings.read_values(&json),
                Err(error) => eprintln!("{}: {error}", path.display()),
            }
        }
        self.store = Some(store.to_owned());
    }
}

fn values_path(store: &Path, installed: &Installed) -> PathBuf {
    store
        .join(&installed.package.manifest.id)
        .join("settings.json")
}

fn save(store: &Path, installed: &Installed) -> crate::Result<()> {
    use std::io::Write;
    let target = values_path(store, installed);
    let dir = target.parent().ok_or("no directory")?;
    std::fs::create_dir_all(dir)?;
    let json = installed.package.settings.write_values(&installed.values);
    let (temporary, mut file) = crate::app::profile::temporary(&target)?;
    let mut commit = || -> crate::Result<()> {
        file.write_all(&serde_json::to_vec_pretty(&json)?)?;
        file.sync_all()?;
        std::fs::rename(&temporary, &target)?;
        std::fs::File::open(dir)?.sync_all()?;
        Ok(())
    };
    let result = commit();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packages() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../packages")
    }

    #[test]
    fn the_example_packages_load_with_their_defaults() {
        let mut registry = Registry::scan(&packages());
        assert!(registry.failed.is_empty());
        let rooms = registry.find("home.rooms").unwrap();
        assert_eq!(registry.installed[rooms].values[0], Value::Toggle(false));
        assert!(registry.toggle(rooms, 0));
        assert_eq!(registry.installed[rooms].values[0], Value::Toggle(true));
        // The second setting is a choice, not a toggle.
        assert!(!registry.toggle(rooms, 1));
        assert!(registry.choose(rooms, 1, 2));
        assert_eq!(registry.installed[rooms].values[1], Value::Choice(2));
        assert!(!registry.choose(rooms, 1, 3));
        assert!(!registry.choose(rooms, 0, 0));
        assert!(registry.step(rooms, 2, 1));
        assert_eq!(registry.installed[rooms].values[2], Value::Number(1050.));
        assert!(registry.step(rooms, 2, 100));
        // Already at the top.
        assert!(!registry.step(rooms, 2, 1));
        assert!(!registry.step(rooms, 0, 1));
        assert!(registry.set_time(rooms, 3, 22 * 60 + 15));
        assert_eq!(
            registry.installed[rooms].values[3],
            Value::Time(22 * 60 + 15)
        );
        assert!(!registry.set_time(rooms, 3, 24 * 60));
        assert!(!registry.set_time(rooms, 2, 60));
        assert!(registry.set_text(rooms, 4, "Kitchen"));
        assert_eq!(
            registry.installed[rooms].values[4],
            Value::Text("Kitchen".into())
        );
        assert!(!registry.set_text(rooms, 4, &"x".repeat(25)));
        assert!(!registry.set_text(rooms, 4, "two\nlines"));
        assert!(!registry.set_text(rooms, 3, "07:30"));
    }

    #[test]
    fn a_package_installed_twice_fails_the_second_time() {
        let rooms = packages().join("rooms");
        let registry = Registry::load([rooms.clone(), rooms]);
        assert_eq!(registry.installed.len(), 1);
        assert_eq!(registry.failed[0].problems[0].code, "duplicate_id");
    }

    #[test]
    fn a_missing_root_has_no_packages_and_a_broken_one_keeps_its_reasons() {
        assert!(Registry::scan(Path::new("/nonexistent/packages")).is_empty());
        let registry = Registry::load([packages().join("missing")]);
        assert_eq!(registry.failed[0].name, "missing");
        assert_eq!(registry.failed[0].problems[0].code, "missing_file");
    }

    #[test]
    fn values_are_stored_and_read_back() {
        let dir = std::env::temp_dir().join(format!("air-packages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = dir.join("values");
        let mut registry = Registry::scan(&packages());
        registry.store_in(&store);
        let rooms = registry.find("home.rooms").unwrap();
        // Nothing is written until a value changes.
        assert!(!store.exists());
        assert!(registry.toggle(rooms, 0));
        assert!(registry.choose(rooms, 1, 1));
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(store.join("home.rooms/settings.json")).unwrap())
                .unwrap();
        assert_eq!(stored["compact"], true);
        assert_eq!(stored["reading"], "temperature");
        assert_eq!(stored["limit"], 1000);
        let mut again = Registry::scan(&packages());
        again.store_in(&store);
        assert_eq!(
            again.installed[rooms].values,
            registry.installed[rooms].values
        );
        // A broken file leaves the defaults.
        std::fs::write(store.join("home.rooms/settings.json"), "{").unwrap();
        let mut broken = Registry::scan(&packages());
        broken.store_in(&store);
        assert_eq!(broken.installed[rooms].values[0], Value::Toggle(false));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
