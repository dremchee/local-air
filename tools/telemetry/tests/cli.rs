//! Use an isolated PATH so the CLI cannot reach any attached device.
use anyhow::Result;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};

fn run(dir: &Path, args: &[&str], answer: &str) -> Result<Output> {
    let adb = dir.join("adb");
    fs::write(
        &adb,
        format!(
            "#!/bin/sh\necho called >>calls\ntest \"$1 $2\" = '-d shell' || exit 1\n{answer}\n"
        ),
    )?;
    fs::set_permissions(adb, fs::Permissions::from_mode(0o700))?;
    Ok(Command::new(env!("CARGO_BIN_EXE_telemetry"))
        .env("PATH", dir)
        .current_dir(dir)
        .args(args)
        .output()?)
}
#[test]
fn metrics_once() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let args = ["appliance-metrics", "--once"];
    let data="uptime=100.25\nboot=12345678-9abc-4def-8123-456789abcdef\nMemFree:       62640 kB\nwrites=878";
    let ok = run(dir, &args, &format!("echo '{data}'"))?;
    assert!(ok.status.success());
    assert_eq!(fs::read_to_string(dir.join("calls"))?, "called\n");
    let line = String::from_utf8(ok.stdout)?;
    assert!(line.contains("delta=n/a") && !line.contains("Log:"));
    for bad in ["exit 1", "echo partial", "echo PRIVATE >&2; exit 1"] {
        let failed = run(dir, &args, bad)?;
        assert_eq!(failed.status.code(), Some(1));
        assert!(String::from_utf8(failed.stdout)?.contains("metrics unavailable"));
        assert!(failed.stderr.is_empty());
    }
    Ok(())
}
#[test]
fn invalid_arguments_stop_before_adb() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("bad"), r#"{"version":3,"kind":"restart"}"#)?;
    for args in [
        &["boot-trial", "--reboot", "--cleanup", "dir"][..],
        &["boot-trial", "--panel", "--cleanup", "dir"],
        &["boot-trial", "--reboot", "--reboot"],
        &["boot-check", "--saved"],
        &["measure-appliance", "--seconds", "7"],
        &["measure-scanout", "--probe", "probe", "--trace", "trace"],
        &[
            "appliance-history",
            "--current",
            "--before",
            "file",
            "--bundle",
            "tmp",
        ],
        &[
            "appliance-history",
            "--before",
            "same",
            "--bundle",
            "tmp",
            "--export-iso",
            "same",
        ],
        &["appliance-history", "--bundle", "tmp"],
        &[
            "appliance-history",
            "--before-restart",
            "file",
            "--bundle",
            "tmp",
        ],
        &["appliance-history", "--before-restart", "file", "--current"],
        &["appliance-history", "--refresh-promotion", "bad"],
        &[
            "appliance-history",
            "--before-restart",
            "new",
            "--refresh-promotion",
            "bad",
        ],
        &[
            "appliance-history",
            "--before-restart",
            "new",
            "--refresh-promotion",
            "bad",
            "--display",
            "panel",
        ],
        &[
            "appliance-history",
            "--before-restart",
            "file",
            "--export-iso",
            "./file",
        ],
        &["appliance-history", "--before-restart", "bad"],
        &["appliance-history", "--startup", "bad"],
        &["appliance-history", "--after", "bad"],
    ] {
        assert!(!run(tmp.path(), args, "exit 1")?.status.success());
        assert!(!tmp.path().join("calls").exists());
    }

    // Both checks must reject broken v4 profiles before adb, without echoing them.
    const MARKER: &str = "DUMMY-PRIVATE-MARKER";
    let missing = serde_json::json!({
        "version": 4,
        "boot": "00000000-0000-4000-8000-000000000001",
        "source": ["a".repeat(64), "b".repeat(64)],
        "target": ["c".repeat(64), "d".repeat(64)],
        "destination": cgs1_appliance::upgrade::destination(),
    });
    let mut damaged = missing.clone();
    damaged["profiles"] = serde_json::json!({"display.json":"e".repeat(64), "mqtt.json":MARKER});
    for (value, reason) in [
        (missing, "missing upgrade profiles"),
        (damaged, "invalid upgrade profile checksums"),
    ] {
        fs::write(tmp.path().join("receipt.json"), serde_json::to_vec(&value)?)?;
        for flag in ["--startup", "--after"] {
            let args = ["appliance-history", flag, "receipt.json"];
            let out = run(tmp.path(), &args, "exit 1")?;
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(1));
            assert!(stderr.contains(reason), "{flag} expected {reason}");
            assert!(!stdout.contains(MARKER) && !stderr.contains(MARKER));
            assert!(!tmp.path().join("calls").exists(), "{flag} called adb");
        }
    }
    Ok(())
}
