//! Read-only integrity check for the appliance launch bundle.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

const fn files(names: device_paths::Programs) -> [(&'static str, u64); 4] {
    [
        ("original", 64 * 1024),
        (names.service, 16 * 1024 * 1024),
        (names.display, 16 * 1024 * 1024),
        ("appliance-guard.sh", 64 * 1024),
    ]
}
const MANIFEST_LIMIT: u64 = 512;
const LAUNCHER_LIMIT: u64 = 64 * 1024;
const CHECK_TIME: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Unavailable,
    Idle,
    Checking,
    Passed,
    Failed,
}

#[derive(Clone)]
struct Bundle {
    root: PathBuf,
    trial_exe: Option<PathBuf>,
}

// Keep full digests for comparison. Only fixed-length hex prefixes reach the UI.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Build {
    station: [u8; 64],
    panel: [u8; 64],
}

impl Build {
    fn ids(&self) -> (&str, &str) {
        fn short(hash: &[u8; 64]) -> &str {
            std::str::from_utf8(&hash[..8]).expect("hex digest")
        }
        (short(&self.station), short(&self.panel))
    }
}

struct Pending {
    result: Receiver<Option<Build>>,
    deadline: Instant,
}

#[derive(Default)]
pub struct Checker {
    bundle: Option<Bundle>,
    launch: Option<Build>,
    state: State,
    pending: Option<Pending>,
}

impl Checker {
    #[cfg(target_os = "linux")]
    pub fn device() -> Self {
        // Station launch validation already checks this flag against /proc/self/exe.
        Self::new(Bundle {
            root: PathBuf::from(device_paths::BIN),
            trial_exe: std::env::var_os("LOCAL_AIR_PANEL_SHA256")
                .map(|_| PathBuf::from("/proc/self/exe")),
        })
    }

    /// Read a local copy for the host preview. Never execute the supplied files.
    #[cfg(not(target_arch = "arm"))]
    pub fn preview(root: &Path) -> Self {
        Self::new(Bundle {
            root: root.into(),
            trial_exe: None,
        })
    }

    fn new(bundle: Bundle) -> Self {
        Self {
            launch: bundle.read_manifest().ok().map(|m| m.build),
            bundle: Some(bundle),
            state: State::Idle,
            pending: None,
        }
    }

    /// The launcher's declared air-service and active air-display builds.
    /// This does not imply the on-demand file check has passed.
    pub fn ids(&self) -> Option<(&str, &str)> {
        self.launch.as_ref().map(Build::ids)
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn trial(&self) -> bool {
        self.bundle
            .as_ref()
            .is_some_and(|bundle| bundle.trial_exe.is_some())
    }

    pub fn start(&mut self) {
        if self.state == State::Checking {
            return;
        }
        self.poll();
        if self.pending.is_some() {
            return;
        }
        let Some(bundle) = self.bundle.clone() else {
            return;
        };
        let (sender, result) = mpsc::sync_channel(1);
        let deadline = Instant::now() + CHECK_TIME;
        self.state = match thread::Builder::new()
            .name("appliance-check".to_owned())
            .stack_size(128 * 1024)
            .spawn(move || {
                let verified = bundle
                    .verify(deadline)
                    .ok()
                    .filter(|_| Instant::now() < deadline);
                let _ = sender.send(verified);
            }) {
            Ok(_) => {
                self.pending = Some(Pending { result, deadline });
                State::Checking
            }
            Err(_) => State::Failed,
        };
    }

    pub fn poll(&mut self) -> bool {
        let Some(pending) = &self.pending else {
            return false;
        };
        let verified = match pending.result.try_recv() {
            Ok(verified) => {
                self.pending = None;
                verified
            }
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                None
            }
            Err(TryRecvError::Empty) if Instant::now() < pending.deadline => return false,
            // A stalled filesystem call must not stall the UI or start more workers.
            Err(TryRecvError::Empty) => None,
        };
        if self.state != State::Checking {
            return false;
        }
        // A temporary read error at startup can recover. Once known, never
        // relabel a running process if the files are replaced underneath it.
        self.state = match verified {
            Some(build) if self.launch.is_none_or(|launch| launch == build) => {
                self.launch = Some(build);
                State::Passed
            }
            _ => State::Failed,
        };
        true
    }
}

struct Manifest {
    bytes: Vec<u8>,
    hashes: [[u8; 64]; 4],
    programs: device_paths::Programs,
    build: Build,
}

