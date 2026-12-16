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
            "#!/bin/sh\ntest \"$1 $2\" = '-d shell' || exit 1\necho called >>calls\n{answer}\n"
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
    Ok(())
}
