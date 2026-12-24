//! Shared file validation for the device and simulation history databases.
use rusqlite::{Connection, OpenFlags};
use std::{
    error::Error,
    fmt, fs,
    io::Read,
    path::{Path, PathBuf},
};

/// The file is no database at all, as opposed to one of another program.
#[derive(Debug)]
pub(crate) struct Damaged(pub String);

impl fmt::Display for Damaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for Damaged {}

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
        let len = file.metadata()?.len();
        if len != 0 {
            let mut header = [0; 72];
            if len < header.len() as u64 {
                return Err(Damaged("incomplete database header".into()).into());
            }
            file.read_exact(&mut header)?;
            if !header.starts_with(b"SQLite format 3\0") {
                return Err(Damaged("not a database file".into()).into());
            }
            if header[68..] != expected_id.to_be_bytes() {
                return Err("refusing a file not created by local-air".into());
            }
        }
    }
    Ok(Connection::open_with_flags(
        resolve_parent(path)?,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?)
}

/// macOS exposes /tmp and /var through parent symlinks. Resolve the parent
/// once; callers keep SQLITE_OPEN_NOFOLLOW for the database file itself.
pub(crate) fn resolve_parent(path: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let name = path.file_name().ok_or("expected a database file")?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(parent.canonicalize()?.join(name))
}
