//! A trial is scoped to the current private session. The manifest-pinned
//! display is always the boot default and the recovery target.
use std::{
    fs, io,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};

pub(super) const BASE: &str = "base";

fn private(path: &Path, directory: bool, uid: u32) -> io::Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    if m.uid() != uid
        || m.mode() & 0o7077 != 0
        || !(if directory {
            m.is_dir()
        } else {
            m.is_file() && m.nlink() == 1
        })
    {
        return Err(io::Error::other("unexpected panel file or permissions"));
    }
    Ok(m)
}

fn digest(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn executable(root: &Path, id: &str, uid: u32) -> io::Result<PathBuf> {
    if id == BASE {
        return Ok(root.join(device_paths::Programs::running().display));
    }
    if !digest(id) {
        return Err(io::Error::other("invalid panel digest"));
    }
    let slots = root.join("panels");
    let slot = slots.join(id);
    let path = slot.join(device_paths::Programs::running().display);
    private(&slots, true, uid)?;
    private(&slot, true, uid)?;
    let meta = private(&path, false, uid)?;
    if meta.mode() & 0o700 != 0o700 || !(1..=16 * 1024 * 1024).contains(&meta.len()) {
        return Err(io::Error::other("invalid panel release"));
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(&path)?;
    if super::sha256::hex(file)? != id {
        return Err(io::Error::other("panel checksum mismatch"));
    }
    Ok(path)
}

pub(super) fn command(root: &Path, id: &str) -> io::Result<Command> {
    let mut cmd = Command::new(executable(root, id, 0)?);
    if id == BASE {
        cmd.env_remove("LOCAL_AIR_PANEL_SHA256");
    } else {
        cmd.env("LOCAL_AIR_PANEL_SHA256", id);
    }
    Ok(cmd)
}

fn request(dir: &Path) -> Option<String> {
    let path = dir.join("panel.request");
    let m = fs::symlink_metadata(&path).ok()?;
    let read = || -> Option<String> {
        if !m.is_file()
            || m.nlink() != 1
            || m.uid() != fs::metadata(dir).ok()?.uid()
            || m.mode() & 0o077 != 0
            || m.len() > 65
        {
            return None;
        }
        let text = fs::read_to_string(&path).ok()?;
        let id = text.strip_suffix('\n')?;
        (id == BASE || digest(id)).then(|| id.to_owned())
    };
    let id = read();
    fs::remove_file(path).ok()?;
    id.filter(|_| can_switch(dir))
}

pub(super) fn can_switch(dir: &Path) -> bool {
    dir.join("shutdown.token").is_file()
        && [
            "return.request",
            "station.stop",
            "shutdown.request",
            "shutdown.done",
            "shutdown.ready",
        ]
        .iter()
        .all(|name| matches!(dir.join(name).try_exists(), Ok(false)))
}

fn publish(dir: &Path, id: &str) -> io::Result<()> {
    let next = dir.join("panel.version.next");
    fs::write(&next, format!("{id}\n"))?;
    fs::rename(next, dir.join("panel.version"))
}

pub(super) struct Running {
    pub(super) process: super::Watched,
    id: String,
    confirmed: bool,
}

impl Running {
    pub(super) fn start(
        cmd: Command,
        id: String,
        timeout: std::time::Duration,
    ) -> io::Result<Self> {
        Ok(Self {
            process: super::Watched::start(cmd, "panel_heartbeat ", timeout)?,
            id,
            confirmed: false,
        })
    }

    pub(super) fn is_base(&self) -> bool {
        self.id == BASE
    }

    pub(super) fn candidate(
        &mut self,
        dir: &Path,
        prepare: impl FnOnce(&str) -> io::Result<Command>,
    ) -> Option<(String, Command, fs::File)> {
        let shown = self.process.count;
        if !self.confirmed {
            if shown <= self.process.first? {
                return None;
            }
            publish(dir, &self.id).ok()?;
            self.confirmed = true;
        }
        // Leave the request queued during a join. Hold the lock until the
        // old display is reaped so it cannot start another transaction.
        if !dir.join("panel.request").exists() {
            return None;
        }
        let guard = super::wifi::exclusive(dir).ok()?;
        let id = request(dir).filter(|id| id != &self.id)?;
        // Validate the entire release before disturbing the current DRM owner.
        let cmd = prepare(&id).ok()?;
        (can_switch(dir) && !dir.join("panel.stop").try_exists().ok()?).then_some((id, cmd, guard))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::shutdown::fixture;
    use std::os::unix::fs::{symlink, PermissionsExt};

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn only_a_private_matching_release_is_accepted() {
        fixture("panel-file", |_, dir| {
            let uid = fs::metadata(dir).unwrap().uid();
            let slots = dir.join("panels");
            let slot = slots.join(ABC);
            let path = slot.join("air-display");
            fs::create_dir_all(&slot).unwrap();
            fs::write(&path, "abc").unwrap();
            for p in [&slots, &slot, &path] {
                fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
            }
            assert_eq!(executable(dir, ABC, uid).unwrap(), path);
            assert!(executable(dir, ABC, uid ^ 1).is_err());
            fs::write(&path, "abd").unwrap();
            assert!(executable(dir, ABC, uid).is_err());
            fs::write(&path, "abc").unwrap();
            fs::set_permissions(&slot, fs::Permissions::from_mode(0o777)).unwrap();
            assert!(executable(dir, ABC, uid).is_err());
            fs::set_permissions(&slot, fs::Permissions::from_mode(0o700)).unwrap();
            let other = dir.join("other");
            fs::rename(&path, &other).unwrap();
            symlink(other, path).unwrap();
            assert!(executable(dir, ABC, uid).is_err());
        });
    }

    #[test]
    fn rejects_invalid_requests_and_never_queues_during_poweroff() {
        fixture("panel-request", |s, dir| {
            s.arm().unwrap();
            let path = dir.join("panel.request");
            let submit = |id: &str| {
                fs::write(&path, format!("{id}\n")).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
                request(dir)
            };
            for id in ["../air-display", "base\n", &ABC.to_uppercase(), &ABC[..63]] {
                assert!(submit(id).is_none());
            }
            symlink(dir.join("shutdown.token"), &path).unwrap();
            assert!(request(dir).is_none());
            assert!(dir.join("shutdown.token").exists());
            assert_eq!(submit(ABC).as_deref(), Some(ABC));
            assert_eq!(submit(BASE).as_deref(), Some(BASE));
            for marker in [
                "return.request",
                "station.stop",
                "shutdown.request",
                "shutdown.done",
                "shutdown.ready",
            ] {
                fs::write(dir.join(marker), []).unwrap();
                assert!(submit(ABC).is_none());
                fs::remove_file(dir.join(marker)).unwrap();
                assert!(!path.exists());
            }
        });
    }
}
