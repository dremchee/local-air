//! Portable, versioned data only. Never import a database, filesystem paths,
//! recorder checkpoints, device identity, or an entire settings profile.
mod history;
mod profile;

use super::{panel, settings::Reply};
use crate::nav::{Navigation, Page};
use history::Quarter;
use profile::Settings;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub(super) const MAX_BYTES: usize = 512 * 1024;

// Changing the tuple layout or channel order requires a new format.
#[derive(Serialize, Deserialize)]
enum Format {
    #[serde(rename = "local-air.cgs1.v1")]
    Cgs1,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    format: Format,
    settings: Settings,
    #[serde(deserialize_with = "history::decode")]
    quarters: Vec<Quarter>,
}

fn parse(body: &[u8]) -> Result<Backup, u16> {
    if body.len() > MAX_BYTES {
        return Err(413);
    }
    let backup: Backup = serde_json::from_slice(body).map_err(|_| 422u16)?;
    backup.settings.check()?;
    history::check(&backup.quarters)?;
    Ok(backup)
}

pub(super) fn validate(body: &[u8]) -> Result<(), u16> {
    parse(body).map(drop)
}

// Only these two small operations run on the LCD thread.
pub(super) fn snapshot(nav: &Navigation) -> Reply {
    serde_json::to_value(Settings::from(nav.screen.prefs)).map_err(|_| 500)
}

pub(super) fn apply(
    nav: &mut Navigation,
    body: &[u8],
    save: &mut impl FnMut(&mut Navigation) -> bool,
) -> Reply {
    panel::ready(nav)?;
    if !(nav.page.is_home() || matches!(nav.page, Page::Menu | Page::Web)) {
        return Err(409);
    }
    let settings: Settings = serde_json::from_slice(body).map_err(|_| 422u16)?;
    settings.check()?;
    let prev = nav.screen.prefs;
    let mut next = settings.patch(prev);
    if next.locale.chinese() && !nav.cjk {
        return Err(422);
    }
    if next.pm25_enabled != prev.pm25_enabled {
        if !nav.can_pm25 {
            return Err(409);
        }
        if next.pm25_enabled {
            next.pm25_run = prev.pm25_run.wrapping_add(1);
        }
    }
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

/// Called only after physical confirmation. The database transaction finishes
/// before the HTTP worker queues the small settings update on the LCD thread.
pub(super) fn restore(dir: &Path, body: &[u8]) -> Result<(Vec<u8>, usize), u16> {
    let backup = parse(body)?;
    let settings = serde_json::to_vec(&backup.settings).map_err(|_| 500u16)?;
    let inserted = history::merge(dir, &backup.quarters)?;
    Ok((settings, inserted))
}

#[cfg(test)]
mod tests;
