//! Exercise the provisioned S12 script, including its durable commit hook,
//! with fake workers and isolated mount, battery and power commands.
use super::*;
const MOCKS: &str = r#"
sync() { :; }
pidof() { return 1; }
mv() {
    command mv "$@" || return 1
    for last in "$@"; do :; done
    if test "${last##*/}" = "$cut"; then exit 77; fi
}
"#;
const WORKER: &str = r#"
work=$control
echo base > "$work/panel.version"
echo token > "$work/shutdown.token"
version=$(cat air-display)
echo "$version" >>"$result"
if test "$fail" = "$version" || test "$fail" = both; then exit 7; fi
ota_confirm || exit 1
if test "$cut" = request; then
    echo 21 >"$ota/install"
    ota_request
    test "$ota_restart" = yes && cmp -s "$work/shutdown.token" "$work/shutdown.request" || exit 1
    echo requested >>"$result"
fi
# A healthy process would still be running. Stop the simulated boot here.
exit 77
"#;

struct Device {
    _tmp: tempfile::TempDir,
    base: PathBuf,
    ota: PathBuf,
}

fn pair(dir: &Path, version: &str) -> Result<String> {
    fs::create_dir(dir)?;
    let mut manifest = String::new();
    for (name, data) in [
        ("original", OEM),
        ("air-service", version),
        ("air-display", version),
        ("appliance-guard.sh", "do not execute"),
    ] {
        fs::write(dir.join(name), data)?;
        executable(&dir.join(name))?;
        manifest.push_str(&format!("{}  {name}\n", digest(data.as_bytes())));
    }
    fs::write(dir.join("keep"), "")?;
    fs::write(dir.join("launcher"), "do not execute")?;
    executable(&dir.join("launcher"))?;
    fs::write(dir.join("manifest"), &manifest)?;
    Ok(format!("{}\n", digest(manifest.as_bytes())))
}

impl Device {
    fn new() -> Result<Self> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let ota = base.join("ota");
        fs::create_dir(&ota)?;
        let prefix = path(&base)?;
        let key = [1u8; 32];
        let (dispatcher, watch) = crate::ota::scripts(&key, ORIGINAL)?;
        let local = |text: &str| {
            checksum(text)
                .replace(ORIGINAL, &digest(OEM.as_bytes()))
                .replace(BASE, prefix)
                .replace("/data/bin/", &format!("{prefix}/"))
                .replace(START, &format!("{prefix}/start"))
                .replace(CONTROL, &format!("{prefix}/control"))
                .replace("/sys/class/power_supply/battery/", &format!("{prefix}/"))
                .replace("/proc/mounts", &format!("{prefix}/mounts"))
        };
        let (header, _) = watch
            .split_once("#!/bin/sh\n# Runs asynchronously")
            .unwrap();
        let mock = local(header).replace("/sbin/reboot", "false") + MOCKS + WORKER;
        let boot = local(&dispatcher)
            .replace(&digest(watch.as_bytes()), &digest(mock.as_bytes()))
            .replace("    restore_saved_wifi &", "    :")
            .replace(
                "    mkdir \"$control\"",
                &format!("{MOCKS}\n    mkdir \"$control\""),
            )
            .replace(
                "        drain ||",
                "        if test \"$?\" = 77; then exit 0; fi\n        drain ||",
            )
            .replace(") </dev/null >/dev/null 2>&1 &", ") &");
        assert!(!mock.contains("/sbin/reboot") && !mock.contains("poweroff"));
        for name in ["SnowApp", "watchdog.sh"] {
            fs::write(base.join(name), "")?;
            executable(&base.join(name))?;
        }
        fs::write(ota.join("watch"), mock)?;
        fs::write(ota.join("dispatcher"), boot)?;
        fs::hard_link(ota.join("dispatcher"), base.join("start"))?;
        fs::write(ota.join("public.key"), key)?;
        fs::write(ota.join("original"), OEM)?;
        fs::write(ota.join("active"), pair(&base.join("appliance"), "old")?)?;
        fs::write(base.join("mounts"), "flash /data ext4 rw 0 0\n")?;
        fs::write(base.join("status"), "Charging\n")?;
        fs::write(base.join("capacity"), "88\n")?;
        Ok(Self {
            _tmp: tmp,
            base,
            ota,
        })
    }
    fn stage(&self, name: &str, sequence: u32) -> Result<()> {
        fs::write(
            self.ota.join("candidate"),
            pair(&self.ota.join("ready"), name)?,
        )?;
        fs::write(self.ota.join("install"), format!("{sequence}\n"))?;
        Ok(())
    }
    fn boot(&self, sh: &str, cut: &str, fail: &str) -> Result<String> {
        let log = self.base.join("events");
        fs::write(&log, "")?;
        let control = self.base.join("control");
        if control.exists() {
            fs::remove_dir_all(control)?;
        }
        ok(
            cmd(sh, &self.base)
                .env("result", &log)
                .env("cut", cut)
                .env("fail", fail)
                .args(["-c", ". ./start; wait"]),
            cut,
        )?;
        Ok(read(log))
    }
}

