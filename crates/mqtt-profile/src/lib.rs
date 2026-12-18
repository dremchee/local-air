//! Private, atomic profile shared only by the local publisher and the LCD.
#![forbid(unsafe_code)]
pub mod report;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::Ipv4Addr,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub const DIR: &str = device_paths::CONFIG;
const FILE: &str = "mqtt.json";
const MAX: u64 = 4096;
/// Compiled into every reader and writer of `mqtt.json`. Bump the number when
/// a change would make an older binary reject or misread the saved profile;
/// the USB tools refuse to pair a panel and a collector with different values.
pub const SCHEMA: &str = "LOCAL_AIR_MQTT_PROFILE_SCHEMA_1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    #[default]
    LocalAir,
    Qingping,
}

impl Format {
    fn is_default(&self) -> bool {
        *self == Self::LocalAir
    }
}

// Do not derive Debug. This record includes the optional password.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub revision: u64,
    pub enabled: bool,
    pub host: Ipv4Addr,
    pub port: u16,
    pub suffix: String,
    #[serde(default, skip_serializing_if = "Format::is_default")]
    pub format: Format,
    /// Remember the local-air preference while using Qingping.
    pub discovery: bool,
    pub username: String,
    pub password: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            revision: 0,
            enabled: false,
            host: Ipv4Addr::LOCALHOST,
            port: 1883,
            suffix: "cgs1".into(),
            format: Format::default(),
            discovery: false,
            username: String::new(),
            password: String::new(),
        }
    }
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("invalid MQTT profile ({SCHEMA})"),
    )
}

fn directory(dir: &Path) -> io::Result<fs::Metadata> {
    let m = fs::symlink_metadata(dir)?;
    if !m.is_dir() || m.mode() & 0o077 != 0 || (dir == Path::new(DIR) && m.uid() != 0) {
        return Err(invalid());
    }
    Ok(m)
}

/// Pins the file that supplied a publisher's credentials. An atomic save
/// replaces its directory entry, even when the revision number is reused.
pub struct ProfileFile {
    path: PathBuf,
    parent: (u64, u64),
    _file: File,
    original: fs::Metadata,
}

impl ProfileFile {
    pub fn current(&self) -> bool {
        // A private file alone is insufficient if the directory was replaced
        // or its permissions no longer meet the profile loading policy.
        let Some(dir) = self.path.parent() else {
            return false;
        };
        let Ok(parent) = directory(dir) else {
            return false;
        };
        if (parent.dev(), parent.ino()) != self.parent || parent.uid() != self.original.uid() {
            return false;
        }
        // Keep the original descriptor open so its inode cannot be reused.
        let old = &self.original;
        fs::symlink_metadata(&self.path).is_ok_and(|m| {
            m.dev() == old.dev()
                && m.ino() == old.ino()
                && m.ctime() == old.ctime()
                && m.ctime_nsec() == old.ctime_nsec()
                && m.len() == old.len()
                && m.nlink() == 1
                && m.mode() == old.mode()
                && m.uid() == old.uid()
        })
    }
}

impl Profile {
    pub fn valid_suffix(s: &str) -> bool {
        (1..=24).contains(&s.len())
            && !s.starts_with("sim_")
            && s.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    }
    pub fn valid_auth(&self) -> bool {
        self.username.is_empty() == self.password.is_empty()
            && self.username.len() <= 64
            && self.password.len() <= 128
            && self
                .username
                .chars()
                .chain(self.password.chars())
                // Printable ASCII plus letters and punctuation on the local keyboard.
                .all(|c| {
                    c.is_ascii_graphic() || c == ' ' || c.is_alphabetic() || matches!(c, '¡' | '¿')
                })
    }
    pub fn valid(&self) -> bool {
        (self.host.is_private() || self.host.is_loopback())
            && self.port != 0
            && Self::valid_suffix(&self.suffix)
            && self.valid_auth()
    }

    pub fn load(dir: &Path) -> io::Result<Self> {
        Self::load_watched(dir).map(|(profile, _)| profile)
    }

