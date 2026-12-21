use super::*;
use serde_json::{json, Value};
use std::{
    fs as stdfs,
    os::unix::fs::{symlink, DirBuilderExt, PermissionsExt},
    path::PathBuf,
};

const TOKEN: &str = "11223344-5566-7788-99aa-bbccddeeff00\n";
const UTC_S: i64 = 1_798_000_000;
const MIN_MS: u64 = UTC_S as u64 * 1000 - 1;

struct StationDir(PathBuf);

impl StationDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "air-clock-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        stdfs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let dir = Self(path);
        stdfs::write(dir.0.join("shutdown.token"), TOKEN).unwrap();
        dir.offer(3, MIN_MS);
        dir
    }

    fn offer(&self, poll: u64, min_ms: u64) {
        self.write(
            "clock.offer",
            json!({"version": 1, "poll": poll, "min_ms": min_ms}),
        );
    }

    fn response(&self, poll: u64, status: &str) {
        self.write(
            "clock.result",
            json!({"version": 1, "poll": poll, "status": status}),
        );
    }

    fn write(&self, name: &str, value: Value) {
        stdfs::write(self.0.join(name), value.to_string()).unwrap();
    }

    fn check_no_temp(&self) {
        assert!(stdfs::read_dir(&self.0).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".clock.request.")));
    }
}

impl Drop for StationDir {
    fn drop(&mut self) {
        let _ = stdfs::remove_dir_all(&self.0);
    }
}

#[test]
fn publishes_the_latest_offer_once_with_private_permissions() {
    let station = StationDir::new();
    assert_eq!(offer(&station.0), Some((3, MIN_MS)));
    station.offer(4, MIN_MS);
    assert_eq!(send(&station.0, UTC_S).unwrap(), 4);
    let path = station.0.join("clock.request");
    let first = stdfs::read(&path).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&first).unwrap(),
        json!({"version": 1, "session": TOKEN.trim_end(), "poll": 4, "utc_s": UTC_S})
    );
    assert_eq!(
        stdfs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        send(&station.0, UTC_S + 1).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(stdfs::read(path).unwrap(), first);
    station.check_no_temp();
}

#[test]
fn rejects_times_outside_the_epoch_and_before_the_offer() {
    let station = StationDir::new();
    station.offer(3, UTC_S as u64 * 1000);
    for utc_s in [
        i64::MIN,
        (CLOCK.start / 1000) as i64 - 1,
        UTC_S - 1,
        (CLOCK.end / 1000) as i64,
        i64::MAX,
    ] {
        assert_eq!(
            send(&station.0, utc_s).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
    }
    assert!(!station.0.join("clock.request").exists());
    station.check_no_temp();
    assert_eq!(send(&station.0, UTC_S).unwrap(), 3);
}

#[test]
fn reads_only_matching_results_and_rejects_reuse_of_an_answered_poll() {
    let station = StationDir::new();
    station.response(3, "accepted");
    assert_eq!(
        send(&station.0, UTC_S).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert!(!station.0.join("clock.request").exists());
    station.check_no_temp();

    station.offer(4, MIN_MS);
    let poll = send(&station.0, UTC_S).unwrap();
    assert_eq!(result(&station.0, poll), None);
    station.write(
        "clock.result",
        json!({"version": 2, "poll": poll, "status": "accepted"}),
    );
    assert_eq!(result(&station.0, poll), None);
    for (status, outcome) in [
        (
            "accepted",
            Some(RecoveryOutcome::Accepted { rtc_saved: false }),
        ),
        ("invalid", Some(RecoveryOutcome::Rejected)),
        ("failed", Some(RecoveryOutcome::Rejected)),
        ("unknown", None),
    ] {
        station.response(poll, status);
        assert_eq!(result(&station.0, poll), outcome);
    }
}

#[test]
fn rtc_confirmation_only_counts_for_an_accepted_request() {
    let station = StationDir::new();
    for (status, saved, outcome) in [
        (
            "accepted",
            json!(true),
            Some(RecoveryOutcome::Accepted { rtc_saved: true }),
        ),
        (
            "accepted",
            json!(false),
            Some(RecoveryOutcome::Accepted { rtc_saved: false }),
        ),
        ("accepted", json!("true"), None),
        ("invalid", json!(true), Some(RecoveryOutcome::Rejected)),
        ("failed", json!(true), Some(RecoveryOutcome::Rejected)),
    ] {
        station.write(
            "clock.result",
            json!({"version": 1, "poll": 3, "status": status, "rtc_saved": saved}),
        );
        assert_eq!(result(&station.0, 3), outcome);
    }
}

#[test]
fn rejects_stopping_stations_and_invalid_tokens() {
    let station = StationDir::new();
    station.response(3, "accepted");
    for stop in STOPS {
        let path = station.0.join(stop);
        symlink("missing", &path).unwrap();
        assert_eq!(offer(&station.0), None);
        assert_eq!(result(&station.0, 3), None);
        assert_eq!(
            send(&station.0, UTC_S).unwrap_err().kind(),
            ErrorKind::Interrupted
        );
        stdfs::remove_file(path).unwrap();
    }

    let uppercase = TOKEN.to_ascii_uppercase();
    for token in [TOKEN.trim_end(), uppercase.as_str(), ""] {
        stdfs::write(station.0.join("shutdown.token"), token).unwrap();
        assert_eq!(offer(&station.0), None);
        assert_eq!(result(&station.0, 3), None);
    }
    assert!(!station.0.join("clock.request").exists());
    station.check_no_temp();
}

#[test]
fn rejects_special_oversized_and_invalid_offer_files() {
    let station = StationDir::new();
    for (poll, min_ms) in [(0, MIN_MS), (3, CLOCK.start - 1), (3, CLOCK.end)] {
        station.offer(poll, min_ms);
        assert_eq!(offer(&station.0), None);
    }
    let path = station.0.join("clock.offer");
    station.offer(3, MIN_MS);
    let mut bytes = stdfs::read(&path).unwrap();
    bytes.resize(JSON_LIMIT as usize + 1, b' ');
    stdfs::write(&path, bytes).unwrap();
    assert_eq!(offer(&station.0), None);

    station.offer(3, MIN_MS);
    stdfs::rename(&path, station.0.join("other.offer")).unwrap();
    symlink("other.offer", &path).unwrap();
    assert_eq!(offer(&station.0), None);
    stdfs::remove_file(&path).unwrap();
    #[cfg(target_os = "linux")]
    fs::mkfifoat(
        directory(&station.0).unwrap(),
        "clock.offer",
        Mode::RUSR | Mode::WUSR,
    )
    .unwrap();
    #[cfg(not(target_os = "linux"))]
    let _socket = std::os::unix::net::UnixListener::bind(&path).unwrap();
    assert_eq!(offer(&station.0), None);
}

#[test]
fn never_replaces_an_existing_request_symlink() {
    let station = StationDir::new();
    let path = station.0.join("clock.request");
    symlink("missing", &path).unwrap();
    assert_eq!(
        send(&station.0, UTC_S).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(stdfs::read_link(path).unwrap(), Path::new("missing"));
    assert!(!station.0.join("missing").exists());
    station.check_no_temp();
}
