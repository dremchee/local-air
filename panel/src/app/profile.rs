//! Create a private sibling for an atomic profile replacement. A power cut
//! can leave a partial file and Linux can reuse the same PID on the next boot.
//! Names carry a random suffix, and the writer holds an exclusive lock until
//! it drops the file. A sibling nobody locks is left over from a dead writer.
use ring::rand::{SecureRandom, SystemRandom};
use rustix::fs::{flock, FlockOperation};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub(crate) fn temporary(path: &Path) -> io::Result<(PathBuf, File)> {
    clean(path);
    for _ in 0..16 {
        let mut bytes = [0u8; 8];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| io::Error::other("random unavailable"))?;
        let suffix: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let temp = path.with_extension(format!("tmp-{}-{suffix}", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
        {
            Ok(f) => {
                flock(&f, FlockOperation::NonBlockingLockExclusive)?;
                return Ok((temp, f));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Removes abandoned `<stem>.tmp-*` siblings of `path`. Only unlocked regular
/// files with one link owned by the directory owner qualify.
fn clean(path: &Path) {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else {
        return;
    };
    let Ok(owner) = fs::symlink_metadata(dir).map(|m| m.uid()) else {
        return;
    };
    let prefix = format!("{}.tmp-", stem.to_string_lossy());
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(&prefix) {
            continue;
        }
        let path = entry.path();
        let Ok(m) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !m.is_file() || m.uid() != owner || m.nlink() != 1 {
            continue;
        }
        let Ok(f) = OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(&path)
        else {
            continue;
        };
        let same = f
            .metadata()
            .is_ok_and(|o| o.dev() == m.dev() && o.ino() == m.ino());
        if same && flock(&f, FlockOperation::NonBlockingLockExclusive).is_ok() {
            let _ = fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn leftovers_never_block_a_save_and_live_writers_are_kept() {
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("profile-temp-{pid}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let target = dir.join("display.json");
        // Old fixed names after a power cut and a reused PID.
        for n in 0..20 {
            fs::write(dir.join(format!("display.tmp-{pid}-{n}")), b"partial").unwrap();
        }
        fs::write(dir.join("weather.tmp-1-0"), b"other profile").unwrap();
        let (live, mut f) = temporary(&target).unwrap();
        f.write_all(b"{}").unwrap();
        let names = |dir: &Path| {
            let mut names: Vec<_> = fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        let live_name = live.file_name().unwrap().to_str().unwrap().to_owned();
        assert_eq!(names(&dir), [live_name.clone(), "weather.tmp-1-0".into()]);
        // A concurrent writer keeps its lock and its file.
        let (other, _g) = temporary(&target).unwrap();
        assert!(live.exists() && other.exists() && live != other);
        fs::rename(&live, &target).unwrap();
        drop(f);
        fs::remove_dir_all(dir).unwrap();
    }
}