    pub fn load_watched(dir: &Path) -> io::Result<(Self, Option<ProfileFile>)> {
        let parent = directory(dir)?;
        let path = dir.join(FILE);
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Self::default(), None)),
            Err(e) => return Err(e),
        };
        let m = file.metadata()?;
        if !m.is_file()
            || m.uid() != parent.uid()
            || m.nlink() != 1
            || m.mode() & 0o077 != 0
            || m.len() > MAX
        {
            return Err(invalid());
        }
        let mut bytes = Vec::with_capacity(m.len() as usize + 1);
        (&file).take(MAX + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != m.len() {
            return Err(invalid());
        }
        let profile: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if !profile.valid() {
            return Err(invalid());
        }
        Ok((
            profile,
            Some(ProfileFile {
                path,
                parent: (parent.dev(), parent.ino()),
                _file: file,
                original: m,
            }),
        ))
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        self.replace(dir, None, sync_dir)?.directory_sync
    }

    /// The panel is the only writer. Recheck its draft after the temporary
    /// file is flushed, just before making the change visible to the monitor.
    pub fn save_if_unchanged(&self, dir: &Path, original: &Self) -> io::Result<Committed> {
        if original.revision.checked_add(1) != Some(self.revision) {
            return Err(invalid());
        }
        self.replace(dir, Some(original), sync_dir)
    }

    /// Retry the directory flush alone. Never replace the file a second
    /// time or invalidate a running publisher's pinned descriptor.
    pub fn confirm_saved(&self, dir: &Path) -> io::Result<()> {
        if Self::load(dir)? != *self {
            return Err(invalid());
        }
        sync_dir(dir)
    }

    fn replace(
        &self,
        dir: &Path,
        original: Option<&Self>,
        sync: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<Committed> {
        directory(dir)?;
        if !self.valid() {
            return Err(invalid());
        }
        let target = dir.join(FILE);
        let (temp, mut file) = temporary(dir)?;
        let result = (|| {
            let bytes = serde_json::to_vec(self).map_err(|_| invalid())?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            if let Some(expected) = original {
                if Self::load(dir)? != *expected {
                    return Err(invalid());
                }
            }
            fs::rename(&temp, target)
        })();
        if let Err(e) = result {
            let _ = fs::remove_file(temp);
            return Err(e);
        }
        Ok(Committed {
            directory_sync: sync(dir),
        })
    }
}

/// Rename has committed the new settings, including a possible disable.
/// A directory flush error only affects durability across a power loss.
#[must_use]
pub struct Committed {
    pub directory_sync: io::Result<()>,
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

// An interrupted save can leave a private file behind, and the next Linux
// boot may assign the same PID. Do not truncate or remove another file.
fn temporary(dir: &Path) -> io::Result<(PathBuf, File)> {
    let pid = std::process::id();
    let mut temp = dir.join(format!(".mqtt-{pid}.tmp"));
    let mut suffix = 0;
    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
        {
            Ok(file) => return Ok((temp, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && suffix < 16 => {
                suffix += 1;
                temp = dir.join(format!(".mqtt-{pid}-{suffix}.tmp"));
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;

    #[test]
    fn directory_sync_failure_is_after_publication_and_retry_preserves_identity() {
        let dir = std::env::temp_dir().join(format!("mqtt-durability-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let initial = Profile {
            enabled: true,
            revision: 1,
            ..Profile::default()
        };
        initial.save(&dir).unwrap();
        let old = Profile::load_watched(&dir).unwrap().1.unwrap();
        let disabled = Profile {
            revision: 2,
            ..Profile::default()
        };
        let result = disabled
            .replace(&dir, Some(&initial), |dir| {
                assert!(Profile::load(dir).unwrap() == disabled);
                assert!(!old.current());
                Err(io::ErrorKind::StorageFull.into())
            })
            .unwrap();
        assert_eq!(
            result.directory_sync.unwrap_err().kind(),
            io::ErrorKind::StorageFull
        );
        let active = Profile::load_watched(&dir).unwrap().1.unwrap();
        assert!(initial.confirm_saved(&dir).is_err());
        disabled.confirm_saved(&dir).unwrap();
        assert!(active.current());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