impl Bundle {
    fn read_manifest(&self) -> io::Result<Manifest> {
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(invalid());
        }
        let bytes = read_small(&self.root.join("manifest"), MANIFEST_LIMIT)?;
        let mut lines = bytes
            .strip_suffix(b"\n")
            .ok_or_else(invalid)?
            .split(|&b| b == b'\n');
        // An offline preview may inspect an archive from an earlier USB installation.
        let programs = if self.root == Path::new(device_paths::BIN) {
            device_paths::Programs::running()
        } else if bytes
            .split(|&b| b == b'\n')
            .nth(1)
            .is_some_and(|s| s.ends_with(b"  local-air"))
        {
            device_paths::Programs::V025
        } else {
            device_paths::Programs::CURRENT
        };
        let mut hashes = [[0; 64]; 4];
        for ((name, _), hash) in files(programs).into_iter().zip(&mut hashes) {
            let hex = lines
                .next()
                .and_then(|line| manifest_hash(line, name))
                .ok_or_else(invalid)?;
            hash.copy_from_slice(hex);
        }
        if lines.next().is_some() {
            return Err(invalid());
        }
        let mut build = Build {
            station: hashes[1],
            panel: hashes[2],
        };
        if let Some(proc_exe) = &self.trial_exe {
            let target = fs::read_link(proc_exe)?;
            let slot = target.parent().ok_or_else(invalid)?;
            if slot.parent() != Some(self.root.join("panels").as_path())
                || target.file_name().and_then(|name| name.to_str()) != Some(programs.display)
            {
                return Err(invalid());
            }
            let name = slot
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(invalid)?;
            build
                .panel
                .copy_from_slice(hex_digest(name.as_bytes()).ok_or_else(invalid)?);
        }
        Ok(Manifest {
            bytes,
            programs,
            hashes,
            build,
        })
    }

    fn verify(&self, deadline: Instant) -> io::Result<Build> {
        let manifest = self.read_manifest()?;
        let launcher = read_small(&self.root.join("launcher"), LAUNCHER_LIMIT)?;
        if launcher_hash(&launcher)
            != Some(sha256(Input::Manifest(&manifest.bytes), deadline)?.as_slice())
        {
            return Err(invalid());
        }
        for ((name, limit), hash) in files(manifest.programs).into_iter().zip(manifest.hashes) {
            let file = regular_file(&self.root.join(name), limit, false)?;
            if hash != sha256(Input::File(file), deadline)? {
                return Err(invalid());
            }
        }
        if let Some(proc_exe) = &self.trial_exe {
            // Open the process's executable inode, even if its pathname was replaced.
            let file = regular_file(proc_exe, files(manifest.programs)[2].1, true)?;
            if sha256(Input::File(file), deadline)? != manifest.build.panel {
                return Err(invalid());
            }
        }
        Ok(manifest.build)
    }
}

fn invalid() -> io::Error {
    io::Error::other("appliance integrity check failed")
}

fn regular_file(path: &Path, limit: u64, proc_exe: bool) -> io::Result<File> {
    let before = if proc_exe {
        fs::metadata(path)?
    } else {
        fs::symlink_metadata(path)?
    };
    if !before.is_file() || before.len() > limit {
        return Err(invalid());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;

        let mut flags = libc::O_NONBLOCK;
        if !proc_exe {
            flags |= libc::O_NOFOLLOW;
        }
        options.custom_flags(flags);
    }
    let file = options.open(path)?;
    let actual = file.metadata()?;
    if !actual.is_file() || actual.len() > limit {
        return Err(invalid());
    }
    Ok(file)
}

fn read_small(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    regular_file(path, limit, false)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid());
    }
    Ok(bytes)
}

fn hex_digest(bytes: &[u8]) -> Option<&[u8]> {
    (bytes.len() == 64 && bytes.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .then_some(bytes)
}

fn launcher_hash(launcher: &[u8]) -> Option<&[u8]> {
    // The original launcher checked inline. The PM2.5 launcher uses bundle_ok().
    // Accept exactly one check across both formats.
    let mut matches = launcher.split(|&b| b == b'\n').filter_map(|line| {
        line.strip_prefix(b"        test \"$(checksum \"$root/manifest\")\" = ")
            .or_else(|| {
                line.strip_prefix(b"    if restore && test \"$(checksum \"$root/manifest\")\" = ")
            })
    });
    let hash = hex_digest(matches.next()?.strip_suffix(b" &&")?)?;
    matches.next().is_none().then_some(hash)
}

fn manifest_hash<'a>(line: &'a [u8], name: &str) -> Option<&'a [u8]> {
    hex_digest(line.strip_suffix(name.as_bytes())?.strip_suffix(b"  ")?)
}

enum Input<'a> {
    Manifest(&'a [u8]),
    File(File),
}

fn sha256(input: Input<'_>, deadline: Instant) -> io::Result<[u8; 64]> {
    if Instant::now() >= deadline {
        return Err(io::Error::from(io::ErrorKind::TimedOut));
    }
    let (stdin, manifest) = match input {
        Input::Manifest(bytes) => (Stdio::piped(), Some(bytes)),
        Input::File(file) => (Stdio::from(file), None),
    };
    let mut child = Command::new("sha256sum")
        .env_clear()
        .env("PATH", "/sbin:/bin:/usr/sbin:/usr/bin")
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let result = (|| {
        if let Some(bytes) = manifest {
            // The entire manifest fits in one pipe write. Close stdin before waiting.
            child.stdin.take().ok_or_else(invalid)?.write_all(bytes)?;
        }
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
            thread::sleep(remaining.min(Duration::from_millis(10)));
        };
        if !status.success() {
            return Err(invalid());
        }
        // sha256sum on stdin prints a 64-digit hash followed by "  -\n".
        let mut output = Vec::new();
        child
            .stdout
            .take()
            .ok_or_else(invalid)?
            .take(69)
            .read_to_end(&mut output)?;
        hex_digest(output.strip_suffix(b"  -\n").ok_or_else(invalid)?)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(invalid)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

#[cfg(test)]
mod tests;
