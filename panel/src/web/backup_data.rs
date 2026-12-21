//! Portable, versioned data only. Never import a database, filesystem paths,
//! recorder checkpoints, device identity, or an entire settings profile.
mod history;
mod profile;
mod recovery;

use super::{panel, settings::Reply};
use crate::app::preferences::Preferences;
use crate::nav::{Navigation, Page};
use history::Quarter;
use profile::Settings;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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

pub(super) const MAX_BYTES: usize = 512 * 1024;

// Changing the tuple layout or channel order requires a new format.
#[derive(Serialize, Deserialize)]
enum Format {
    #[serde(rename = "local-air.cgs1.v1")]
    Cgs1,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Backup {
    format: Format,
    settings: Settings,
    #[serde(deserialize_with = "history::decode")]
    quarters: Vec<Quarter>,
}

pub(super) fn parse(body: &[u8]) -> Result<Backup, u16> {
    if body.len() > MAX_BYTES {
        return Err(413);
    }
    let backup: Backup = serde_json::from_slice(body).map_err(|_| 422u16)?;
    backup.settings.check()?;
    history::check(&backup.quarters)?;
    Ok(backup)
}

// The LCD thread handles only the small settings object.
pub(super) fn snapshot(nav: &Navigation) -> Reply {
    let mut prefs = nav.screen.prefs;
    prefs.pm25.enabled = nav.pm25_opt_in();
    serde_json::to_value(Settings::from(prefs)).map_err(|_| 500)
}

fn target(nav: &Navigation, body: &[u8]) -> Result<Preferences, u16> {
    panel::ready(nav)?;
    if !(nav.page.is_home() || matches!(nav.page, Page::Menu | Page::Web)) {
        return Err(409);
    }
    let settings: Settings = serde_json::from_slice(body).map_err(|_| 422u16)?;
    settings.check()?;
    let mut prev = nav.screen.prefs;
    prev.pm25.enabled = nav.pm25_opt_in();
    let mut next = settings.restored(prev);
    if next.locale.chinese() && !nav.cjk {
        return Err(422);
    }
    if !nav.can_pm25 {
        if next.pm25.enabled != nav.pm25_opt_in() {
            return Err(409);
        }
        next.pm25.enabled = nav.screen.prefs.pm25.enabled;
    }
    Ok(next)
}

pub(super) fn check(nav: &Navigation, body: &[u8]) -> Reply {
    target(nav, body).map(|_| Value::Null)
}

pub(super) fn apply(
    nav: &mut Navigation,
    body: &[u8],
    save: &mut impl FnMut(&mut Navigation) -> bool,
) -> Reply {
    let next = target(nav, body)?;
    panel::commit(nav, next, save)?;
    Ok(json!({"restored":true}))
}

pub(super) fn export(dir: &Path, settings: &Value) -> Result<Vec<u8>, u16> {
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

/// The HTTP worker holds the maintenance slot throughout. Preflight on the
/// LCD before committing history, then enqueue only the allowlisted profile.
pub(super) fn restore(
    dir: &Path,
    backup: Backup,
    mut request: impl FnMut(&'static str, &[u8]) -> Reply,
) -> Result<usize, u16> {
    let record = serde_json::to_vec(&backup.settings).map_err(|_| 500u16)?;
    if recovery::present(dir).map_err(|_| 500u16)?
        || crate::app::reset::pending(dir).map_err(|_| 500u16)?
    {
        return Err(409);
    }
    if backup.quarters.is_empty() {
        request("backup.apply", &record)?;
        return Ok(0);
    }
    let device = dir == Path::new(device_paths::CONFIG);
    if device
        && std::env::var_os("LOCAL_AIR_RESTORE_MARKER").as_deref()
            != Some(device_paths::RESTORE_MARKER.as_ref())
    {
        return Err(503);
    }
    request("backup.check", &record)?;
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
        request("backup.apply", &record)?;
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
