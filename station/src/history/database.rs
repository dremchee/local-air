//! Shared file validation for the device and simulation history databases.
use rusqlite::{Connection, OpenFlags};
use std::{error::Error, fs, io::Read, path::Path};

pub(crate) fn open_file(path: &Path, expected_id: u32) -> Result<Connection, Box<dyn Error>> {
    if path
        .file_name()
        .is_none_or(|n| n.eq_ignore_ascii_case("Snow.db"))
        || path.as_os_str().as_encoded_bytes().starts_with(b"file:")
        || path == Path::new(":memory:")
    {
        return Err("expected a dedicated local-air database".into());
    }
    if path.try_exists()? {
        if !path.symlink_metadata()?.is_file() {
            return Err("expected a regular file".into());
        }
        let mut file = fs::File::open(path)?;
        if file.metadata()?.len() != 0 {
            let mut header = [0; 72];
            file.read_exact(&mut header)?;
            if !header.starts_with(b"SQLite format 3\0")
                || header[68..] != expected_id.to_be_bytes()
            {
                return Err("refusing a file not created by local-air".into());
            }
        }
    }
    // macOS exposes /tmp and /var through parent symlinks. Keep NOFOLLOW
    // for the actual database file while resolving its parent once.
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let path = parent.canonicalize()?.join(path.file_name().unwrap());
    Ok(Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?)
}
