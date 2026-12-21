//! Portable, versioned data only. Never import a database, filesystem paths,
//! recorder checkpoints, device identity, or an entire settings profile.
mod history;
mod profile;
mod recovery;

use crate::app::preferences::Preferences;
use history::Quarter;
pub(crate) use profile::Settings;
pub(crate) use recovery::present as restore_pending;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

static RESTART: AtomicBool = AtomicBool::new(false);

pub fn restore_requires_restart() -> bool {
    RESTART.load(Ordering::Acquire)
}

/// Called before the first profile read in both the boot helper and the live panel.
pub fn recover_backup() -> crate::Result<()> {
    recovery::recover(Path::new(device_paths::CONFIG)).map(drop)
}

pub(crate) const MAX_BYTES: usize = 512 * 1024;

// Changing the tuple layout or channel order requires a new format.
#[derive(Serialize, Deserialize)]
enum Format {
    #[serde(rename = "local-air.cgs1.v1")]
    Cgs1,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Backup {
    format: Format,
    settings: Settings,
    #[serde(deserialize_with = "history::decode")]
    quarters: Vec<Quarter>,
}

pub(crate) fn parse(body: &[u8]) -> Result<Backup, u16> {
    if body.len() > MAX_BYTES {
        return Err(413);
    }
    let backup: Backup = serde_json::from_slice(body).map_err(|_| 422u16)?;
    backup.settings.check()?;
    history::check(&backup.quarters)?;
    Ok(backup)
}

pub(crate) fn export(dir: &Path, settings: &Value) -> Result<Vec<u8>, u16> {
    let settings: Settings = serde_json::from_value(settings.clone()).map_err(|_| 500u16)?;
    settings.check()?;
    let backup = Backup {
        format: Format::Cgs1,
        settings,
        quarters: history::read(dir)?,
    };
    history::check(&backup.quarters)?;
    let bytes = serde_json::to_vec(&backup).map_err(|_| 500u16)?;
    if bytes.len() > MAX_BYTES {
        return Err(413);
    }
    Ok(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RestoreStep {
    Check,
    Apply,
}

/// The caller holds the maintenance slot throughout. Preflight the settings
/// before committing history, then apply only the allowlisted profile.
pub(crate) fn restore(
    dir: &Path,
    backup: Backup,
    mut request: impl FnMut(RestoreStep, &[u8]) -> Result<(), u16>,
) -> Result<usize, u16> {
    let record = serde_json::to_vec(&backup.settings).map_err(|_| 500u16)?;
    if recovery::present(dir).map_err(|_| 500u16)?
        || crate::app::reset::pending(dir).map_err(|_| 500u16)?
    {
        return Err(409);
    }
    if backup.quarters.is_empty() {
        request(RestoreStep::Apply, &record)?;
        return Ok(0);
    }
    let device = dir == Path::new(device_paths::CONFIG);
    if device
        && std::env::var_os("LOCAL_AIR_RESTORE_MARKER").as_deref()
            != Some(device_paths::RESTORE_MARKER.as_ref())
    {
        return Err(503);
    }
    request(RestoreStep::Check, &record)?;
    if device {
        // Recovery must be able to patch the configured local profile.
        let current = Preferences::load_station(dir, "").map_err(|_| 500u16)?;
        if current.setup_pending {
            return Err(409);
        }
    }
    if history::pending(dir)?.is_some() {
        return Err(409);
    }
    let result = (|| {
        recovery::publish(dir, &record).map_err(|_| 500u16)?;
        let inserted = match history::merge_pending(dir, &backup.quarters, &record) {
            Ok(n) => n,
            Err(status) => {
                // A failed COMMIT can leave its outcome uncertain. Only drop
                // the marker after a fresh connection confirms rollback.
                if matches!(history::pending(dir), Ok(None)) {
                    recovery::finish(dir, None).map_err(|_| 500u16)?;
                }
                return Err(status);
            }
        };
        #[cfg(test)]
        tests::power::checkpoint("committed");
        request(RestoreStep::Apply, &record)?;
        #[cfg(test)]
        tests::power::checkpoint("saved");
        recovery::finish(dir, Some(&record)).map_err(|_| 500u16)?;
        Ok(inserted)
    })();
    if result.is_err() && device && recovery::present(dir).unwrap_or(true) {
        // This includes a lost reply or expired session after SQLite committed.
        // Restart before accepting more changes, even if the listener closed.
        RESTART.store(true, Ordering::Release);
    }
    result
}

#[cfg(test)]
mod tests;
