//! The shared v1 display fields needed to trust saved sensor corrections.
//! New UI-only settings do not change the meaning of older measurements.
pub mod pm25;

use crate::Offsets;
use rustix::fs::{open, Mode, OFlags};
use std::{
    fs::File,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::Path,
};

/// A local-time window can cross midnight; equal endpoints mean empty.
pub fn in_night_window(from: u16, to: u16, minute: u16) -> bool {
    if from <= to {
        (from..to).contains(&minute)
    } else {
        minute >= from || minute < to
    }
}

pub const NEVER: u32 = 99999;
pub const OFF_DELAYS: [u32; 4] = [5, 15, 30, NEVER];
pub const SAVER_DELAYS: [u32; 6] = [NEVER, 1, 5, 10, 15, 30];
pub const SAVERS: [u8; 3] = [0, 2, 1];
pub(crate) const MAX_BYTES: u64 = 16_384;

#[derive(serde::Deserialize)]
pub struct Display {
    pub version: u8,
    pub automatic: bool,
    pub manual: u16,
    pub saver: u8,
    pub saver_min: u32,
    pub adapter_min: u32,
    pub battery_min: u32,
    pub night: bool,
    pub from: u16,
    pub to: u16,
    #[serde(default)]
    pub correction: i64,
    #[serde(default)]
    pub offsets: Offsets,
}

impl Display {
    pub fn valid(&self) -> bool {
        self.version == 1
            && self.offsets.valid()
            && self.correction.unsigned_abs() <= 200 * 366 * 86400
            && (20..=1000).contains(&self.manual)
            && SAVERS.contains(&self.saver)
            && SAVER_DELAYS.contains(&self.saver_min)
            && OFF_DELAYS.contains(&self.adapter_min)
            && OFF_DELAYS.contains(&self.battery_min)
            && self.from < 1440
            && self.to < 1440
    }
}

pub fn offsets(snapshot: Option<&[u8]>) -> Offsets {
    snapshot
        .filter(|bytes| bytes.len() as u64 <= MAX_BYTES)
        .and_then(|bytes| serde_json::from_slice::<Display>(bytes).ok())
        .filter(Display::valid)
        .map(|p| p.offsets)
        .unwrap_or_default()
}

pub fn read(path: &Path, uid: u32) -> io::Result<Vec<u8>> {
    read_with(uid, || {
        Ok(File::from(open(
            path,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NOCTTY,
            Mode::empty(),
        )?))
    })
}

fn read_with(uid: u32, mut open_file: impl FnMut() -> io::Result<File>) -> io::Result<Vec<u8>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid display profile");
    let mut f = open_file()?;
    let mut m = f.metadata()?;
    // A rename between open and fstat may have unlinked our descriptor.
    // Retry once. A missing replacement is not a first-time installation.
    if m.nlink() == 0 {
        f = open_file().map_err(|_| invalid())?;
        m = f.metadata()?;
    }
    if !m.is_file()
        || m.uid() != uid
        || m.mode() & 0o7777 != 0o600
        || m.nlink() != 1
        || m.len() > MAX_BYTES
    {
        return Err(invalid());
    }
    let mut bytes = Vec::with_capacity(m.len() as usize + 1);
    f.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != m.len()
        || bytes.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{')
    {
        return Err(invalid());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn oversized_snapshots_cannot_supply_display_offsets() {
        let mut values = Offsets::default();
        values.0[crate::CO2].milli = 1000;
        let mut snapshot = serde_json::to_vec(&serde_json::json!({
            "version": 1, "automatic": true, "manual": 500, "saver": 0,
            "saver_min": 1, "adapter_min": 5, "battery_min": 5,
            "night": false, "from": 0, "to": 0, "offsets": values,
        }))
        .unwrap();
        snapshot.resize(MAX_BYTES as usize, b' ');
        assert_eq!(offsets(Some(&snapshot)), values);
        snapshot.push(b' ');
        assert_eq!(offsets(Some(&snapshot)), Offsets::default());
    }

    #[test]
    fn concurrent_rename_reads_the_replacement_once() {
        let dir = std::env::temp_dir().join(format!("replace-profile-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let uid = fs::metadata(&dir).unwrap().uid();
        let path = dir.join("display.json");
        let save = |bytes: &[u8]| {
            let next = dir.join("new");
            fs::write(&next, bytes).unwrap();
            fs::set_permissions(&next, fs::Permissions::from_mode(0o600)).unwrap();
            fs::rename(next, &path).unwrap();
        };
        save(b"{}");
        let mut count = 0;
        let bytes = read_with(uid, || {
            count += 1;
            let f = File::open(&path)?;
            if count == 1 {
                save(br#"{"version":1}"#);
                assert_eq!(f.metadata()?.nlink(), 0);
            }
            Ok(f)
        })
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(bytes, br#"{"version":1}"#);
        fs::hard_link(&path, dir.join("alias")).unwrap();
        assert!(read(&path, uid).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
