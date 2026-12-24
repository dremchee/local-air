//! Serialize maintenance operations across the panel and web server. The boot dispatcher alone may move
//! the running bundle. Uploads create only a verified, inactive directory.
use super::{
    diagnostics,
    package::{self, invalid, sha, Image, Release},
};
use crate::hex;
use ring::digest;
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) const CONTROL: &str = "/tmp/air-appliance/ota";
const RESERVE_KIB: u64 = 12544;

/// A non-blocking reservation shared by HTTP and LCD operations.
pub(crate) struct Slot<'a>(&'a AtomicBool);
impl<'a> Slot<'a> {
    pub(crate) fn claim(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(flag))
    }
}
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Where the installed pair and the next one stand. The names are part of the
/// web API. The boot manager alone moves an update past `Pending`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Stage {
    /// No update was ever tried.
    Idle,
    /// A verified pair waits for the owner's confirmation.
    Ready,
    /// Confirmed. The next boot tries it.
    Pending,
    /// The running session tries the new pair.
    Trial,
    Installed,
    Rollback,
}

/// One maintenance operation at a time: web uploads, installs, backups and
/// the online channel all share it, even across a Wi-Fi address change.
pub(crate) static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Fetched {
    Available(Release),
    /// The published release is not newer than the installed one.
    Current(u32),
    /// The same or a newer release already waits for confirmation.
    Staged(u32),
    Downloaded(u32),
}

pub(crate) struct Store {
    programs: device_paths::Programs,
    dir: PathBuf,
    base: PathBuf,
    key: [u8; 32],
}

fn small(file: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let m = fs::symlink_metadata(file)?;
    if !m.is_file() || m.len() > limit {
        return Err(invalid());
    }
    fs::read(file)
}
fn text(file: &Path) -> io::Result<String> {
    String::from_utf8(small(file, 65536)?).map_err(|_| invalid())
}
fn create(path: &Path, mode: u32) -> io::Result<File> {
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(mode)
        .open(path)
}
fn write(path: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    let mut f = create(path, mode)?;
    f.write_all(data)?;
    f.sync_all()
}
fn publish(dir: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    let tmp = dir.join(format!(".{name}.new"));
    if tmp.try_exists()? {
        fs::remove_file(&tmp)?;
    }
    write(&tmp, data, 0o600)?;
    fs::rename(tmp, dir.join(name))?;
    File::open(dir)?.sync_all()
}
fn image(input: &mut impl Read, output: &mut impl Write, spec: &Image) -> io::Result<()> {
    let mut remaining = spec.bytes;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buf = [0; 16384];
    while remaining > 0 {
        let n = remaining.min(buf.len());
        input.read_exact(&mut buf[..n])?;
        if remaining == spec.bytes
            && (!buf.starts_with(b"\x7fELF\x01\x01") || buf[18..20] != [40, 0])
        {
            return Err(invalid());
        }
        output.write_all(&buf[..n])?;
        hash.update(&buf[..n]);
        remaining -= n;
    }
    if hex(hash.finish().as_ref()) != spec.sha256 {
        return Err(invalid());
    }
    Ok(())
}

const START: &str = "/data/etc/init.d/start.sh";

/// Whether the update manager in `ota` starts the CGS1. After a rollback and
/// a new USB installation the launcher does, and its state in `ota` is stale.
fn dispatched(ota: &Path, start: &Path) -> io::Result<bool> {
    let dispatcher = match fs::symlink_metadata(ota.join("dispatcher")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        other => other?,
    };
    let start = fs::symlink_metadata(start)?;
    Ok(dispatcher.is_file() && (dispatcher.dev(), dispatcher.ino()) == (start.dev(), start.ino()))
}

pub(super) fn dispatcher_installed() -> bool {
    let ota = Path::new(device_paths::ROOT).join("ota");
    ota.join("public.key").is_file() && dispatched(&ota, Path::new(START)).unwrap_or(false)
}

/// An update is scheduled or on trial. The markers count even before the boot
/// supervisor grants OTA access.
fn pending(ota: &Path, start: &Path) -> io::Result<bool> {
    if !dispatched(ota, start)? {
        return Ok(false);
    }
    Ok(ota.join("install").try_exists()? || ota.join("trial").try_exists()?)
}

