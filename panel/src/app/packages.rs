//! Installed extension packages: the checked ones with the values of their
//! settings, and the ones that failed with the reasons. See `EXTENSIONS.md`.
use air_package::{Kind, Package, Problem, Value};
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
        let Some(installed) = self.installed.get_mut(package) else {
            return false;
        };
        let options = match installed
            .package
            .settings
            .items
            .get(setting)
            .map(|s| &s.kind)
        {
            Some(Kind::Choice { options, .. }) => options.len(),
            _ => return false,
        };
        match installed.values.get_mut(setting) {
            Some(value @ Value::Choice(_)) if option < options => {
                *value = Value::Choice(option);
                true
            }
            _ => false,
        }
    }

    /// Flip a toggle setting. Other settings are left alone.
    pub fn toggle(&mut self, package: usize, setting: usize) -> bool {
        let Some(Value::Toggle(on)) = self
            .installed
            .get_mut(package)
            .and_then(|installed| installed.values.get_mut(setting))
        else {
            return false;
        };
        *on = !*on;
        true
    }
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
}
