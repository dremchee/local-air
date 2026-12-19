use super::*;

#[test]
fn restore_requires_an_intact_oem_pair_and_an_idle_powered_session() -> Result<()> {
    for mode in ["trial", "launcher", "dispatcher"] {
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
        let script = checksum(&template("restore-stock.sh")?)
            .replace(usb::STOCK, &sha(root.join("original"))?)
            .replace(usb::FACTORY_APP, &sha(path("/data/bin/SnowApp"))?)
            .replace(usb::WATCHDOG, &sha(path("/data/bin/watchdog.sh"))?)
            .replace("/data/", "$fixture/data/")
            .replace("/tmp/", "$fixture/tmp/")
            .replace("/sys/", "$fixture/sys/");
        fs::write(work.join("restore-stock.v1"), "")?;
        let original = read(&start);
        let run = |success: bool| -> Result<()> {
            let out = cmd("/bin/sh", &work)
                .env("fixture", &dir)
                .args(["-ec", &format!("sync() {{ :; }}\n{script}")])
                .output()?;
            assert_eq!(
                out.status.success(),
                success,
                "{mode}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(work.join("return.request").exists(), success);
            assert_eq!(root.join("keep").exists(), !success && mode != "trial");
            assert_eq!(read(&start), if success { OEM } else { &original });
            Ok(())
        };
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
        run(true)?;
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            fs::metadata(work.join("return.request"))?.ino(),
            fs::metadata(work.join("restore-stock.v1"))?.ino()
        );
        assert!(!path(CONTROL).join("ota").exists());
    }
    Ok(())
}
