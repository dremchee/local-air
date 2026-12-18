use mqtt_profile::Profile;
use std::{
    fs::{self, DirBuilder, OpenOptions, Permissions},
    io::{self, Seek, Write},
    net::Ipv4Addr,
    os::unix::fs::{symlink, DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

const USERNAME: &str = "test-user-marker";
const PASSWORD: &str = "test-password-marker";

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "mqtt-profile-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => {
                    let dir = Self(path);
                    assert_eq!(mode(&dir.0), 0o700);
                    return dir;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("could not create test directory: {error}"),
            }
        }
    }

    fn file(&self) -> PathBuf {
        self.0.join("mqtt.json")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn active_profile() -> Profile {
    Profile {
        revision: 42,
        enabled: true,
        host: Ipv4Addr::new(192, 168, 1, 25),
        port: 1884,
        suffix: "living_room1".into(),
        format: mqtt_profile::Format::LocalAir,
        discovery: true,
        username: USERNAME.into(),
        password: PASSWORD.into(),
    }
}

fn error<T>(result: io::Result<T>) -> io::Error {
    match result {
        Err(error) => {
            for message in [error.to_string(), format!("{error:?}")] {
                assert!(!message.contains(USERNAME), "error exposed the username");
                assert!(!message.contains(PASSWORD), "error exposed the password");
            }
            error
        }
        Ok(_) => panic!("expected an error"),
    }
}

#[test]
fn active_profile_round_trips_with_private_permissions() {
    let dir = TempDir::new();
    let profile = active_profile();

    profile.save(&dir.0).unwrap();
    assert_eq!(mode(&dir.file()), 0o600);
    assert!(Profile::load(&dir.0).unwrap() == profile);
}

#[test]
fn invalid_save_preserves_the_existing_profile() {
    let dir = TempDir::new();
    let profile = active_profile();
    profile.save(&dir.0).unwrap();
    let before = fs::read(dir.file()).unwrap();

    let mut invalid = profile.clone();
    invalid.revision += 1;
    invalid.password.push('\n');
    assert_eq!(
        error(invalid.save(&dir.0)).kind(),
        io::ErrorKind::InvalidData
    );
    assert!(fs::read(dir.file()).unwrap() == before);
    assert!(Profile::load(&dir.0).unwrap() == profile);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn missing_profile_uses_defaults() {
    let dir = TempDir::new();

    assert!(Profile::load(&dir.0).unwrap() == Profile::default());
    assert_eq!(
        error(Profile::load(&dir.0.join("missing"))).kind(),
        io::ErrorKind::NotFound
    );
}

#[test]
fn invalid_json_and_invalid_profile_are_rejected_without_exposing_credentials() {
    let dir = TempDir::new();
    let profile = active_profile();
    let mut malformed = serde_json::to_string(&profile).unwrap();
    malformed.pop();
    let unknown_field = format!(r#"{malformed},"unexpected":"{PASSWORD}"}}"#);
    let invalid_profile = serde_json::to_string(&Profile { port: 0, ..profile }).unwrap();

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.file())
        .unwrap();
    for payload in [malformed, unknown_field, invalid_profile] {
        file.set_len(0).unwrap();
        file.rewind().unwrap();
        file.write_all(payload.as_bytes()).unwrap();
        assert_eq!(
            error(Profile::load(&dir.0)).kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
fn load_rejects_a_profile_symlink() {
    let dir = TempDir::new();
    let target = TempDir::new();
    active_profile().save(&target.0).unwrap();
    symlink(target.file(), dir.file()).unwrap();

    error(Profile::load(&dir.0));
}

#[test]
fn load_and_save_reject_a_directory_symlink() {
    let dir = TempDir::new();
    let target = TempDir::new();
    let link = dir.0.join("linked-directory");
    symlink(&target.0, &link).unwrap();

    assert_eq!(
        error(Profile::load(&link)).kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        error(active_profile().save(&link)).kind(),
        io::ErrorKind::InvalidData
    );
    assert!(!target.file().exists());
}

#[test]
fn rejects_group_and_other_permissions() {
    let dir = TempDir::new();
    let profile = active_profile();
    profile.save(&dir.0).unwrap();

    for bits in [0o640, 0o604] {
        fs::set_permissions(dir.file(), Permissions::from_mode(bits)).unwrap();
        assert_eq!(
            error(Profile::load(&dir.0)).kind(),
            io::ErrorKind::InvalidData
        );
    }
    fs::set_permissions(dir.file(), Permissions::from_mode(0o600)).unwrap();

    for bits in [0o710, 0o701] {
        fs::set_permissions(&dir.0, Permissions::from_mode(bits)).unwrap();
        assert_eq!(
            error(Profile::load(&dir.0)).kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            error(profile.save(&dir.0)).kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
fn authentication_requires_a_pair_of_bounded_printable_credentials() {
    assert!(Profile::default().valid_auth());
    let mut profile = active_profile();
    assert!(profile.valid_auth());

    for password in [
        String::new(),
        "a\0b".into(),
        "a\nb".into(),
        "a\u{202e}b".into(),
        "a\u{0085}b".into(),
        "я".repeat(65),
        "x".repeat(129),
    ] {
        profile.password = password;
        assert!(!profile.valid_auth());
    }

    profile.password = "~".repeat(128);
    profile.username = "u".repeat(64);
    assert!(profile.valid_auth());

    for username in [String::new(), "a\tb".into(), "u".repeat(65)] {
        profile.username = username;
        assert!(!profile.valid_auth());
    }
}

#[test]
fn utf8_credentials_roundtrip_with_byte_limits() {
    let dir = TempDir::new();
    let mut profile = active_profile();
    profile.username = "я".repeat(32);
    profile.password = "café_ёж_ñ_ß".into();
    profile.save(&dir.0).unwrap();
    assert!(Profile::load(&dir.0).unwrap() == profile);
    profile.username.push('x');
    assert!(!profile.valid_auth());
}

#[test]
fn suffix_accepts_only_unreserved_lowercase_ascii_identifiers() {
    for suffix in ["a", "123_abc", &"x".repeat(24)] {
        assert!(Profile::valid_suffix(suffix));
    }
    for suffix in [
        "",
        "A",
        "two-words",
        "a/b",
        "a+b",
        "a#",
        "sim_device",
        "é",
        &"x".repeat(25),
    ] {
        assert!(!Profile::valid_suffix(suffix));
    }
}

#[test]
fn broker_requires_a_private_or_loopback_ipv4_address_and_nonzero_port() {
    let mut profile = active_profile();
    for host in [
        "10.1.2.3",
        "172.16.0.1",
        "172.31.0.1",
        "192.168.1.1",
        "127.0.0.2",
    ] {
        profile.host = host.parse().unwrap();
        assert!(profile.valid(), "{host}");
    }
    for host in [
        "8.8.8.8",
        "172.32.0.1",
        "169.254.1.1",
        "224.0.0.1",
        "0.0.0.0",
        "255.255.255.255",
    ] {
        profile.host = host.parse().unwrap();
        assert!(!profile.valid(), "{host}");
    }
    profile.host = Ipv4Addr::LOCALHOST;
    profile.port = 0;
    assert!(!profile.valid());
}

#[test]
fn watched_profile_stops_when_its_directory_is_no_longer_private() {
    let dir = TempDir::new();
    active_profile().save(&dir.0).unwrap();
    let (_, watched) = Profile::load_watched(&dir.0).unwrap();
    let watched = watched.unwrap();
    assert!(watched.current());
    fs::set_permissions(&dir.0, Permissions::from_mode(0o750)).unwrap();
    assert!(!watched.current());
}

#[test]
fn watched_profile_rejects_a_directory_replaced_by_a_link_to_the_same_file() {
    let dir = TempDir::new();
    let folder = dir.0.join("config");
    let moved = dir.0.join("old-config");
    DirBuilder::new().mode(0o700).create(&folder).unwrap();
    active_profile().save(&folder).unwrap();
    let (_, watched) = Profile::load_watched(&folder).unwrap();
    fs::rename(&folder, &moved).unwrap();
    symlink(&moved, &folder).unwrap();
    assert!(!watched.unwrap().current());
}

#[test]
fn watched_profile_tracks_the_exact_file_even_with_a_reused_revision() {
    let dir = TempDir::new();
    assert!(Profile::load_watched(&dir.0).unwrap().1.is_none());
    let mut profile = active_profile();
    profile.save(&dir.0).unwrap();
    let (loaded, first) = Profile::load_watched(&dir.0).unwrap();
    let first = first.unwrap();
    assert!(loaded == profile && first.current());
    profile.port = 0;
    assert!(profile.save(&dir.0).is_err());
    assert!(first.current());
    profile.port = 1885;
    profile.save(&dir.0).unwrap();
    assert!(!first.current());
    let second = Profile::load_watched(&dir.0).unwrap().1.unwrap();
    assert!(second.current());
    fs::remove_file(dir.file()).unwrap();
    assert!(!second.current());
}

#[test]
fn old_temporary_files_cannot_block_a_broker_change_or_disable() {
    let dir = TempDir::new();
    let mut profile = active_profile();
    profile.save(&dir.0).unwrap();
    let (_, first) = Profile::load_watched(&dir.0).unwrap();
    let first = first.unwrap();
    let pid = std::process::id();
    let orphan = dir.0.join(format!(".mqtt-{pid}.tmp"));
    let link = dir.0.join(format!(".mqtt-{pid}-1.tmp"));
    fs::write(&orphan, b"partial").unwrap();
    symlink(&orphan, &link).unwrap();
    assert!(first.current());
    profile.port += 1;
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    assert!(!first.current());
    let (active, second) = Profile::load_watched(&dir.0).unwrap();
    assert!(active == profile);
    profile.enabled = false;
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    assert!(!second.unwrap().current());
    assert!(Profile::load(&dir.0).unwrap() == profile);
    assert_eq!(mode(&dir.file()), 0o600);
    assert_eq!(fs::read(&orphan).unwrap(), b"partial");
    assert!(link.is_symlink());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 3);
}

#[test]
fn checking_a_draft_just_before_rename_keeps_the_newer_profile() {
    let dir = TempDir::new();
    let original = Profile::default();
    let first = Profile {
        revision: 1,
        ..active_profile()
    };
    first
        .save_if_unchanged(&dir.0, &original)
        .unwrap()
        .directory_sync
        .unwrap();
    let watched = Profile::load_watched(&dir.0).unwrap().1.unwrap();
    let other = Profile {
        revision: 1,
        port: 1999,
        ..first.clone()
    };
    error(other.save_if_unchanged(&dir.0, &original));
    error(other.save_if_unchanged(&dir.0, &first));
    assert!(watched.current());
    let disabled = Profile {
        revision: 2,
        ..Profile::default()
    };
    disabled
        .save_if_unchanged(&dir.0, &first)
        .unwrap()
        .directory_sync
        .unwrap();
    assert!(!watched.current());
    assert!(Profile::load(&dir.0).unwrap() == disabled);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn exhausted_temporary_names_preserve_both_active_and_unrelated_files() {
    let dir = TempDir::new();
    let active = active_profile();
    active.save(&dir.0).unwrap();
    let file = Profile::load_watched(&dir.0).unwrap().1.unwrap();
    let pid = std::process::id();
    fs::write(dir.0.join(format!(".mqtt-{pid}.tmp")), b"partial").unwrap();
    for suffix in 1..=16 {
        fs::write(dir.0.join(format!(".mqtt-{pid}-{suffix}.tmp")), b"partial").unwrap();
    }
    let off = Profile {
        revision: active.revision + 1,
        ..Profile::default()
    };
    assert_eq!(
        error(off.save_if_unchanged(&dir.0, &active)).kind(),
        io::ErrorKind::AlreadyExists
    );
    assert!(file.current());
    assert!(Profile::load(&dir.0).unwrap() == active);
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 18);
}

#[test]
fn legacy_profiles_keep_their_wire_format_and_unknown_formats_fail_closed() {
    use mqtt_profile::Format;
    let mut json = serde_json::to_value(active_profile()).unwrap();
    assert!(json.get("format").is_none());
    let mut old: Profile = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(old.format, Format::LocalAir);
    old.format = Format::Qingping;
    json["format"] = "qingping".into();
    assert!(serde_json::to_value(&old).unwrap() == json);
    assert!(serde_json::from_value::<Profile>(json.clone()).unwrap() == old);
    json["format"] = "unknown".into();
    assert!(serde_json::from_value::<Profile>(json).is_err());
}