/// Whether to refuse a backup or a restore. Errors reading the journal must
/// also refuse it, and so does a panel tried on top of an installed pair.
pub(crate) fn updating(config: &Path) -> bool {
    config == Path::new(device_paths::CONFIG)
        && (pending(&Path::new(device_paths::ROOT).join("ota"), Path::new(START)).unwrap_or(true)
            || (std::env::var_os("LOCAL_AIR_PANEL_SHA256").is_some() && dispatcher_installed()))
}

/// Remove what an upload or a USB update cut off by a power loss left. Both
/// would block the next update from a browser. Call it at the start of the
/// panel: neither can run before the supervisor reports the session ready.
pub(super) fn reclaim_interrupted() {
    if Path::new("/tmp/air-appliance/ready").exists() || !dispatcher_installed() {
        return;
    }
    let Some(_slot) = Slot::claim(&BUSY) else {
        return;
    };
    if let Err(e) = drop_partial(&Path::new(device_paths::ROOT).join("ota")) {
        air_journal::report!("interrupted update not removed: {e}");
    }
}

fn drop_partial(ota: &Path) -> io::Result<()> {
    for name in ["incoming", ".usb-next"] {
        let dir = ota.join(name);
        if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            fs::remove_dir_all(dir)?;
            air_journal::report!("removed the interrupted update in {name}");
        }
    }
    Ok(())
}

pub(crate) fn status(dir: &Path) -> Value {
    Store::open(dir)
        .and_then(|store| store.status())
        .unwrap_or_else(
            |_| json!({"enabled":false,"state":"disabled","version":"","notes":"","sequence":0}),
        )
}

fn update_launcher(launcher: &str, active: &str, candidate: &str) -> io::Result<String> {
    const PREFIX: &str = r#"test "$(checksum "$root/manifest")" = "#;
    let check = format!("{PREFIX}{active} &&");
    if active == candidate
        || launcher.matches(PREFIX).count() != 1
        || !launcher.lines().any(|line| line.trim() == check)
    {
        return Err(invalid());
    }
    let replacement = format!("{PREFIX}{candidate} &&");
    Ok(launcher.replacen(&check, &replacement, 1))
}

