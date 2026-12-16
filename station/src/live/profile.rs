//! One committed snapshot for observation and clock policy.
pub(super) use air_offsets::profile::offsets;
use std::path::Path;

pub(super) const DISPLAY: &str = device_paths::DISPLAY;

pub(super) fn read(path: &Path, uid: u32) -> Option<Vec<u8>> {
    air_offsets::profile::read(path, uid).ok()
}

#[cfg(test)]
pub(super) fn fixture(offsets: air_offsets::Offsets) -> serde_json::Value {
    serde_json::json!({
        "version":1,"automatic":true,"manual":640,"saver":1,"saver_min":5,
        "adapter_min":99999,"battery_min":5,"night":true,"from":1380,"to":420,
        "offsets":offsets
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use air_offsets::Offsets;
    use std::os::unix::fs::MetadataExt;
    use std::{
        fs,
        os::unix::fs::{symlink, PermissionsExt},
    };
    #[test]
    fn incomplete_panel_settings_cannot_adjust_archive_readings() {
        let mut correction = Offsets::default();
        correction.0[air_offsets::CO2].milli = 100_000;
        let fragment = serde_json::json!({"version":1,"offsets":correction});
        assert_eq!(
            offsets(Some(fragment.to_string().as_bytes())),
            Offsets::default()
        );
    }

    #[test]
    fn accept_only_a_valid_committed_profile() {
        crate::supervisor::shutdown::fixture("archive-profile", |_, dir| {
            let path = dir.join("display.json");
            let uid = fs::metadata(dir).unwrap().uid();
            let saved = |p: &Path, owner| offsets(read(p, owner).as_deref());
            let read = || saved(&path, uid);
            let none = Offsets::default();
            assert_eq!(read(), none);
            fs::write(&path, []).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            let mut expected = none;
            expected.0[1] = air_offsets::Adjustment {
                milli: -10_000,
                percent: true,
            };
            let write = |v, o| {
                let mut profile = fixture(o);
                profile["version"] = serde_json::json!(v);
                profile["other"] = true.into();
                fs::write(&path, profile.to_string()).unwrap()
            };
            write(1, expected);
            assert_eq!(read(), expected);
            assert_eq!(saved(&path, uid ^ 1), none);
            let link = dir.join("profile-link");
            symlink(&path, &link).unwrap();
            assert_eq!(saved(&link, uid), none);
            write(2, expected);
            assert_eq!(read(), none);
            expected.0[4].percent = true;
            write(1, expected);
            assert_eq!(read(), none);
            for bad in ["{", r#"{"version":1}"#, r#"{"version":1,"offsets":[]}"#] {
                fs::write(&path, bad).unwrap();
                assert_eq!(read(), none);
            }
        });
    }
}
