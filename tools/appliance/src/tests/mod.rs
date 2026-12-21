//! Isolated tests of the actual boot scripts, with private directories and no ADB.
use super::*;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
mod boot;
mod guard;
mod hardware;
mod ota;
mod restore;
mod start;
mod wifi_restore;
const OEM: &str = "#!/bin/sh\necho oem >>\"$result\"\n";
fn shells() -> impl Iterator<Item = &'static str> {
    ["/bin/sh", "/bin/dash", "/usr/bin/dash"]
        .into_iter()
        .filter(|s| {
            Path::new(s).exists() && (*s != "/usr/bin/dash" || !Path::new("/bin/dash").exists())
        })
}
fn checksum(text: &str) -> String {
    if Path::new("/usr/bin/sha256sum").exists() {
        text.to_owned()
    } else {
        text.replace("sha256sum ", "shasum -a 256 ")
    }
}
fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap()
}
fn executable(path: &Path) -> Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}
fn cmd(shell: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(shell);
    cmd.current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
    cmd
}
fn ok(cmd: &mut Command, name: &str) -> Result<()> {
    let out = cmd.output()?;
    ensure!(
        out.status.success(),
        "{name}: {} {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(())
}

#[test]
fn mqtt_health() {
    use serde_json::json;
    for (data, state) in [
        (
            json!({"mqtt_profile_error":true,"mqtt_profile_pending":true}),
            "profile error",
        ),
        (json!({"mqtt_profile_pending":true}), "applying"),
        (
            json!({"mqtt_source":"unavailable","mqtt":null}),
            "unavailable",
        ),
        (json!({"mqtt":null}), "off"),
        (json!({"mqtt":{"connected":false}}), "disconnected"),
        (json!({"mqtt":{"connected":true}}), "connected"),
        (json!({"mqtt":{"connected":"true"}}), "unknown"),
        (json!({}), "unknown"),
    ] {
        assert_eq!(mqtt_status(&data), state);
    }
}
#[test]
fn reject_untrusted_session_data() {
    for bad in [
        "/tmp/air-station.12345",
        "/tmp/air-station.123456/",
        "/tmp/air-station.XXXX;1",
        "../x",
    ] {
        assert!(check_tmp(bad, "/tmp/air-station.").is_err());
    }
    for bad in ["foo", "../", "base\n", &"F".repeat(64)] {
        assert!(panel_path(bad).is_err());
    }
    assert_eq!(
        parse_sample("1 2 3\ncycle=31 displayed=29").unwrap().pids,
        [1, 2, 3]
    );
    for bad in [
        "1 2 3\ncycle=1 displayed=0",
        "0 2 3\ncycle=1 displayed=1",
        "1 2 3\ncycle=2 displayed=1\nx",
        "1 2 3",
    ] {
        assert!(parse_sample(bad).is_err());
    }
}
#[test]
fn gate_cold_clock_support() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let station = dir.path().join("air-service");
    let display = dir.path().join("air-display");
    let guard = dir.path().join("appliance-guard.sh");
    fs::write(&guard, template("appliance-guard.sh")?)?;
    for (a, b) in [(true, false), (false, true), (true, true)] {
        for (f, flag, extra) in [
            (
                &station,
                "--appliance",
                if a {
                    "LOCAL_AIR_RTC_FAILED clock_available"
                } else {
                    ""
                },
            ),
            (
                &display,
                "--station-panel",
                if b { "clock_available" } else { "" },
            ),
        ] {
            let mut data = b"\x7fELF\x01".to_vec();
            data.resize(18, 0);
            data.extend(b"\x28\x00");
            data.extend(format!("{flag} wifi.lock {extra}").as_bytes());
            fs::write(f, data)?;
        }
        assert_eq!(check_release(&station, &display, &guard).is_ok(), a && b);
    }
    Ok(())
}
pub(super) mod staging;

#[test]
fn adb_text_is_bounded_and_normalized_without_a_device() -> Result<()> {
    let mut small = Command::new("sh");
    small.args(["-c", "printf 'one\\r\\ntwo\\r\\n'"]);
    assert_eq!(run_adb(&mut small, "shell", 5)?, "one\ntwo");
    let mut large = Command::new("head");
    large.args(["-c", &(ADB_OUTPUT_LIMIT + 1).to_string(), "/dev/zero"]);
    let err = run_adb(&mut large, "shell", 5).unwrap_err();
    assert!(err.to_string().contains("2 MiB"));
    Ok(())
}

#[test]
fn release_manifest_uses_the_checked_images() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let [original, station, display, guard, manifest, _] = FILES.map(|name| root.join(name));
    fs::write(&original, OEM)?;
    fs::write(&guard, "true\n")?;
    for (file, flag) in [(&station, "--appliance"), (&display, "--station-panel")] {
        let mut data = b"\x7fELF\x01".to_vec();
        data.resize(18, 0);
        data.extend(b"\x28\x00");
        data.extend(format!("{flag} wifi.lock").as_bytes());
        data.resize(128 * 1024 + 17, 0);
        fs::write(file, data)?;
    }
    let release = check_release(&station, &display, &guard)?;
    let mut expected = String::new();
    for (path, name) in [&original, &station, &display, &guard]
        .into_iter()
        .zip(FILES)
    {
        expected.push_str(&format!("{}  {name}\n", sha(path)?));
    }
    // A changed file must not acquire a fresh hash just by being reopened.
    fs::write(&display, "later build")?;
    generate_for(root, &original, release, &digest(OEM.as_bytes()))?;
    assert_eq!(read(manifest), expected);
    Ok(())
}

#[test]
fn settle_keeps_the_step_error_over_a_failed_cleanup() {
    let step = || -> Result<()> { bail!("push failed") };
    let lost = || -> Result<String> { bail!("adb: no devices") };
    let err = settle(step(), lost(), "lock left").unwrap_err();
    assert_eq!(err.to_string(), "push failed");
    let err = settle(Ok(()), lost(), "lock left").unwrap_err();
    assert_eq!(err.to_string(), "lock left");
    assert_eq!(format!("{err:#}"), "lock left: adb: no devices");
    let err = settle(step(), Ok(String::new()), "lock left").unwrap_err();
    assert_eq!(err.to_string(), "push failed");
    assert_eq!(settle(Ok(7), Ok(String::new()), "lock left").unwrap(), 7);
}
