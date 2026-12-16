//! Opt-in local shutdown handshake. Only a separate launcher manages power.
use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};

const DIR: &str = "LOCAL_AIR_SHUTDOWN_DIR";
const CHILD_TICKET: &str = "LOCAL_AIR_CHILD_TICKET";
const TOKEN: &str = "shutdown.token";
const REQUEST: &str = "shutdown.request";
const DONE: &str = "shutdown.done";
const READY: &str = "shutdown.ready";

pub(crate) struct Session {
    dir: PathBuf,
    ticket: String,
    uid: u32,
}

impl Session {
    /// The launcher creates a fresh private tmpfs directory. For each restart
    /// the supervisor supplies a new ticket, never one left on disk.
    pub(crate) fn configured(child: bool) -> io::Result<Option<Self>> {
        let Some(dir) = env::var_os(DIR) else {
            return Ok(None);
        };
        let dir = PathBuf::from(dir);
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if dir.as_os_str() != Path::new("/tmp").join(name).as_os_str()
            || !name
                .strip_prefix("air-station.")
                .is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
        {
            return Err(io::Error::other("expected /tmp/air-station.XXXXXX"));
        }
        let ticket = if child {
            env::var(CHILD_TICKET).map_err(io::Error::other)?
        } else {
            fs::read_to_string("/proc/sys/kernel/random/uuid")?
        };
        Self::new(dir, ticket, 0).map(Some)
    }

    fn new(dir: PathBuf, ticket: String, uid: u32) -> io::Result<Self> {
        let m = fs::symlink_metadata(&dir)?;
        if !m.is_dir() || m.uid() != uid || m.mode() & 0o777 != 0o700 {
            return Err(io::Error::other("expected private shutdown directory"));
        }
        if ticket.len() != 37
            || !ticket.bytes().enumerate().all(|(i, b)| match i {
                8 | 13 | 18 | 23 => b == b'-',
                36 => b == b'\n',
                _ => b.is_ascii_hexdigit() && !b.is_ascii_uppercase(),
            })
        {
            return Err(io::Error::other("invalid shutdown ticket"));
        }
        Ok(Self { dir, ticket, uid })
    }

    pub(super) fn configure_child(&self, command: &mut Command) {
        command.env(CHILD_TICKET, &self.ticket);
    }

    fn publish(&self, name: &str) -> io::Result<()> {
        let tmp = self.dir.join("shutdown.next");
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = f
            .write_all(self.ticket.as_bytes())
            .and_then(|()| fs::rename(&tmp, self.dir.join(name)));
        if result.is_err() {
            // A leftover would make every later publish fail with AlreadyExists.
            let _ = fs::remove_file(tmp);
        }
        result
    }

    pub(crate) fn arm(&self) -> io::Result<()> {
        for name in [TOKEN, REQUEST, DONE, READY, "shutdown.next", "shutdown.tmp"] {
            match fs::remove_file(self.dir.join(name)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                other => other?,
            }
        }
        self.publish(TOKEN)
    }

    fn matches(&self, name: &str) -> bool {
        let path = self.dir.join(name);
        // Avoid opening devices, following links or waiting on a FIFO.
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return false;
        }
        let Ok(mut f) = fs::OpenOptions::new()
            .read(true)
            .custom_flags(
                (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
            )
            .open(path)
        else {
            return false;
        };
        let mut bytes = [0; 37];
        f.metadata().is_ok_and(|m| {
            m.is_file()
                && m.uid() == self.uid
                && m.nlink() == 1
                && m.mode() & 0o077 == 0
                && m.len() == 37
        }) && f.read_exact(&mut bytes).is_ok()
            && bytes == self.ticket.as_bytes()
    }

    /// Same ticket as the UI. Never replace a concurrent manual request.
    /// The reader rejects an incomplete write and consumes the token once.
    pub(super) fn request_low_battery(&self) -> io::Result<bool> {
        if !self.matches(TOKEN) {
            return Ok(false);
        }
        let path = self.dir.join(REQUEST);
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
            Err(e) => return Err(e),
        };
        if let Err(e) = file.write_all(self.ticket.as_bytes()) {
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(true)
    }

    pub(crate) fn requested(&self) -> io::Result<bool> {
        if !self.matches(REQUEST) || !self.matches(TOKEN) {
            return Ok(false);
        }
        fs::remove_file(self.dir.join(TOKEN))?;
        fs::remove_file(self.dir.join(REQUEST))?;
        Ok(true)
    }

    pub(crate) fn saved(&self, child: bool) -> io::Result<()> {
        self.publish(if child { DONE } else { READY })
    }

    /// A clean exit alone is not consent to stop monitoring.
    pub(super) fn finish_child(&self, success: bool) -> io::Result<bool> {
        if !success || !self.matches(DONE) {
            return Ok(false);
        }
        fs::rename(self.dir.join(DONE), self.dir.join(READY))?;
        Ok(true)
    }
}

