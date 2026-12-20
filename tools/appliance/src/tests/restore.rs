use super::*;

#[test]
fn restore_requires_an_intact_oem_pair_and_an_idle_powered_session() -> Result<()> {
    for mode in ["trial", "launcher", "dispatcher"] {
        check("/bin/sh", mode, "usb")?;
        for sh in shells() {
            check(sh, mode, "lcd")?;
        }
    }
    for case in [
        "mounted",
        "timeout",
        "wrong_app",
        "dirty",
        "changed",
        "replaced",
        "wrong_ticket",
        "late_mount",
    ] {
        check("/bin/sh", "dispatcher", case)?;
    }
    Ok(())
}

// Simulate the hand-off at the first poll. The dispatcher must still have
// its startup script and the guard must still have its PM2.5 recovery files.
const HANDOFF: &str = r#"
sync() { :; }
pidof() { echo 77; }
sleep() {
    test -f "$root/launcher" && test -f "$base/ota/original" || exit 10
    case "$scenario" in
        timeout) return 0;;
        dirty) : >"$work/pm25.dirty";;
        changed) echo changed >"$start";;
        replaced) mv "$root/launcher" "$root/old"; echo hook >"$root/launcher";;
        wrong_ticket) rm "$work/return.request"; : >"$work/return.request";;
        late_mount) echo "dev $base/ota ext4 rw 0 0" >>"$fixture/proc/mounts";;
    esac
    : >"$ctrl/returned"
    if test "$scenario" != wrong_app; then
        ln "$fixture/data/bin/SnowApp" "$fixture/proc/77/exe"
    fi
}
"#;

