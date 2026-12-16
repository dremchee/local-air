//! Create a private sibling for an atomic profile replacement. A power cut
//! can leave a partial file and Linux can reuse the same PID on the next boot.
//! Names carry a random suffix, and the writer holds an exclusive lock until
//! it drops the file. Writers retry if a cleanup wins the race to that lock.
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
            Ok(f) if lock_created(&f)? => return Ok((temp, f)),
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn lock_created(file: &File) -> io::Result<bool> {
    // Another writer may already be cleaning this name between create_new
    // and flock. It may even have finished unlinking it and released its lock.
    match flock(file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(file.metadata()?.nlink() == 1),
        Err(e) if io::Error::from(e).kind() == io::ErrorKind::WouldBlock => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn generated_suffix(s: &str) -> bool {
    let Some((pid, suffix)) = s.split_once('-') else {
        return false;
    };
    if !matches!(pid.as_bytes(), [b'1'..=b'9', ..]) || pid.parse::<u32>().is_err() {
        return false;
    }
    // The old writer tried counters 0 through 16. The new one uses 8 random bytes.
    matches!(suffix.as_bytes(), [b'0'..=b'9'] | [b'1', b'0'..=b'6'])
        || (suffix.len() == 16
            && suffix
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// Removes abandoned siblings matching the writer's names. Only unlocked regular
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
        if !entry
            .file_name()
            .to_str()
            .and_then(|s| s.strip_prefix(&prefix))
            .is_some_and(generated_suffix)
        {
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
    fn cleanup_preserves_unrelated_siblings_with_the_same_prefix() {
        let dir = std::env::temp_dir().join(format!("profile-names-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let target = dir.join("display.json");
        let keep = [
            "display.tmp-backup",
            "display.tmp-other-0",
            "display.tmp-12-17",
            "display.tmp-12-abcdef",
            "display.tmp-12-000000000000000g",
            "display.tmp-12-0.bak",
        ];
        for name in keep {
            fs::write(dir.join(name), b"keep").unwrap();
        }
        let abandoned = dir.join("display.tmp-12-0123456789abcdef");
        fs::write(&abandoned, b"partial").unwrap();
        let (temp, _file) = temporary(&target).unwrap();
        assert!(temp.exists());
        assert!(!abandoned.exists());
        for name in keep {
            assert_eq!(fs::read(dir.join(name)).unwrap(), b"keep");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn writer_retries_when_cleanup_wins_the_creation_race() {
        let dir = std::env::temp_dir().join(format!("profile-race-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let temp = dir.join("display.tmp-12-0123456789abcdef");
        let writer = File::create_new(&temp).unwrap();
        let cleaner = File::open(&temp).unwrap();
        flock(&cleaner, FlockOperation::NonBlockingLockExclusive).unwrap();
        assert!(!lock_created(&writer).unwrap());
        fs::remove_file(&temp).unwrap();
        drop(cleaner);
        assert!(!lock_created(&writer).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn leftovers_never_block_a_save_and_live_writers_are_kept() {
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("profile-temp-{pid}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let target = dir.join("display.json");
        // Old fixed names after a power cut and a reused PID.
        for n in 0..=16 {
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