#[cfg(test)]
pub(crate) fn fixture(name: &str, check: impl FnOnce(&Session, &Path)) {
    use std::os::unix::fs::DirBuilderExt;
    let dir = env::temp_dir().join(format!("station-stop-{}-{name}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let uid = fs::metadata(&dir).unwrap().uid();
    let id = "baeb5cc5-fcf0-40be-9375-74b01edce627\n";
    let session = Session::new(dir.clone(), id.into(), uid).unwrap();
    check(&session, &dir);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::{symlink, PermissionsExt},
        process::Stdio,
        time::Duration,
    };

    #[test]
    fn refuses_shared_directory_owner_mismatch_and_symlink() {
        fixture("permissions", |s, dir| {
            let link = dir.join("link");
            symlink(dir, &link).unwrap();
            assert!(Session::new(link, s.ticket.clone(), s.uid).is_err());
            assert!(Session::new(dir.into(), s.ticket.clone(), s.uid ^ 1).is_err());
            assert!(Session::new(dir.into(), "bad".into(), s.uid).is_err());
            fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
            assert!(Session::new(dir.into(), s.ticket.clone(), s.uid).is_err());
        });
    }

    #[test]
    fn rejects_old_or_linked_requests_and_consumes_one_ticket() {
        fixture("tickets", |s, dir| {
            s.publish(REQUEST).unwrap();
            s.publish(READY).unwrap();
            s.arm().unwrap();
            assert!(!s.requested().unwrap());
            assert!(!dir.join(READY).exists());
            let req = dir.join(REQUEST);
            symlink(dir.join(TOKEN), &req).unwrap();
            assert!(!s.requested().unwrap());
            fs::remove_file(&req).unwrap();
            fs::hard_link(dir.join(TOKEN), &req).unwrap();
            assert!(!s.requested().unwrap());
            fs::remove_file(&req).unwrap();
            s.publish("shutdown.tmp").unwrap();
            fs::hard_link(dir.join("shutdown.tmp"), &req).unwrap();
            assert!(!s.requested().unwrap());
            fs::remove_file(dir.join("shutdown.tmp")).unwrap();
            fs::set_permissions(&req, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(!s.requested().unwrap());
            fs::set_permissions(&req, fs::Permissions::from_mode(0o600)).unwrap();
            fs::write(&req, s.ticket.trim()).unwrap();
            assert!(!s.requested().unwrap());
            fs::write(&req, s.ticket.replace('b', "c")).unwrap();
            assert!(!s.requested().unwrap());
            s.publish(REQUEST).unwrap();
            assert!(s.requested().unwrap());
            assert!(!dir.join(TOKEN).exists());
            s.publish(REQUEST).unwrap();
            assert!(!s.requested().unwrap());
        });
    }

    #[test]
    fn battery_request_requires_the_live_ticket_and_never_replaces_the_ui() {
        fixture("charge-race", |s, dir| {
            assert!(!s.request_low_battery().unwrap());
            s.arm().unwrap();
            fs::write(dir.join(TOKEN), s.ticket.replace('b', "c")).unwrap();
            assert!(!s.request_low_battery().unwrap());
            s.arm().unwrap();
            s.publish(REQUEST).unwrap();
            let manual = fs::metadata(dir.join(REQUEST)).unwrap().ino();
            assert!(!s.request_low_battery().unwrap());
            assert_eq!(fs::metadata(dir.join(REQUEST)).unwrap().ino(), manual);
            assert!(s.requested().unwrap());
            assert!(!s.request_low_battery().unwrap());
        });
    }

    #[test]
    fn supervisor_needs_matching_receipt_and_successful_exit() {
        fixture("child", |s, dir| {
            for (script, confirmed) in [
                ("exit 0", false),
                ("echo stale >shutdown.done", false),
                (
                    r#"printf '%s' "$LOCAL_AIR_CHILD_TICKET" >shutdown.done; exit 1"#,
                    false,
                ),
                (
                    r#"printf '%s' "$LOCAL_AIR_CHILD_TICKET" >shutdown.done"#,
                    true,
                ),
            ] {
                s.arm().unwrap();
                s.publish(REQUEST).unwrap();
                assert!(s.requested().unwrap());
                let mut cmd = Command::new("/bin/sh");
                s.configure_child(&mut cmd);
                let child = cmd
                    .current_dir(dir)
                    .args(["-c", &format!("umask 077; {script}")])
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                let ok =
                    crate::supervisor::watch(child, Duration::from_secs(2), Duration::from_secs(1))
                        .is_ok();
                assert_eq!(s.finish_child(ok).unwrap(), confirmed);
                assert_eq!(s.matches(READY), confirmed);
            }
        });
    }
}