fn check(sh: &str, mode: &str, case: &str) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().canonicalize()?;
    let path = |name: &str| dir.join(name.trim_start_matches('/'));
    let work = path("/tmp/air-station.abc123");
    let root = path(ROOT);
    let ota = path(BASE).join("ota");
    let battery = path("/sys/class/power_supply/battery");
    let start = path(START);
    for folder in [
        &work,
        &root,
        &ota,
        &battery,
        &path(CONTROL),
        &path("/data/bin"),
    ] {
        fs::create_dir_all(folder)?;
    }
    fs::create_dir_all(start.parent().unwrap())?;
    fs::write(path(CONTROL).join("session"), work.to_str().unwrap())?;
    fs::write(path(CONTROL).join("ready"), "20")?;
    fs::write(battery.join("status"), "Charging")?;
    fs::write(battery.join("capacity"), "49")?;
    fs::write(root.join("original"), OEM)?;
    fs::write(path("/data/bin/SnowApp"), "stock")?;
    fs::write(path("/data/bin/watchdog.sh"), "watch")?;
    fs::write(root.join("launcher"), "hook")?;
    if mode == "trial" {
        fs::write(&start, OEM)?;
    } else {
        fs::write(root.join("keep"), "")?;
        let launcher = if mode == "dispatcher" {
            fs::write(ota.join("original"), OEM)?;
            fs::write(path(CONTROL).join("ota"), "")?;
            ota.join(mode)
        } else {
            root.join(mode)
        };
        fs::write(&launcher, "hook")?;
        fs::hard_link(launcher, &start)?;
    }
    let base = path(BASE);
    let uid = fs::metadata(&base)?.uid();
    for folder in [&base, &work, &path(CONTROL)] {
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    }
    fs::create_dir_all(path("/proc/self/fd"))?;
    fs::create_dir_all(path("/proc/77"))?;
    fs::hard_link(root.join("launcher"), path("/proc/self/fd/8"))?;
    let mounts = path("/proc/mounts");
    fs::write(&mounts, "dev /data ext4 rw 0 0\n")?;
    if case == "mounted" {
        fs::write(
            &mounts,
            format!(
                "dev /data ext4 rw 0 0\ndev {}/ota ext4 rw 0 0\n",
                base.display()
            ),
        )?;
    }
    let shared = path("/data/etc/wpa_supplicant.conf");
    fs::write(&shared, "shared")?;
    symlink(shared.parent().unwrap(), ota.join("external"))?;
    fs::write(ota.join("original"), OEM)?;
    fs::write(base.join("supervisor.lock"), "")?;
    fs::write(root.join("application"), "binary")?;
    let mut script = template("restore-stock.sh")?;
    if case == "usb" {
        assert!(script.len() + 100 < 4000);
        assert!(!script.contains("rm -rf"));
    } else {
        script.insert_str(
            0,
            include_str!("../../../../station/scripts/appliance/uninstall.sh"),
        );
    }
    let script = checksum(&script)
        .replace(usb::STOCK, &sha(root.join("original"))?)
        .replace(usb::FACTORY_APP, &sha(path("/data/bin/SnowApp"))?)
        .replace(usb::WATCHDOG, &sha(path("/data/bin/watchdog.sh"))?)
        .replace("/data/", "$fixture/data/")
        .replace("/tmp/", "$fixture/tmp/")
        .replace("/sys/", "$fixture/sys/")
        .replace("/proc/", "$fixture/proc/")
        .replace("$1==\"drwx------\"", "substr($1,1,10)==\"drwx------\"")
        .replace("$3==0", &format!("$3=={uid}"));
    fs::write(work.join("restore-stock.v1"), "")?;
    let original = read(&start);
    let run = |success: bool| -> Result<()> {
        let mut command = cmd(sh, &work);
        command.env("fixture", &dir).env("scenario", case);
        if case == "usb" {
            command.args(["-ec", &format!("{HANDOFF}\n{script}"), "restore-stock"]);
            if mode == "trial" {
                command.arg("--end-trial");
            }
        } else {
            command.args([
                "-ec",
                &format!("{HANDOFF}\n{script}\nwait \"$!\""),
                "restore-stock",
                "--uninstall",
            ]);
        }
        let out = command.output()?;
        assert_eq!(
            out.status.success(),
            success && matches!(case, "lcd" | "usb"),
            "{sh} {mode} {case}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            work.join("return.request").exists(),
            success && case != "lcd"
        );
        assert_eq!(root.join("keep").exists(), !success && mode != "trial");
        if case != "changed" {
            assert_eq!(read(&start), if success { OEM } else { &original });
        }
        Ok(())
    };
    if case == "usb" {
        run(false)?;
        fs::write(battery.join("capacity"), "50")?;
        fs::write(root.join("original"), "corrupt")?;
        run(false)?;
        fs::write(root.join("original"), OEM)?;
        fs::write(ota.join("trial"), "15")?;
        run(false)?;
        fs::remove_file(ota.join("trial"))?;
        fs::write(path("/data/bin/SnowApp"), "modified")?;
        run(false)?;
        fs::write(path("/data/bin/SnowApp"), "stock")?;
        fs::remove_file(work.join("restore-stock.v1"))?;
        run(false)?;
        fs::write(work.join("restore-stock.v1"), "")?;
    } else {
        fs::write(battery.join("capacity"), "50")?;
    }
    run(case != "mounted")?;
    for folder in [&base, &work, &path(CONTROL)] {
        assert_eq!(
            folder.exists(),
            case != "lcd",
            "{sh} {mode} {case}: {folder:?}"
        );
    }
    assert_eq!(read(&shared), "shared");
    if matches!(case, "lcd" | "mounted" | "wrong_ticket") {
        return Ok(());
    }
    if case == "usb" {
        assert_ne!(
            fs::metadata(work.join("return.request"))?.ino(),
            fs::metadata(work.join("restore-stock.v1"))?.ino()
        );
        return Ok(());
    }
    assert_eq!(
        fs::metadata(work.join("return.request"))?.ino(),
        fs::metadata(work.join("restore-stock.v1"))?.ino()
    );
    assert!(!path(CONTROL).join("ota").exists());
    Ok(())
}
