//! The file tells the supervisor to check SQLite. Only a committed row
//! authorizes a settings write. Never stage the uploaded archive on flash.
use super::{history, Settings};
use crate::{app::preferences::Preferences, app::reset, Result};
use device_paths::RESTORE_MARKER;
use ring::digest;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::Path,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    sha256: String,
}

fn checksum(record: &[u8]) -> String {
    crate::web::hex(digest::digest(&digest::SHA256, record).as_ref())
}

pub(super) fn present(dir: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(dir.join(RESTORE_MARKER)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        result => result.map(|_| true),
    }
}

fn check_dir(dir: &Path) -> Result<()> {
    let m = fs::symlink_metadata(dir)?;
    if !m.is_dir() || m.uid() != rustix::process::geteuid().as_raw() || reset::pending(dir)? {
        return Err("invalid or conflicting restore directory".into());
    }
    Ok(())
}

pub(super) fn publish(dir: &Path, record: &[u8]) -> Result<()> {
    check_dir(dir)?;
    let path = dir.join(RESTORE_MARKER);
    let bytes = serde_json::to_vec(&Marker {
        sha256: checksum(record),
    })?;
    let (tmp, mut file) = crate::app::profile::temporary(&path)?;
    let result = (|| {
        file.write_all(&bytes)?;
        file.sync_all()?;
        #[cfg(test)]
        super::tests::power::checkpoint("prepared");
        // The global maintenance slot serializes all publishers.
        fs::rename(&tmp, &path)?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result?;
    #[cfg(test)]
    super::tests::power::checkpoint("published");
    Ok(())
}

pub(super) fn finish(dir: &Path, record: Option<&[u8]>) -> Result<()> {
    if let Some(record) = record {
        // Also cover a previous panel dying between rename and directory sync.
        File::open(dir)?.sync_all()?;
        history::finish(dir, record).map_err(|_| "restore cleanup failed")?;
        #[cfg(test)]
        super::tests::power::checkpoint("cleared");
    }
    fs::remove_file(dir.join(RESTORE_MARKER))?;
    File::open(dir)?.sync_all()?;
    #[cfg(test)]
    super::tests::power::checkpoint("finished");
    Ok(())
}

pub(super) fn recover(dir: &Path) -> Result<bool> {
    if !present(dir)? {
        return Ok(false);
    }
    check_dir(dir)?;
    let bytes = air_offsets::profile::read(
        &dir.join(RESTORE_MARKER),
        rustix::process::geteuid().as_raw(),
    )?;
    let marker: Marker = serde_json::from_slice(&bytes)?;
    if marker.sha256.len() != 64 || !marker.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid restore marker".into());
    }
    let record = history::pending(dir).map_err(|_| "cannot read pending restore")?;
    if let Some(data) = record.as_deref() {
        if marker.sha256 != checksum(data) {
            return Err("mismatched restore record".into());
        }
        let settings: Settings = serde_json::from_slice(data)?;
        settings.check().map_err(|_| "invalid restore settings")?;
        let ini = if dir == Path::new(device_paths::CONFIG) {
            fs::read_to_string("/data/etc/setting.ini")?
        } else {
            String::new()
        };
        let current = Preferences::load_station(dir, &ini)?;
        if current.setup_pending {
            return Err("missing configured display profile".into());
        }
        let next = settings.restored(current);
        if next != current {
            next.save(dir)?;
        }
        #[cfg(test)]
        super::tests::power::checkpoint("saved");
    }
    // No row means either SQLite rolled back or cleanup had already committed.
    finish(dir, record.as_deref())?;
    Ok(true)
}
