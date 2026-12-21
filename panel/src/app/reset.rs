//! One reset for the touchscreen and the authenticated web panel. Only named
//! preferences participate. Never enumerate the data directory or reset sensors.
mod journal;

use crate::{app::preferences::Preferences, app::App, weather_provider::Config, Result};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

/// Keep small originals in RAM so a rejected save can restore the old settings
/// without leaving copies of credentials on flash.
#[derive(Default)]
pub(crate) struct Changes {
    files: Vec<Change>,
    applied: usize,
}

struct Change {
    path: PathBuf,
    original: Vec<u8>,
    replacement: Option<Vec<u8>>,
}

pub(crate) fn busy(error: &(dyn std::error::Error + 'static)) -> bool {
    error
        .downcast_ref::<io::Error>()
        .is_some_and(|e| e.kind() == io::ErrorKind::WouldBlock)
}

pub(crate) fn pending(dir: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(dir.join(device_paths::RESET_MARKER)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        result => result.map(|_| true),
    }
}

pub(crate) fn requires_restart(dir: &Path, error: &(dyn std::error::Error + 'static)) -> bool {
    error.is::<journal::FinishError>() || pending(dir).unwrap_or(true)
}

fn ota_dir(dir: &Path) -> PathBuf {
    if dir == Path::new(device_paths::CONFIG) {
        Path::new(device_paths::ROOT).join("ota")
    } else {
        dir.join("ota")
    }
}

fn check_directory(path: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != rustix::process::geteuid().as_raw() {
        return Err(io::Error::other("invalid settings directory"));
    }
    Ok(())
}

fn snapshot(path: &Path) -> Result<Option<Vec<u8>>> {
    use rustix::fs::OFlags;
    const MAX: u64 = 65_536;
    let file = match File::options()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(path)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let meta = file.metadata()?;
    if !meta.is_file()
        || (path
            .file_name()
            .is_some_and(|name| name == device_paths::RESET_MARKER)
            && meta.mode() & 0o7777 != 0o600)
        || meta.nlink() != 1
        || meta.len() > MAX
        || meta.uid() != rustix::process::geteuid().as_raw()
    {
        return Err("invalid settings file".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() {
        return Err("settings changed during reset".into());
    }
    Ok(Some(bytes))
}

fn replace(path: &Path, bytes: Option<&[u8]>) -> io::Result<()> {
    let Some(bytes) = bytes else {
        return fs::remove_file(path);
    };
    let (tmp, mut file) = crate::app::profile::temporary(path)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        #[cfg(test)]
        if path
            .file_name()
            .is_some_and(|name| name == device_paths::RESET_MARKER)
        {
            tests::power::checkpoint("prepared");
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn sync_parent(path: &Path) -> io::Result<()> {
    File::open(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?.sync_all()
}

impl Changes {
    pub(crate) fn change(
        &mut self,
        path: PathBuf,
        update: impl FnOnce(&[u8]) -> Result<Option<Vec<u8>>>,
    ) -> Result<()> {
        if let Some(original) = snapshot(&path)? {
            let replacement = update(&original)?;
            if replacement.as_ref() != Some(&original) {
                self.files.push(Change {
                    path,
                    original,
                    replacement,
                });
            }
        }
        Ok(())
    }

    fn clear(&mut self, dir: &Path) -> Result<()> {
        for name in [
            "wifi.json",
            "mqtt.json",
            air_offsets::time::FILE,
            "forecast.addr",
            "weather.json",
            "web-login.v1",
            "web-key.v1",
            "web-cert.v1",
        ] {
            self.change(dir.join(name), |_| Ok(None))?;
        }
        let ota = ota_dir(dir);
        match check_directory(&ota) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            result => {
                result?;
                self.change(ota.join("online"), |_| Ok(None))?;
            }
        }
        Ok(())
    }

    fn prepare(dir: &Path, wifi: Option<&Path>) -> Result<Self> {
        check_directory(dir)?;
        let mut changes = Self::default();
        if let Some(path) = wifi {
            check_directory(path.parent().ok_or("missing Wi-Fi directory")?)?;
            crate::wifi_driver::clear_for_reset(path, &mut changes)?;
        }
        changes.clear(dir)?;
        Ok(changes)
    }

    fn apply(&mut self) -> Result<()> {
        for change in &self.files {
            replace(&change.path, change.replacement.as_deref())?;
            self.applied += 1;
            sync_parent(&change.path)?;
            #[cfg(test)]
            tests::power::checkpoint(change.path.file_name().unwrap().to_str().unwrap());
        }
        Ok(())
    }
}

/// A rejected save can still roll back while the process is alive. If it
/// dies even during rollback, the durable intent takes precedence on restart.
pub(crate) fn execute(
    dir: &Path,
    wifi: Option<&Path>,
    defaults: &Preferences,
    save: impl FnOnce() -> Result<()>,
) -> Result<()> {
    // Startup refuses to choose between two unfinished operations.
    if crate::services::backup::restore_pending(dir)? {
        return Err(io::Error::from(io::ErrorKind::WouldBlock).into());
    }
    let mut changes = Changes::prepare(dir, wifi)?;
    let display = dir.join("display.json");
    let prior = snapshot(&display)?;
    journal::publish(dir, defaults)?;
    let mut saved = false;
    let result = changes.apply().and_then(|_| {
        saved = true;
        save()
    });
    if result.is_err() {
        // The display writer may fail while syncing the directory after rename.
        let mut failed = false;
        if saved && !snapshot(&display).is_ok_and(|bytes| bytes == prior) {
            failed = replace(&display, prior.as_deref())
                .and_then(|_| sync_parent(&display))
                .is_err();
        }
        for change in changes.files[..changes.applied].iter().rev() {
            failed |= replace(&change.path, Some(&change.original))
                .and_then(|_| sync_parent(&change.path))
                .is_err();
        }
        #[cfg(test)]
        tests::power::checkpoint("rollback");
        if failed {
            return Err("settings recovery required".into());
        }
    } else {
        #[cfg(test)]
        tests::power::checkpoint("display.json");
    }
    journal::finish(dir)?;
    result
}

/// Rebuild the allowlist from the current files. Repeated recovery must never
/// advance a sensor counter or recreate a profile removed by a prior attempt.
pub(crate) fn recover(dir: &Path, wifi: Option<&Path>) -> Result<bool> {
    let Some(defaults) = journal::read(dir)? else {
        return Ok(false);
    };
    let mut changes = Changes::prepare(dir, wifi)?;
    let display = dir.join("display.json");
    let current = snapshot(&display)?;
    changes.apply()?;
    if current.as_deref() != Some(serde_json::to_vec(&defaults)?.as_slice()) {
        defaults.save(dir)?;
    }
    #[cfg(test)]
    tests::power::checkpoint("display.json");
    // A previous process may have died between a rename/unlink and its
    // directory sync. Even already-cleared paths need that barrier.
    if let Some(path) = wifi {
        sync_parent(path)?;
    }
    let ota = ota_dir(dir);
    if ota.try_exists()? {
        File::open(ota)?.sync_all()?;
    }
    File::open(dir)?.sync_all()?;
    journal::finish(dir)?;
    Ok(true)
}

impl App {
    pub(crate) fn reset_settings(
        &mut self,
        dir: &Path,
        save: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let _guard = self.connectivity.web.begin_reset(dir)?;
        let old = self.screen.prefs;
        let raw = self.screen.source_utc();
        let mut defaults = Preferences::default();
        defaults.setup_pending = true;
        // These are protocol counters, not settings. Reusing an old ID can
        // suppress a future calibration or show readings from the previous run.
        defaults.pm25.enabled = self.pm25_opt_in();
        defaults.pm25.run = old.pm25.run;
        defaults.pm25.set_enabled(true);
        defaults.co2_calibration_run = old.co2_calibration_run;
        defaults.tvoc_reset_run = old.tvoc_reset_run;
        let result = crate::wifi_driver::reset_networks(dir, &defaults, || {
            self.screen.prefs = defaults;
            self.maintenance.reset_pending = true;
            let result = save(self);
            self.maintenance.reset_pending = false;
            if result.is_err() {
                self.screen.prefs = old;
            }
            result
        });
        if let Err(error) = result {
            if requires_restart(dir, error.as_ref()) {
                // Stop accepting writes until the supervisor restarts this panel.
                self.connectivity.web.close();
                self.screen.prefs.web_enabled = false;
                self.maintenance.reset_recovery_required = true;
            }
            return Err(error);
        }

        self.navigation.selected = defaults.card;
        self.editors.english_input = false;
        self.editors.datetime = Default::default();
        self.editors.location = Default::default();
        self.editors.offset = Default::default();
        self.editors.weather = Default::default();
        self.editors.weather.load(Config::initial());
        self.clear_weather();
        self.connectivity.web.close();
        self.connectivity.web.approve(false);
        self.connectivity.web = Default::default();
        let read_only = self.connectivity.wifi.read_only;
        self.connectivity.wifi = Default::default();
        self.connectivity.wifi.read_only = read_only;
        self.connectivity.wifi_reconnect = Default::default();
        self.connectivity.mqtt.broker = Default::default();
        self.connectivity.mqtt.status = Default::default();
        self.connectivity.mqtt.revision = None;
        self.connectivity.mqtt.pending_revision = None;
        self.connectivity.mqtt.unsynced_revision = None;
        self.connectivity.mqtt.refresh = true;
        self.connectivity.mqtt.report = Default::default();
        self.sync_display_time(raw);
        self.screen.wake(self.navigation.motion.now);
        self.navigation.motion.cancel();
        self.clear_navigation_history();
        self.begin_guide();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
