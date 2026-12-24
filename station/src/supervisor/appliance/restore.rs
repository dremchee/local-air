//! A manual return is a hard link to this session's ticket. A normal stop,
//! failure, CLI rescue or watchdog creating return.request cannot opt in.
use super::{fs, io, sha256, Path};
use std::os::unix::fs::MetadataExt;

const STOCK: &str = "c38d532b44f02922aa850c247f0ddd227265c7873a35a20e9ac71ac21b9627e6";
const TICKET: &str = "restore-stock.v1";
const SETTINGS: &[&str] = &[
    device_paths::RESET_MARKER,
    device_paths::RESTORE_MARKER,
    "display.json",
    "wifi.json",
    "mqtt.json",
    "time.json",
    "weather.json",
    "web-login.v1",
];
const HISTORY: &[&str] = &[
    "history.sqlite3",
    "history.sqlite3-journal",
    "history.sqlite3-wal",
    "history.sqlite3-shm",
    "history.sqlite3.damaged",
    "history.sqlite3.new",
    "history.sqlite3.new-journal",
];

pub(super) fn prepare(dir: &Path) -> io::Result<()> {
    fs::File::create_new(dir.join(TICKET)).map(drop)
}

fn requested(dir: &Path) -> bool {
    let (Ok(ticket), Ok(request)) = (
        fs::symlink_metadata(dir.join(TICKET)),
        fs::symlink_metadata(dir.join("return.request")),
    ) else {
        return false;
    };
    ticket.is_file()
        && request.is_file()
        && ticket.nlink() == 2
        && ticket.dev() == request.dev()
        && ticket.ino() == request.ino()
}

fn files(dir: &Path, names: &[&str]) -> io::Result<Vec<std::path::PathBuf>> {
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err(io::Error::other("unexpected profile directory"));
    }
    let mut paths = Vec::new();
    for name in names {
        let path = dir.join(name);
        match fs::symlink_metadata(&path) {
            Ok(m) if m.is_file() && m.nlink() == 1 => paths.push(path),
            Ok(_) => return Err(io::Error::other("unexpected profile file")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(paths)
}

fn clear(root: &Path, config: &Path, data: &Path) -> io::Result<()> {
    // Preflight every path before deleting any file. Never follow a symlink
    // or recurse into a directory, including the shared OEM Wi-Fi store.
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(io::Error::other("unexpected installation directory"));
    }
    let mut paths = files(config, SETTINGS)?;
    paths.extend(files(data, HISTORY)?);
    let ota = root.join("ota");
    if ota.try_exists()? {
        paths.extend(files(&ota, &["online"])?);
    }
    for path in paths {
        fs::remove_file(path)?;
    }
    for dir in [config, data, &ota] {
        if dir.try_exists()? {
            fs::File::open(dir)?.sync_all()?;
        }
    }
    Ok(())
}

pub(super) fn finish(dir: &Path) -> io::Result<()> {
    if !requested(dir) {
        return Ok(());
    }
    let start = Path::new("/data/etc/init.d/start.sh");
    if !fs::symlink_metadata(start)?.is_file() || sha256::hex(fs::File::open(start)?)? != STOCK {
        return Err(io::Error::other("unverified OEM startup"));
    }
    clear(
        Path::new(device_paths::ROOT),
        Path::new(device_paths::CONFIG),
        Path::new(device_paths::DATA),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::shutdown::fixture;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_a_manual_return_clears_the_local_profile() {
        fixture("manual-return", |_, dir| {
            prepare(dir).unwrap();
            let marker = dir.join("return.request");
            let ticket = dir.join(TICKET);
            assert!(!requested(dir));
            fs::write(&marker, []).unwrap();
            assert!(!requested(dir));
            fs::remove_file(&marker).unwrap();
            symlink(&ticket, &marker).unwrap();
            assert!(!requested(dir));
            fs::remove_file(&marker).unwrap();
            fs::hard_link(&ticket, &marker).unwrap();
            assert!(requested(dir));

            let root = dir.join("local");
            fs::create_dir(&root).unwrap();
            fs::create_dir(root.join("ota")).unwrap();
            for name in SETTINGS
                .iter()
                .chain(HISTORY)
                .chain(["ota/online", "ota/public.key", "other"].iter())
            {
                fs::write(root.join(name), "profile").unwrap();
            }
            let oem = dir.join("wpa_supplicant.conf");
            fs::write(&oem, "stock").unwrap();
            let history = root.join("history.sqlite3");
            fs::remove_file(&history).unwrap();
            symlink(&oem, &history).unwrap();
            assert!(clear(&root, &root, &root).is_err());
            assert!(root.join("display.json").exists());
            fs::remove_file(&history).unwrap();
            fs::write(&history, "measurements").unwrap();
            clear(&root, &root, &root).unwrap();
            for name in SETTINGS.iter().chain(HISTORY).chain(["ota/online"].iter()) {
                assert!(!root.join(name).exists());
            }
            assert!(root.join("ota/public.key").exists() && root.join("other").exists());
            assert_eq!(fs::read_to_string(oem).unwrap(), "stock");
        });
    }
}
