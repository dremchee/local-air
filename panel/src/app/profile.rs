//! Create a private sibling for an atomic profile replacement. A power cut
//! can leave a partial file and Linux can reuse the same PID on the next boot.
use std::{
    fs::{File, OpenOptions},
    io,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

pub(crate) fn temporary(path: &Path) -> io::Result<(PathBuf, File)> {
    let mut suffix = 0;
    loop {
        let temp = path.with_extension(format!("tmp-{}-{suffix}", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
        {
            Ok(f) => return Ok((temp, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && suffix < 16 => suffix += 1,
            Err(e) => return Err(e),
        }
    }
}
