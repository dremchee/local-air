//! Installed extension packages: the checked ones with the values of their
//! settings, and the ones that failed with the reasons. See `EXTENSIONS.md`.
use air_package::{Package, Problem, QuickKind, Value};
use std::path::{Path, PathBuf};

/// Packages one panel loads. Later ones are reported as failed.
pub const MAX_PACKAGES: usize = 16;
/// Package buttons in the quick panel, after the three stock ones, so the
/// grid stays within three rows.
pub const MAX_QUICK: usize = 6;

/// A quick panel button of a package: the package and the button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuickButton {
    pub package: usize,
    pub button: usize,
}

/// Package screens in the home carousel, after the quick panel.
pub const MAX_CAROUSEL: usize = 6;

/// A package screen in the home carousel: the package and the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarouselScreen {
    pub package: usize,
    pub screen: usize,
}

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

    /// The quick panel buttons of the installed packages, in order.
    pub fn quick_buttons(&self) -> Vec<QuickButton> {
        let mut buttons = Vec::new();
        for (package, installed) in self.installed.iter().enumerate() {
            for button in 0..installed.package.manifest.quick.len() {
                if buttons.len() < MAX_QUICK {
                    buttons.push(QuickButton { package, button });
                }
            }
        }
        buttons
    }

    /// The screens of the installed packages in the home carousel, in
    /// order.
    pub fn carousel(&self) -> Vec<CarouselScreen> {
        let all = self
            .installed
            .iter()
            .enumerate()
            .flat_map(|(package, installed)| {
                (0..installed.package.screens.len())
                    .map(move |screen| CarouselScreen { package, screen })
            });
        all.take(MAX_CAROUSEL).collect()
    }

    /// The number of screens in the home carousel.
    pub fn carousel_len(&self) -> u8 {
        let screens = self
            .installed
            .iter()
            .map(|i| i.package.screens.len())
            .sum::<usize>();
        screens.min(MAX_CAROUSEL) as u8
    }

    /// Whether a button is a switch, as opposed to a shortcut to a screen.
    pub fn quick_switch(&self, button: QuickButton) -> bool {
        self.quick_setting(button).is_some()
    }

    /// The screen a shortcut button opens.
    pub fn quick_screen(&self, button: QuickButton) -> Option<usize> {
        let installed = self.installed.get(button.package)?;
        let QuickKind::Open { screen } = &installed.package.manifest.quick.get(button.button)?.kind
        else {
            return None;
        };
        installed
            .package
            .screens
            .iter()
            .position(|s| s.id == *screen)
    }

    /// The setting a switch button flips.
    fn quick_setting(&self, button: QuickButton) -> Option<usize> {
        let installed = self.installed.get(button.package)?;
        let QuickKind::Toggle { setting } =
            &installed.package.manifest.quick.get(button.button)?.kind
        else {
            return None;
        };
        installed
            .package
            .settings
            .items
            .iter()
            .position(|s| s.id == *setting)
    }

    /// Whether a switch button is on.
    pub fn quick_on(&self, button: QuickButton) -> bool {
        self.quick_setting(button)
            .and_then(|setting| self.value(button.package, setting))
            == Some(&Value::Toggle(true))
    }

    /// Press a quick panel button.
    pub fn press_quick(&mut self, button: QuickButton) -> bool {
        self.quick_setting(button)
            .is_some_and(|setting| self.toggle(button.package, setting))
    }

    /// Changes whenever the quick panel buttons look different, so cached
    /// frames of the panel know to repaint.
    pub fn quick_key(&self) -> u64 {
        let buttons = self.quick_buttons();
        let on = buttons
            .iter()
            .enumerate()
            .filter(|(_, &button)| self.quick_on(button))
            .fold(0, |bits, (index, _)| bits | 1 << index);
        (buttons.len() as u64) << 32 | on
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
    fn a_quick_button_switches_its_setting() {
        let mut registry = Registry::scan(&packages());
        let buttons = registry.quick_buttons();
        let at = |button| QuickButton { package: 0, button };
        assert_eq!(buttons, [at(0), at(1)]);
        assert_eq!(registry.quick_screen(buttons[0]), Some(0));
        assert!(!registry.quick_switch(buttons[0]));
        assert!(!registry.press_quick(buttons[0]));
        let key = registry.quick_key();
        assert!(registry.quick_switch(buttons[1]));
        assert!(!registry.quick_on(buttons[1]));
        assert!(registry.press_quick(buttons[1]));
        assert!(registry.quick_on(buttons[1]));
        assert_eq!(registry.installed[0].values[0], Value::Toggle(true));
        assert_ne!(registry.quick_key(), key);
        assert_eq!(Registry::default().quick_key(), 0);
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
