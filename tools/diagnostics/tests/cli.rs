//! Host checks using mocked tools and temporary directories, without Docker or ADB.
use std::process::Command;

/// One test for each guard and shell. A failure also names the scenario.
mod supervisor_guards {
    use super::Command;

    fn check(name: &str, shell: &str) {
        let result = Command::new(env!("CARGO_BIN_EXE_cgs1-diagnostics"))
            .args([name, shell])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }

    macro_rules! guards {
        ($($test:ident: $name:literal, $shell:literal;)+) => {$(
            #[test]
            fn $test() {
                check($name, $shell);
            }
        )+};
    }
    guards! {
        battery_sh: "check-battery", "sh";
        battery_dash: "check-battery", "dash";
        shutdown_sh: "check-shutdown", "sh";
        shutdown_dash: "check-shutdown", "dash";
        pm25_sh: "check-pm25-guard", "sh";
        pm25_dash: "check-pm25-guard", "dash";
        display_return_sh: "check-display-return", "sh";
        display_return_dash: "check-display-return", "dash";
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