impl Store {
    pub(crate) fn open(config: &Path) -> io::Result<Self> {
        if config != Path::new(device_paths::CONFIG)
            || (!Path::new(CONTROL).is_file()
                && !Path::new(device_paths::ROOT).join("ota/trial").is_file())
            || std::env::var_os("LOCAL_AIR_PANEL_SHA256").is_some()
        {
            return Err(invalid());
        }
        let dir = Path::new(device_paths::ROOT).join("ota");
        let meta = fs::symlink_metadata(&dir)?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o077 != 0 {
            return Err(invalid());
        }
        let key = small(&dir.join("public.key"), 32)?
            .try_into()
            .map_err(|_| invalid())?;
        Ok(Self {
            dir,
            base: device_paths::BIN.into(),
            programs: device_paths::Programs::running(),
            key,
        })
    }
    /// The owner's switch for the daily online check. Off when absent.
    pub(crate) fn online(&self) -> bool {
        fs::symlink_metadata(self.dir.join("online")).is_ok_and(|m| m.is_file())
    }
    pub(crate) fn set_online(&self, enabled: bool) -> io::Result<()> {
        let path = self.dir.join("online");
        match (enabled, self.online()) {
            (true, false) => publish(&self.dir, "online", b""),
            (false, true) => {
                fs::remove_file(path)?;
                File::open(&self.dir)?.sync_all()
            }
            _ => Ok(()),
        }
    }
    fn last(&self) -> io::Result<(Stage, u32)> {
        let file = self.dir.join("result");
        if !file.try_exists()? {
            return Ok((Stage::Idle, 0));
        }
        let data = text(&file)?;
        let (state, number) = data.trim_end().split_once(' ').ok_or_else(invalid)?;
        let state = match state {
            "installed" => Stage::Installed,
            "rolled_back" => Stage::Rollback,
            _ => return Err(invalid()),
        };
        let sequence: u32 = number.parse().map_err(|_| invalid())?;
        if sequence == 0 || number != sequence.to_string() {
            return Err(invalid());
        }
        Ok((state, sequence))
    }
    fn available(&self) -> io::Result<u32> {
        for marker in ["install", "trial"] {
            if self.dir.join(marker).try_exists()? {
                return Err(io::ErrorKind::WouldBlock.into());
            }
        }
        Ok(self.last()?.1)
    }
    fn signed(&self) -> io::Result<Release> {
        let raw = small(&self.dir.join("signed"), (package::HEADER + 76) as u64)?;
        let (release, header) = package::read(&mut raw.as_slice(), &self.key)?;
        if raw != header {
            return Err(invalid());
        }
        Ok(release)
    }
    pub(crate) fn snapshot(&self) -> io::Result<(Stage, u32, Option<Release>)> {
        let (mut state, mut sequence) = self.last()?;
        let release = self.signed().ok();
        if let Some(r) = &release {
            if r.sequence > sequence && self.dir.join("ready").is_dir() {
                state = Stage::Ready;
                sequence = r.sequence;
            }
        }
        for (name, phase) in [("install", Stage::Pending), ("trial", Stage::Trial)] {
            let path = self.dir.join(name);
            if path.try_exists()? {
                state = phase;
                sequence = text(&path)?.trim().parse().map_err(|_| invalid())?;
            }
        }
        let current = release.filter(|r| r.sequence == sequence && state != Stage::Rollback);
        Ok((state, sequence, current))
    }
    pub(crate) fn status(&self) -> io::Result<Value> {
        let (state, sequence, current) = self.snapshot()?;
        Ok(
            json!({"enabled":true,"state":state,"sequence":sequence,"version":current.as_ref().map_or("", |r|&r.version),"notes":current.as_ref().map_or("", |r|&r.notes)}),
        )
    }
    // Build expected auxiliary files from the pinned installation, never from the upload.
    fn auxiliary(&self, release: &Release, dir: &Path, verify: bool) -> io::Result<String> {
        let old = text(&self.base.join("manifest"))?;
        let active = sha(old.as_bytes());
        if text(&self.dir.join("active"))?.trim() != active {
            return Err(invalid());
        }
        let original = small(&self.base.join("original"), 65536)?;
        let guard = small(&self.base.join("appliance-guard.sh"), 65536)?;
        let start = format!("{}  original\n", sha(&original));
        let end = format!("{}  appliance-guard.sh\n", sha(&guard));
        if !old.starts_with(&start) || !old.ends_with(&end) {
            return Err(invalid());
        }
        let manifest = format!(
            "{start}{}  {}\n{}  {}\n{end}",
            release.station.sha256,
            self.programs.service,
            release.panel.sha256,
            self.programs.display
        );
        let candidate = sha(manifest.as_bytes());
        let launcher = text(&self.base.join("launcher"))?;
        // USB launchers also embed a checksummed first-boot installer. Its
        // copies of the original digest must stay byte-for-byte unchanged.
        let launcher = update_launcher(&launcher, &active, &candidate)?;
        for (name, bytes, mode) in [
            ("original", original.as_slice(), 0o700),
            ("appliance-guard.sh", guard.as_slice(), 0o600),
            ("launcher", launcher.as_bytes(), 0o700),
            ("manifest", manifest.as_bytes(), 0o600),
            ("keep", &[], 0o600),
        ] {
            let path = dir.join(name);
            if verify {
                if small(&path, 65536)? != bytes {
                    return Err(invalid());
                }
            } else {
                write(&path, bytes, mode)?;
            }
        }
        Ok(candidate)
    }
    pub(crate) fn upload(&self, input: &mut impl Read, len: usize) -> io::Result<Value> {
        let last = self.available()?;
        let (release, header) = package::read(input, &self.key)?;
        if release.sequence <= last
            || header.len() + release.station.bytes + release.panel.bytes != len
        {
            return Err(invalid());
        }
        self.receive(&release, &header, input, len)
    }
    /// A check stops at the signed header. Only an explicit download of
    /// that exact release may write to the inactive slot.
    pub(crate) fn fetch(
        &self,
        input: &mut impl Read,
        expected: Option<&Release>,
    ) -> io::Result<Fetched> {
        let last = self.available()?;
        let (release, header) = package::read(input, &self.key)?;
        if expected.is_some_and(|shown| shown != &release) {
            return Err(invalid());
        }
        if release.sequence <= last {
            return Ok(Fetched::Current(release.sequence));
        }
        if self.dir.join("ready").is_dir()
            && self.signed().is_ok_and(|r| r.sequence >= release.sequence)
        {
            return Ok(Fetched::Staged(release.sequence));
        }
        // USB installs have no OTA sequence yet. The latest signed release
        // can already be the active pair, in which case there is nothing to stage.
        let manifest = text(&self.base.join("manifest"))?;
        if sha(manifest.as_bytes()) != text(&self.dir.join("active"))?.trim() {
            return Err(invalid());
        }
        let same = |hash: &str, name: &str| {
            let expected = format!("{hash}  {name}");
            manifest.lines().any(|line| line == expected)
        };
        if same(&release.station.sha256, self.programs.service)
            && same(&release.panel.sha256, self.programs.display)
        {
            return Ok(Fetched::Current(release.sequence));
        }
        if expected.is_none() {
            return Ok(Fetched::Available(release));
        }
        let len = header.len() + release.station.bytes + release.panel.bytes;
        self.receive(&release, &header, input, len)?;
        Ok(Fetched::Downloaded(release.sequence))
    }
    fn receive(
        &self,
        release: &Release,
        header: &[u8],
        input: &mut impl Read,
        len: usize,
    ) -> io::Result<Value> {
        let staging = self.dir.join("incoming");
        let ready = self.dir.join("ready");
        // An upload cut off by a power loss leaves its files here. They must go
        // before the free space is counted, or they could block every retry.
        if staging.try_exists()? {
            fs::remove_dir_all(&staging)?;
        }
        let (free, inodes) = diagnostics::space(&self.dir).ok_or_else(invalid)?;
        if free < RESERVE_KIB + 256 + (len as u64).div_ceil(1024) || inodes < 24 {
            return Err(io::ErrorKind::StorageFull.into());
        }
        fs::DirBuilder::new().mode(0o700).create(&staging)?;
        let result = (|| {
            self.auxiliary(release, &staging, false)?;
            for (name, spec) in [
                (self.programs.service, &release.station),
                (self.programs.display, &release.panel),
            ] {
                let mut out = create(&staging.join(name), 0o700)?;
                image(input, &mut out, spec)?;
                out.sync_all()?;
            }
            if input.read(&mut [0])? != 0 {
                return Err(invalid());
            }
            File::open(&staging)?.sync_all()?;
            self.available()?;
            if ready.try_exists()? {
                fs::remove_dir_all(&ready)?;
            }
            publish(&self.dir, "signed", header)?;
            fs::rename(&staging, &ready)?;
            File::open(&self.dir)?.sync_all()?;
            self.status()
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&staging);
        }
        result
    }
    pub(crate) fn review(&self, sequence: u32) -> io::Result<Release> {
        let release = self.signed()?;
        if sequence != release.sequence
            || sequence <= self.available()?
            || !self.dir.join("ready").is_dir()
        {
            return Err(invalid());
        }
        Ok(release)
    }
    pub(crate) fn install(&self, expected: &Release, allowed: impl Fn() -> bool) -> io::Result<()> {
        let release = self.review(expected.sequence)?;
        let ready = self.dir.join("ready");
        if &release != expected || !fs::symlink_metadata(&ready)?.is_dir() {
            return Err(invalid());
        }
        let candidate = self.auxiliary(&release, &ready, true)?;
        for (name, spec) in [
            (self.programs.service, &release.station),
            (self.programs.display, &release.panel),
        ] {
            let path = ready.join(name);
            let meta = fs::symlink_metadata(&path)?;
            if !meta.is_file() || meta.len() != spec.bytes as u64 {
                return Err(invalid());
            }
            image(&mut File::open(path)?, &mut io::sink(), spec)?;
        }
        publish(&self.dir, "candidate", format!("{candidate}\n").as_bytes())?;
        if !allowed()
            || !diagnostics::space(&self.dir)
                .is_some_and(|(free, n)| free >= RESERVE_KIB && n >= 12)
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        publish(
            &self.dir,
            "install",
            format!("{}\n", release.sequence).as_bytes(),
        )
    }
}
#[cfg(test)]
mod tests;
