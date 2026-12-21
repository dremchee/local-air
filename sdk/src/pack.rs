//! `lair pack` and the reading of its archives. A `.lair` add-on is a ZIP
//! archive of the files the add-on uses, with `manifest.json` at the top.
//! The same project always gives the same bytes. Firmware packages share the
//! extension but begin with other bytes, so neither passes for the other.
use crate::{check, device, files};
use air_package::{Package, Problem};
use std::{
    collections::BTreeSet,
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

/// What the panel accepts: the bytes of an upload and the files in it.
const MAX_UPLOAD: usize = 1 << 20;
const MAX_FILES: usize = 64;
/// How a firmware package begins.
const FIRMWARE: &[u8] = b"LAIRPKG1";

/// Why a project was not packed.
#[derive(Debug)]
pub enum Refused {
    Problems(Vec<Problem>),
    Error(String),
}

impl From<String> for Refused {
    fn from(error: String) -> Self {
        Self::Error(error)
    }
}

pub struct Packed {
    pub package: Package,
    pub bytes: Vec<u8>,
    pub files: Vec<String>,
    /// Visible files of the project that the add-on does not use.
    pub left_out: Vec<String>,
}

/// A path the panel accepts, as in its installer.
fn valid_path(path: &str) -> bool {
    let name = |name: &str| {
        !name.is_empty()
            && name.len() <= 64
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    path.len() <= 128 && path.split('/').count() <= 4 && path.split('/').all(name)
}

/// The files `package` in `dir` uses.
fn used(dir: &Path, package: &Package) -> Result<BTreeSet<String>, Refused> {
    if !air_lua::runs(dir) {
        return Ok(package.files());
    }
    let manifest = air_package::api2::Manifest::load(dir, &air_lua::CAPABILITIES)
        .map_err(Refused::Problems)?;
    let mut used = BTreeSet::from(["manifest.json".to_owned(), manifest.entry]);
    used.extend(manifest.icon);
    // The code may draw any of the icons later.
    let icons = files::files(dir);
    used.extend(icons.into_iter().filter(|file| file.ends_with(".svg")));
    Ok(used)
}

/// Check the project in `dir` and pack it.
pub fn pack(dir: &Path) -> Result<Packed, Refused> {
    let package = check::check(dir).map_err(Refused::Problems)?;
    let files: Vec<_> = used(dir, &package)?.into_iter().collect();
    if let Some(path) = files.iter().find(|path| !valid_path(path)) {
        return Err(Refused::Error(format!(
            "{path}: use only Latin letters, digits, dots, - and _ in file names"
        )));
    }
    if files.len() > MAX_FILES {
        return Err(Refused::Error(format!(
            "at most {MAX_FILES} files fit in an add-on"
        )));
    }
    let bytes = archive(dir, &files)?;
    // The archive must work without the rest of the project.
    let unpacked = Unpacked::new(&bytes)?;
    check::check(&unpacked.0).map_err(Refused::Problems)?;
    if device::upload(&unpacked.0)?.len() > MAX_UPLOAD {
        return Err(Refused::Error("a CGS1 takes at most 1 MiB".into()));
    }
    let left_out = files::files(dir)
        .into_iter()
        .filter(|file| !files.contains(file))
        .collect();
    Ok(Packed {
        package,
        bytes,
        files,
        left_out,
    })
}

fn archive(dir: &Path, files: &[String]) -> Result<Vec<u8>, String> {
    // The default time is fixed, so the time of a build changes nothing.
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for file in files {
        let bytes = fs::read(dir.join(file)).map_err(|e| format!("{file}: {e}"))?;
        zip.start_file(file.as_str(), options)
            .map_err(|e| format!("{file}: {e}"))?;
        zip.write_all(&bytes).map_err(|e| format!("{file}: {e}"))?;
    }
    zip.finish()
        .map(Cursor::into_inner)
        .map_err(|e| e.to_string())
}

/// An archive in a temporary folder, which goes away with it.
#[derive(Debug)]
pub struct Unpacked(pub PathBuf);

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Unpacked {
    pub fn new(bytes: &[u8]) -> Result<Self, String> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        if bytes.starts_with(FIRMWARE) {
            return Err("this is a firmware package. Install it on the Update page \
                        of the web panel"
                .into());
        }
        let mut zip = ZipArchive::new(Cursor::new(bytes))
            .map_err(|_| "not an add-on archive made by lair pack")?;
        if zip.len() > MAX_FILES {
            return Err(format!("the archive has more than {MAX_FILES} files"));
        }
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("lair-addon-{}-{next}", std::process::id()));
        // An existing folder is somebody else's.
        fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let unpacked = Self(dir);
        let mut left = MAX_UPLOAD as u64;
        for index in 0..zip.len() {
            let mut file = zip.by_index(index).map_err(|e| e.to_string())?;
            let name = file.name().to_owned();
            if file.is_dir() {
                continue;
            }
            if !valid_path(&name) || file.is_symlink() {
                return Err(format!("the archive has an unexpected file {name}"));
            }
            let mut data = Vec::new();
            // The size in the header may be false.
            (&mut file)
                .take(left + 1)
                .read_to_end(&mut data)
                .map_err(|_| format!("{name} is damaged in the archive"))?;
            left = left
                .checked_sub(data.len() as u64)
                .ok_or("the archive holds more than 1 MiB")?;
            let target = unpacked.0.join(&name);
            let parent = target.parent().ok_or("a file without a folder")?;
            fs::create_dir_all(parent)
                .and_then(|()| fs::write(&target, data))
                .map_err(|e| format!("{name}: {e}"))?;
        }
        Ok(unpacked)
    }
}

/// An add-on given as a folder or as an archive.
#[derive(Debug)]
pub enum Source {
    Folder(PathBuf),
    Archive(Unpacked),
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, String> {
        if !path.is_file() {
            return Ok(Self::Folder(path.to_owned()));
        }
        let fail = |e: std::io::Error| format!("{}: {e}", path.display());
        let mut bytes = Vec::new();
        fs::File::open(path)
            .map_err(fail)?
            // Stored files and their names fit in twice the limit.
            .take(2 * MAX_UPLOAD as u64)
            .read_to_end(&mut bytes)
            .map_err(fail)?;
        Unpacked::new(&bytes)
            .map(Self::Archive)
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn dir(&self) -> &Path {
        match self {
            Self::Folder(dir) => dir,
            Self::Archive(unpacked) => &unpacked.0,
        }
    }
}

/// Write the archive next to its final name first, so that a full disk
/// leaves an earlier archive alone.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    fs::write(&part, bytes).map_err(fail)?;
    fs::rename(&part, path).map_err(|e| {
        let _ = fs::remove_file(&part);
        fail(e)
    })
}
