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
        Ok(_) => Err(io::Error::other("invalid settings recovery marker")),
    }
}

fn pending_recovery(config: &Path, uid: u32) -> io::Result<bool> {
    let reset = pending(&config.join(device_paths::RESET_MARKER), uid)?;
    let restore = pending(&config.join(device_paths::RESTORE_MARKER), uid)?;
    if reset && restore {
        return Err(io::Error::other("conflicting settings recovery markers"));
    }
    Ok(reset || restore)
}

pub(super) fn recover(
    root: &Path,
    config: &Path,
    session: &Path,
    uid: u32,
    timeout: Duration,
) -> io::Result<()> {
    if !pending_recovery(config, uid)? {
        return Ok(());
    }

    // Only the pinned base panel may recover durable settings changes. Require
    // both a successful exit and absence of either marker before proceeding.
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
                if status.success() && !pending_recovery(config, uid)? {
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

    const MARKERS: [&str; 2] = [device_paths::RESET_MARKER, device_paths::RESTORE_MARKER];

    fn helper(dir: &Path, script: &str) {
        let path = dir.join("air-display");
        fs::write(&path, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn only_a_private_marker_can_trigger_recovery() {
        for name in MARKERS {
            fixture("recovery-guard", |_, dir| {
                let uid = fs::metadata(dir).unwrap().uid();
                let marker = dir.join(name);
                let run = || recover(dir, dir, dir, uid, Duration::from_secs(10));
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
    }

    #[test]
    fn startup_waits_for_a_clean_exit_and_the_marker_to_disappear() {
        for name in MARKERS {
            fixture("recovery-start", |_, dir| {
                let uid = fs::metadata(dir).unwrap().uid();
                let marker = dir.join(name);
                let run = |timeout| recover(dir, dir, dir, uid, timeout);
                let timeout = Duration::from_secs(10);
                fs::write(&marker, []).unwrap();
                fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
                assert!(run(timeout).is_err());
                helper(dir, "exit 0");
                assert!(run(timeout).is_err());
                helper(dir, "exec sleep 60");
                assert_eq!(
                    run(Duration::from_millis(50)).unwrap_err().kind(),
                    io::ErrorKind::TimedOut
                );
                helper(dir, &format!("rm {name}; exit 1"));
                assert!(run(timeout).is_err());
                assert!(!marker.exists());
                fs::write(&marker, []).unwrap();
                fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
                helper(
                    dir,
                    &format!(
                        r#"
                        test "$#" -eq 1 && test "$1" = --recover-settings || exit 1
                        test ! -e wifi.lock
                        rm {name}
                    "#
                    ),
                );
                run(timeout).unwrap();
                assert!(!marker.exists());
            });
        }
    }

    #[test]
    fn recovery_refuses_conflicting_or_replaced_markers() {
        fixture("recovery-conflict", |_, dir| {
            let uid = fs::metadata(dir).unwrap().uid();
            let run = || recover(dir, dir, dir, uid, Duration::from_secs(10));
            for name in MARKERS {
                let marker = dir.join(name);
                fs::write(&marker, []).unwrap();
                fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
            }
            helper(dir, "touch invoked");
            assert!(run().is_err());
            assert!(!dir.join("invoked").exists());

            fs::remove_file(dir.join(device_paths::RESTORE_MARKER)).unwrap();
            helper(dir, "mv .reset-v1 .restore-v1");
            assert!(run().is_err());
            assert!(!dir.join(device_paths::RESET_MARKER).exists());
            assert!(dir.join(device_paths::RESTORE_MARKER).exists());
        });
    }
}
