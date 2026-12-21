use super::*;
use std::{
    os::unix::fs::symlink,
    sync::atomic::{AtomicUsize, Ordering},
};

const FILES: [(&str, u64); 4] = files(device_paths::Programs::CURRENT);
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const MANIFEST_HASH: &str = "925aafd4e18e9c2b31fd62b396db87ca87349dcd2fb1f67a8ec8da054cd4ec71";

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
        let launcher = include_str!("../../../../station/scripts/appliance/appliance-start.sh.in")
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
    let legacy = format!("    if restore && test \"$(checksum \"$root/manifest\")\" = {ABC} &&\n");
    assert_eq!(launcher_hash(legacy.as_bytes()), Some(ABC.as_bytes()));
    let current = include_str!("../../../../station/scripts/appliance/appliance-start.sh.in")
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
    fs::write(fixture.0.join("air-service"), b"changed").unwrap();
    assert_eq!(finish(&mut checker), State::Failed);
    fs::write(fixture.0.join("air-service"), b"abc").unwrap();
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
        manifest.replace("  original\n", "  air-service\n"),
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
    for (name, data) in [("air-service", "new station"), ("air-display", "new panel")] {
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
