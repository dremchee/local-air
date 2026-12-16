//! Host checks using mocked tools and temporary directories, without Docker or ADB.
use std::process::Command;

#[test]
fn supervisor_guards() {
    for name in [
        "check-battery",
        "check-shutdown",
        "check-pm25-guard",
        "check-display-return",
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_cgs1-diagnostics"))
            .arg(name)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{name}: {}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

#[test]
fn conflicting_modes_rejected_before_device_access() {
    for args in [
        &["check-stream", "--live", "--observe"][..],
        &["check-stream", "--replay", "recording", "--live"],
        &["check-mqtt", "--native", "--ha", "example"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_cgs1-diagnostics"))
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&result.stderr).contains("conflicting options"));
    }
}
