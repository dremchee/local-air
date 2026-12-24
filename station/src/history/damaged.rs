//! Starting with a history file that SQLite cannot read. The collector must
//! not hand the monitor back to SnowApp over it: the file is set aside and
//! measurements go on in a new one, with the quarters that can still be read.
use super::{
    archive::{Archive, FLOOR},
    database::{resolve_parent, Damaged},
};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use std::{
    error::Error,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

mod salvage;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Added to the name of the file that was set aside. Only the last one stays.
const ASIDE: &str = ".damaged";
const NEW: &str = ".new";
const JOURNAL: &str = "-journal";
/// What a start reads besides the measurements.
const SEEDS: [&str; 3] = ["baseline", "heat", FLOOR];

/// The contents are bad. A full disk, a failed read or a busy database may
/// pass, and a file of another version belongs to another program.
pub(crate) fn is_damaged(e: &(dyn Error + 'static)) -> bool {
    e.is::<Damaged>()
        || matches!(
            e.downcast_ref::<rusqlite::Error>()
                .and_then(rusqlite::Error::sqlite_error_code),
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
        )
}

fn named(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Open the archive, read all that a start needs from it and check the rest:
/// a bad page of another table would only fail later writes.
fn open(path: &Path) -> Result<Archive> {
    if fs::symlink_metadata(path)?.len() == 0 {
        return Err(Damaged("empty history".into()).into());
    }
    let db = Archive::open(path)?;
    db.get("profile")?;
    for key in SEEDS {
        db.get(key)?;
    }
    let check = db
        .connection()
        .query_row("PRAGMA integrity_check(1)", [], |r| r.get::<_, String>(0));
    match check {
        Ok(found) if found == "ok" => Ok(db),
        Ok(found) => Err(Damaged(found.replace('\n', " ")).into()),
        Err(e) if is_damaged(&e) => Err(e.into()),
        Err(e) => {
            // The parts needed for a start were readable.
            air_journal::report!("history not checked: {e}");
            Ok(db)
        }
    }
}

/// Open the archive, or a new one of this board profile in place of a damaged
/// file. The caller holds the station lock.
pub(crate) fn open_or_replace(path: &Path, profile: &str) -> Result<Archive> {
    match open(path) {
        Err(e) if is_damaged(&*e) => {
            air_journal::report!("history is damaged and starts anew: {e}");
            replace(path, profile)?;
            open(path)
        }
        other => other,
    }
}

/// `path` always names either the old file or the complete new one, so a power
/// loss at any point only repeats the replacement.
fn replace(path: &Path, profile: &str) -> Result<()> {
    let path = resolve_parent(path)?;
    let (new, aside) = (named(&path, NEW), named(&path, ASIDE));
    remove(&named(&new, JOURNAL))?;
    remove(&new)?;
    let mut db = Archive::open(&new)?;
    // Any part of the old file may be unreadable, and none is required.
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    if let Ok(old) = Connection::open_with_flags(&path, flags) {
        old.execute_batch("PRAGMA trusted_schema=OFF")?;
        let saved = salvage::copy(&old, &mut db.db)?;
        air_journal::report!("history keeps {saved} quarters of the damaged file");
        // The age of the sensor corrections is checked when they are used.
        for key in SEEDS {
            let value: rusqlite::Result<Option<String>> = old
                .query_row("SELECT value FROM state WHERE key=?", [key], |r| r.get(0))
                .optional();
            if let Ok(Some(value)) = value {
                db.put(key, &value)?;
            }
        }
    }
    db.put("profile", profile)?;
    drop(db);

    if fs::symlink_metadata(&path)?.len() > 0 {
        remove(&aside)?;
        fs::hard_link(&path, &aside)?;
    }
    // SQLite would play a journal that stays here into the new file.
    remove(&named(&path, JOURNAL))?;
    let dir = fs::File::open(path.parent().ok_or("expected a directory")?)?;
    dir.sync_all()?;
    fs::rename(&new, &path)?;
    dir.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests;
