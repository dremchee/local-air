//! Both the original USB guard and the OTA watcher start this supervisor.
//! Neither can restore Wi-Fi until we publish wifi.lock.
use super::{panel, thread, Duration, Instant, Path, Stdio};
use std::{fs, io, os::unix::fs::MetadataExt};

fn pending(marker: &Path, uid: u32) -> io::Result<bool> {
    match fs::symlink_metadata(marker) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(m) if m.is_file() && m.uid() == uid && m.nlink() == 1 && m.mode() & 0o7777 == 0o600 => {
            Ok(true)
        }
        Ok(_) => Err(io::Error::other("invalid settings reset marker")),
    }
}

pub(super) fn recover(
    root: &Path,
    config: &Path,
    session: &Path,
    uid: u32,
    timeout: Duration,
) -> io::Result<()> {
    let marker = config.join(device_paths::RESET_MARKER);
    if !pending(&marker, uid)? {
        return Ok(());
    }

    // Only the pinned base panel knows the durable reset format. Require
    // both a successful exit and removal of the marker before proceeding.
    let mut child = panel::command(root, panel::BASE)?
        .current_dir(session)
        .arg("--recover-settings")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        let error = match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() && !pending(&marker, uid)? {
                    return Ok(());
                }
                return Err(io::Error::other("settings recovery failed"));
            }
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            Ok(None) => io::ErrorKind::TimedOut.into(),
            Err(e) => e,
        };
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::shutdown::fixture;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn helper(dir: &Path, script: &str) {
        let path = dir.join("air-display");
        fs::write(&path, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn only_a_private_reset_marker_can_trigger_recovery() {
        fixture("reset-guard", |_, dir| {
            let uid = fs::metadata(dir).unwrap().uid();
            let marker = dir.join(device_paths::RESET_MARKER);
            let run = || recover(dir, dir, dir, uid, Duration::from_secs(2));
            run().unwrap(); // No marker, no need to run an executable.
            helper(dir, "touch invoked");
            symlink(dir.join("missing"), &marker).unwrap();
            assert!(run().is_err());
            fs::remove_file(&marker).unwrap();
            fs::write(&marker, []).unwrap();
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(run().is_err());
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
            assert!(pending(&marker, uid ^ 1).is_err());
            fs::hard_link(&marker, dir.join("other")).unwrap();
            assert!(run().is_err());
            assert!(!dir.join("invoked").exists());
        });
    }

    #[test]
    fn startup_waits_for_a_clean_exit_and_the_marker_to_disappear() {
        fixture("reset-start", |_, dir| {
            let uid = fs::metadata(dir).unwrap().uid();
            let marker = dir.join(device_paths::RESET_MARKER);
            let run = |timeout| recover(dir, dir, dir, uid, timeout);
            let timeout = Duration::from_secs(2);
            fs::write(&marker, []).unwrap();
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
            assert!(run(timeout).is_err());
            helper(dir, "exit 0");
            assert!(run(timeout).is_err());
            helper(dir, "exec sleep 10");
            assert_eq!(
                run(Duration::from_millis(50)).unwrap_err().kind(),
                io::ErrorKind::TimedOut
            );
            helper(dir, "rm .reset-v1; exit 1");
            assert!(run(timeout).is_err());
            assert!(!marker.exists());
            fs::write(&marker, []).unwrap();
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
            helper(
                dir,
                r#"
                test "$#" -eq 1 && test "$1" = --recover-settings || exit 1
                test ! -e wifi.lock
                rm .reset-v1
            "#,
            );
            run(timeout).unwrap();
            assert!(!marker.exists());
        });
    }
}
