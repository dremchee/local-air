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

const FILES: [(&str, u64); 4] = [
    ("original", 64 * 1024),
    ("local-air", 16 * 1024 * 1024),
    ("air-display", 16 * 1024 * 1024),
    ("appliance-guard.sh", 64 * 1024),
];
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

    /// The launcher's declared local-air and active air-display builds.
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
    hashes: [[u8; 64]; FILES.len()],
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
        let mut hashes = [[0; 64]; FILES.len()];
        for ((name, _), hash) in FILES.into_iter().zip(&mut hashes) {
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
                || target.file_name().and_then(|name| name.to_str()) != Some("air-display")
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
        for ((name, limit), hash) in FILES.into_iter().zip(manifest.hashes) {
            let file = regular_file(&self.root.join(name), limit, false)?;
            if hash != sha256(Input::File(file), deadline)? {
                return Err(invalid());
            }
        }
        if let Some(proc_exe) = &self.trial_exe {
            // Open the process's executable inode, even if its pathname was replaced.
            let file = regular_file(proc_exe, FILES[2].1, true)?;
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
mod tests {
    use super::*;
    use std::{
        os::unix::fs::symlink,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const MANIFEST_HASH: &str = "582b23317732634a79d33d394b705195f3585fc069a9ffd0ac579c956fea6f9d";

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "air-bundle-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            let fixture = Self(dir);
            let mut manifest = String::new();
            for (name, _) in FILES {
                fs::write(fixture.0.join(name), b"abc").unwrap();
                manifest.push_str(&format!("{ABC}  {name}\n"));
            }
            fs::write(fixture.0.join("manifest"), manifest).unwrap();
            fixture.launcher(MANIFEST_HASH);
            fixture
        }

        fn launcher(&self, digest: &str) {
            let launcher = include_str!("../../../station/scripts/appliance/appliance-start.sh.in")
                .replace("@MANIFEST@", digest);
            fs::write(self.0.join("launcher"), launcher).unwrap();
        }

        fn bundle(&self) -> Bundle {
            Bundle {
                root: self.0.clone(),
                trial_exe: None,
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn finish(checker: &mut Checker) -> State {
        checker.start();
        assert_eq!(checker.state(), State::Checking);
        let deadline = Instant::now() + CHECK_TIME + Duration::from_secs(1);
        while !checker.poll() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        assert!(!checker.poll());
        checker.state()
    }

    #[test]
    fn unavailable_checker_never_starts() {
        let mut checker = Checker::default();
        checker.start();
        assert_eq!(checker.state(), State::Unavailable);
        assert!(!checker.trial());
        assert!(!checker.poll());
    }

    #[test]
    fn launcher_accepts_legacy_check_but_rejects_mixed_checks() {
        let legacy =
            format!("    if restore && test \"$(checksum \"$root/manifest\")\" = {ABC} &&\n");
        assert_eq!(launcher_hash(legacy.as_bytes()), Some(ABC.as_bytes()));
        let current = include_str!("../../../station/scripts/appliance/appliance-start.sh.in")
            .replace("@MANIFEST@", MANIFEST_HASH);
        assert_eq!(
            launcher_hash(current.as_bytes()),
            Some(MANIFEST_HASH.as_bytes())
        );
        assert_eq!(launcher_hash((legacy + &current).as_bytes()), None);
    }

    #[test]
    fn verifies_and_rechecks_fixed_files_and_launcher_hash() {
        let fixture = Fixture::new();
        let mut checker = Checker::new(fixture.bundle());
        assert_eq!(checker.state(), State::Idle);
        assert_eq!(finish(&mut checker), State::Passed);
        fs::write(fixture.0.join("local-air"), b"changed").unwrap();
        assert_eq!(finish(&mut checker), State::Failed);
        fs::write(fixture.0.join("local-air"), b"abc").unwrap();
        fixture.launcher(ABC);
        assert_eq!(finish(&mut checker), State::Failed);
    }

    #[test]
    fn rejects_manifest_entries_outside_the_fixed_list_even_with_matching_launcher() {
        let fixture = Fixture::new();
        let manifest = FILES
            .iter()
            .map(|(name, _)| format!("{ABC}  {name}\n"))
            .collect::<String>();
        for bad in [
            format!("{manifest}{ABC}  other\n"),
            manifest.replace("  original\n", "  ../original\n"),
            manifest.replace("  original\n", "  local-air\n"),
        ] {
            let deadline = Instant::now() + CHECK_TIME;
            let hash = sha256(Input::Manifest(bad.as_bytes()), deadline).unwrap();
            fixture.launcher(std::str::from_utf8(&hash).unwrap());
            fs::write(fixture.0.join("manifest"), bad).unwrap();
            assert!(fixture.bundle().verify(deadline).is_err());
        }
    }

    #[test]
    fn version_ids_require_a_complete_manifest_and_can_recover_on_recheck() {
        let fixture = Fixture::new();
        let file = fixture.0.join("manifest");
        let valid = fs::read(&file).unwrap();
        fs::write(&file, &valid[..valid.len() - 1]).unwrap();
        let mut checker = Checker::new(fixture.bundle());
        assert_eq!(checker.ids(), None);
        assert_eq!(finish(&mut checker), State::Failed);
        fs::write(&file, valid).unwrap();
        assert_eq!(finish(&mut checker), State::Passed);
        assert_eq!(checker.ids(), Some(("ba7816bf", "ba7816bf")));
    }

    #[test]
    fn replacing_an_intact_pair_does_not_relabel_a_running_station() {
        let fixture = Fixture::new();
        let mut running = Checker::new(fixture.bundle());
        let file = fixture.0.join("manifest");
        let mut manifest = fs::read_to_string(&file).unwrap();
        let digest = |bytes| {
            String::from_utf8(
                sha256(Input::Manifest(bytes), Instant::now() + CHECK_TIME)
                    .unwrap()
                    .to_vec(),
            )
            .unwrap()
        };
        for (name, data) in [("local-air", "new station"), ("air-display", "new panel")] {
            fs::write(fixture.0.join(name), data).unwrap();
            manifest = manifest.replace(
                &format!("{ABC}  {name}"),
                &format!("{}  {name}", digest(data.as_bytes())),
            );
        }
        fs::write(file, &manifest).unwrap();
        fixture.launcher(&digest(manifest.as_bytes()));
        assert_eq!(finish(&mut running), State::Failed);
        assert_eq!(running.ids(), Some(("ba7816bf", "ba7816bf")));
        let mut restarted = Checker::new(fixture.bundle());
        assert_eq!(finish(&mut restarted), State::Passed);
        let station = digest(b"new station");
        let panel = digest(b"new panel");
        assert_eq!(restarted.ids(), Some((&station[..8], &panel[..8])));
    }

    #[test]
    fn checks_trial_executable_in_addition_to_base_display() {
        let fixture = Fixture::new();
        let trial = sha256(Input::Manifest(b"trial"), Instant::now() + CHECK_TIME).unwrap();
        let id = std::str::from_utf8(&trial).unwrap();
        let slot = fixture.0.join("panels").join(id);
        fs::create_dir_all(&slot).unwrap();
        let exe = slot.join("air-display");
        fs::write(&exe, b"trial").unwrap();
        let proc_exe = fixture.0.join("proc-exe");
        symlink(&exe, &proc_exe).unwrap();
        let mut bundle = fixture.bundle();
        bundle.trial_exe = Some(proc_exe);
        let mut checker = Checker::new(bundle);
        assert!(checker.trial());
        assert_eq!(checker.ids(), Some(("ba7816bf", &id[..8])));
        assert_eq!(checker.state(), State::Idle);
        assert_eq!(finish(&mut checker), State::Passed);
        let base = fixture.0.join("air-display");
        fs::write(&base, b"changed").unwrap();
        assert_eq!(finish(&mut checker), State::Failed);
        fs::write(&base, b"abc").unwrap();
        assert_eq!(finish(&mut checker), State::Passed);
        fs::write(exe, b"changed").unwrap();
        assert_eq!(finish(&mut checker), State::Failed);
    }

    #[test]
    fn rejects_symlinks_and_oversized_files() {
        let fixture = Fixture::new();
        let original = fixture.0.join("original");
        fs::remove_file(&original).unwrap();
        symlink(fixture.0.join("air-display"), &original).unwrap();
        assert!(fixture
            .bundle()
            .verify(Instant::now() + CHECK_TIME)
            .is_err());
        fs::remove_file(&original).unwrap();
        File::create(original)
            .unwrap()
            .set_len(FILES[0].1 + 1)
            .unwrap();
        assert!(fixture
            .bundle()
            .verify(Instant::now() + CHECK_TIME)
            .is_err());
    }

    #[test]
    fn stops_a_checksum_child_that_exceeds_the_deadline() {
        let file = File::open("/dev/zero").unwrap();
        let deadline = Instant::now() + Duration::from_millis(100);
        let error = sha256(Input::File(file), deadline).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
