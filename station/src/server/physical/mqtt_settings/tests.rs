use super::*;
use air_service::live::Feed;
use serde_json::json;
use std::{fs, os::unix::fs::DirBuilderExt, sync::atomic::AtomicUsize, time::Instant};

pub(super) struct TestDir(pub(super) PathBuf);

impl TestDir {
    pub(super) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "local-air-mqtt-profile-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn status() -> Mutex<Status> {
    Mutex::new(Status::initial(true, None))
}

#[test]
fn cli_credentials_require_a_single_private_regular_file() {
    use super::super::credentials;
    use std::os::unix::fs::{symlink, OpenOptionsExt, PermissionsExt};

    let dir = TestDir::new();
    let path = dir.0.join("auth");
    let read = || credentials(path.to_str().unwrap());
    assert!(read().is_err());
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .unwrap();
    fs::write(&path, "user\r\npass\r\n").unwrap();
    assert_eq!(read().unwrap(), ("user".into(), "pass".into()));
    let alias = dir.0.join("alias");
    symlink(&path, &alias).unwrap();
    assert!(credentials(alias.to_str().unwrap()).is_err());
    fs::remove_file(&alias).unwrap();
    fs::hard_link(&path, &alias).unwrap();
    assert!(read().is_err());
    fs::remove_file(&alias).unwrap();
    fs::write(&path, format!("u\n{}", "p".repeat(4094))).unwrap();
    assert!(read().is_ok());
    fs::write(&path, format!("u\n{}", "p".repeat(4095))).unwrap();
    assert!(read().is_err());
    fs::write(&path, "user\npass\nextra").unwrap();
    assert!(read().is_err());
    fs::write(&path, "user\npass").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(read().is_err());
}

#[test]
fn refresh_replaces_only_changed_profiles_and_stops_invalid_or_disabled_publishers() {
    let dir = TestDir::new();
    // A feed with no sensor polls keeps the real worker in its preflight
    // loop, so the test exercises the thread lifecycle without networking.
    let feed = Feed::default();
    let source: Source = Arc::new(move || feed.snapshot().into());
    let status = status();
    let refresh = |publisher: &mut Publisher, http_port| {
        publisher.refresh(&dir.0, Ipv4Addr::LOCALHOST, http_port, &source, &status)
    };
    let read_status = || status.lock().unwrap().clone();
    let mut publisher = Publisher::default();
    assert_eq!(read_status().profile, ProfileState::Pending);
    refresh(&mut publisher, 8787);
    assert!(read_status().link.is_none());
    assert_eq!(read_status().profile, ProfileState::Ready);
    assert_eq!(read_status().revision, 0);

    let mut profile = Profile {
        revision: 123,
        enabled: true,
        port: 1884,
        suffix: "lab".into(),
        discovery: true,
        username: "test-user".into(),
        password: "test-password".into(),
        ..Profile::default()
    };
    profile.save(&dir.0).unwrap();
    refresh(&mut publisher, 0);
    assert!(read_status().link.is_none());
    assert_eq!(read_status().profile, ProfileState::Pending);
    assert_eq!(read_status().revision, 0);
    refresh(&mut publisher, 8787);
    assert_eq!(read_status().revision, 123);
    assert_eq!(read_status().profile, ProfileState::Ready);
    let link = read_status().link.unwrap();
    assert_eq!(
        link.health(),
        json!({"id":"local_air_lab","port":1884,"ha_discovery":true,"connected":false})
    );
    refresh(&mut publisher, 8787);
    assert!(Arc::ptr_eq(&read_status().link.unwrap(), &link));

    // An atomic rewrite invalidates the pinned file even with identical JSON.
    profile.save(&dir.0).unwrap();
    refresh(&mut publisher, 8787);
    let renewed = read_status().link.unwrap();
    assert!(!Arc::ptr_eq(&renewed, &link));
    assert_eq!(Arc::strong_count(&link), 1);

    // Credentials alone are enough to replace the publisher.
    profile.password = "replacement-password".into();
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    refresh(&mut publisher, 8787);
    let replacement = read_status().link.unwrap();
    assert!(!Arc::ptr_eq(&replacement, &renewed));
    assert_eq!(Arc::strong_count(&renewed), 1);
    assert_eq!(read_status().revision, 124);

    fs::write(dir.0.join("mqtt.json"), "{bad-profile").unwrap();
    refresh(&mut publisher, 8787);
    assert!(read_status().link.is_none());
    assert_eq!(read_status().profile, ProfileState::Error);
    assert_eq!(read_status().revision, 0);
    assert_eq!(Arc::strong_count(&replacement), 1);

    profile.port = 8787;
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    refresh(&mut publisher, 8787);
    assert!(read_status().link.is_none());
    assert_eq!(read_status().profile, ProfileState::Error);
    assert_eq!(read_status().revision, 125);

    refresh(&mut publisher, 18787);
    let recovered = read_status().link.unwrap();
    assert_eq!(read_status().profile, ProfileState::Ready);
    profile.enabled = false;
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    refresh(&mut publisher, 18787);
    assert!(read_status().link.is_none());
    assert_eq!(read_status().profile, ProfileState::Ready);
    assert_eq!(read_status().revision, 126);
    assert_eq!(Arc::strong_count(&recovered), 1);
}

#[test]
fn monitor_observes_saved_profiles_and_joins_its_publisher_on_drop() {
    let dir = TestDir::new();
    let status = Arc::new(status());
    let mut profile = Profile {
        revision: 1,
        ..Profile::default()
    };
    profile.save(&dir.0).unwrap();
    let feed = Feed::default();
    let monitor = Monitor::start(
        dir.0.clone(),
        Ipv4Addr::LOCALHOST,
        Arc::new(AtomicU16::new(8787)),
        Arc::new(move || feed.snapshot().into()),
        status.clone(),
        None,
    )
    .unwrap();
    let wait_for = |revision| {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let current = status.lock().unwrap().clone();
            if current.revision == revision {
                break current.link;
            }
            assert!(
                Instant::now() < deadline,
                "profile revision was not applied"
            );
            thread::sleep(Duration::from_millis(10));
        }
    };
    assert!(wait_for(1).is_none());
    profile.enabled = true;
    profile.revision = 2;
    profile.save(&dir.0).unwrap();
    let link = wait_for(2).unwrap();
    drop(monitor);
    assert!(status.lock().unwrap().link.is_none());
    assert_eq!(Arc::strong_count(&link), 1);
}
