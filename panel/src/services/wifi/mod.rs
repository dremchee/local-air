//! The shared Wi-Fi driver and the panel's settings reset, which also clears
//! the saved networks.
use crate::app::{
    preferences::Preferences,
    reset::{self, Changes},
};
pub use air_wifi::*;
use std::{fs::File, io, path::Path};

/// Collect the removal of every saved network, together with the rest of a reset.
pub(crate) fn clear_for_reset(path: &Path, changes: &mut Changes) -> crate::Result<()> {
    changes.change(path.with_file_name("wifi.conf"), |bytes| {
        Ok(Some(
            without_selection(std::str::from_utf8(bytes)?).into_bytes(),
        ))
    })?;
    changes.change(path.to_owned(), |bytes| {
        Ok(Some(
            without_networks(std::str::from_utf8(bytes)?)?.into_bytes(),
        ))
    })
}

/// Only the live panel uses the shared supplicant files. Simulators and
/// previews operate entirely inside their supplied settings directory.
pub(crate) fn reset_networks(
    dir: &Path,
    defaults: &Preferences,
    save: impl FnOnce() -> crate::Result<()>,
) -> crate::Result<()> {
    if dir == Path::new(device_paths::CONFIG) {
        // A hot-loaded panel can be newer than its supervisor. An unconfirmed
        // OTA pair can still revert to a version without boot recovery.
        check_reset_support(
            std::env::var_os("LOCAL_AIR_RESET_MARKER").as_deref(),
            &Path::new(device_paths::ROOT).join("ota"),
        )?;
        return reset_session(&session()?, Path::new(CONF), dir, defaults, save);
    }
    reset::execute(dir, None, defaults, save)
}

fn session() -> crate::Result<Station> {
    Station::detect(Path::new("."), 0).ok_or_else(|| "Wi-Fi session unavailable".into())
}

fn reset_session(
    session: &Station,
    path: &Path,
    dir: &Path,
    defaults: &Preferences,
    save: impl FnOnce() -> crate::Result<()>,
) -> crate::Result<()> {
    session.reset(
        || reset::execute(dir, Some(path), defaults, save),
        |e| reset::requires_restart(dir, e.as_ref()),
    )
}

fn recover_session(session: &Station, dir: &Path, path: &Path) -> crate::Result<()> {
    session.recover_reset(|| reset::recover(dir, Some(path)).map(drop))
}

fn check_reset_support(marker: Option<&std::ffi::OsStr>, ota: &Path) -> io::Result<()> {
    if marker != Some(device_paths::RESET_MARKER.as_ref())
        || ota.join("install").try_exists()?
        || ota.join("trial").try_exists()?
    {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    Ok(())
}

/// Called by the supervisor before the session lock and workers exist.
pub fn recover_settings() -> crate::Result<()> {
    reset::recover(Path::new(device_paths::CONFIG), Some(Path::new(CONF)))?;
    Ok(())
}

/// A restarted panel must complete an interrupted commit under the same
/// session lock as the original writer, before loading any preferences.
pub fn recover_session_settings() -> crate::Result<()> {
    let dir = Path::new(device_paths::CONFIG);
    if reset::pending(dir)? {
        recover_session(&session()?, dir, Path::new(CONF))?;
    } else if Path::new("wifi.pending").try_exists()? {
        // A previous panel could have died just after unlinking the journal.
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