#[test]
fn ota_recover_every_directory_move_and_commit_boundary() -> Result<()> {
    for (cut, expected) in [
        ("trial", "old"),
        ("previous", "old"),
        ("appliance", "old"),
        ("active", "new"),
        ("result", "new"),
        ("trash", "new"),
    ] {
        let d = Device::new()?;
        d.stage("new", 11)?;
        d.boot("/bin/sh", cut, "none")?;
        assert_eq!(
            d.boot("/bin/sh", "none", "none")?,
            format!("{expected}\n"),
            "{cut}"
        );
        let status = if expected == "old" {
            "rolled_back"
        } else {
            "installed"
        };
        assert_eq!(
            read(d.ota.join("result")),
            format!("{status} 11\n"),
            "{cut}"
        );
        for f in ["install", "trial", "previous", "starting", "trash"] {
            assert!(!d.ota.join(f).exists(), "{cut}: {f}");
        }
    }
    Ok(())
}
#[test]
fn ota_failed_trial_restarts_previous_once_and_allows_successive_updates() -> Result<()> {
    for shell in shells() {
        let d = Device::new()?;
        d.stage("bad", 12)?;
        assert_eq!(d.boot(shell, "none", "bad")?, "bad\nold\n");
        assert_eq!(read(d.ota.join("result")), "rolled_back 12\n");
        d.stage("new", 13)?;
        assert_eq!(d.boot(shell, "none", "none")?, "new\n");
        d.stage("next", 14)?;
        assert_eq!(d.boot(shell, "none", "none")?, "next\n");
        assert_eq!(read(d.ota.join("result")), "installed 14\n");
        d.stage("stale", 13)?;
        assert_eq!(d.boot(shell, "none", "none")?, "next\n");
        assert_eq!(read(d.ota.join("result")), "installed 14\n");
    }
    Ok(())
}

#[test]
fn ota_damaged_candidate_never_runs_and_failed_pair_cannot_loop() -> Result<()> {
    let d = Device::new()?;
    d.stage("tampered", 9)?;
    fs::write(d.ota.join("ready/air-service"), "corrupt")?;
    assert_eq!(d.boot("/bin/sh", "none", "none")?, "old\n");
    d.stage("bad", 10)?;
    assert_eq!(d.boot("/bin/sh", "none", "both")?, "bad\nold\noem\n");
    assert_eq!(d.boot("/bin/sh", "none", "none")?, "oem\n");
    let other = Device::new()?;
    assert_eq!(
        other.boot("/bin/sh", "request", "none")?,
        "old\nrequested\n"
    );
    Ok(())
}

#[test]
fn ota_interrupted_rollback_and_cleanup_never_block_confirmed_boot() -> Result<()> {
    let d = Device::new()?;
    fs::create_dir(d.ota.join("starting"))?;
    assert_eq!(d.boot("/bin/sh", "none", "none")?, "old\n");
    assert!(!d.ota.join("starting").exists());
    d.stage("bad", 1)?;
    d.boot("/bin/sh", "trash", "bad")?;
    assert!(d.ota.join("previous").is_dir());
    assert_eq!(d.boot("/bin/sh", "none", "none")?, "old\n");
    fs::create_dir_all(d.base.join("appliance/panels/temporary"))?;
    fs::write(
        d.base.join("appliance/panels/temporary/air-display"),
        "old trial",
    )?;
    fs::write(d.base.join("appliance/leftover"), "unused")?;
    d.stage("healthy", 2)?;
    assert_eq!(d.boot("/bin/sh", "none", "none")?, "healthy\n");
    assert!(!d.ota.join("previous").exists() && !d.ota.join("trash").exists());
    // Cleanup must not follow links, even if only a stale trash entry remains.
    symlink(d.base.join("appliance"), d.ota.join("trash"))?;
    assert_eq!(d.boot("/bin/sh", "none", "none")?, "healthy\n");
    assert_eq!(read(d.base.join("appliance/air-service")), "healthy");
    Ok(())
}

#[test]
fn ota_runs_on_battery_from_half_a_charge() -> Result<()> {
    for (status, capacity, expected) in [
        ("Discharging", "50", "new\n"),
        ("Charging", "50", "new\n"),
        ("Discharging", "49", "old\n"),
        ("Charging", "49", "old\n"),
        ("Unknown", "88", "old\n"),
    ] {
        let d = Device::new()?;
        d.stage("new", 11)?;
        fs::write(d.base.join("status"), format!("{status}\n"))?;
        fs::write(d.base.join("capacity"), format!("{capacity}\n"))?;
        assert_eq!(
            d.boot("/bin/sh", "none", "none")?,
            expected,
            "{status} {capacity}"
        );
        // A refused update waits for the next start instead of being lost.
        assert_eq!(d.ota.join("install").exists(), expected == "old\n");
        // The display reads this to know that no cable is needed.
        assert_eq!(read(d.base.join("control/ota")), "battery\n");
    }
    // The supervisor also asks for the restart on battery, and a failed
    // trial still returns to the previous pair there.
    let d = Device::new()?;
    fs::write(d.base.join("status"), "Discharging\n")?;
    assert_eq!(d.boot("/bin/sh", "request", "none")?, "old\nrequested\n");
    fs::remove_file(d.ota.join("install"))?;
    d.stage("bad", 22)?;
    assert_eq!(d.boot("/bin/sh", "none", "bad")?, "bad\nold\n");
    assert_eq!(read(d.ota.join("result")), "rolled_back 22\n");
    Ok(())
}

#[test]
fn ota_missing_factory_app_leaves_usb_recovery_after_failure_only() -> Result<()> {
    for name in ["SnowApp", "watchdog.sh"] {
        let d = Device::new()?;
        fs::remove_file(d.base.join(name))?;
        assert_eq!(d.boot("/bin/sh", "none", "none")?, "old\n");
        d.stage("bad", 10)?;
        assert_eq!(d.boot("/bin/sh", "none", "bad")?, "bad\nold\n");
        assert_eq!(d.boot("/bin/sh", "none", "old")?, "old\n");
        assert!(d.base.join("control/recovery").is_file());
        assert!(!d.base.join("control/returned").exists());
        assert_eq!(d.boot("/bin/sh", "none", "none")?, "");
        assert!(d.base.join("control/recovery").is_file());
    }
    Ok(())
}
