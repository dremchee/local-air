use super::*;

fn device() -> Result<(tempfile::TempDir, PathBuf, PathBuf)> {
    let tmp = fixture()?;
    let host = tmp.path().join("backups/monitor");
    let ota = local(BASE).join("ota");
    fs::create_dir(&ota)?;
    for dir in [local(BASE), local(ROOT), local(CONTROL), ota.clone()] {
        executable(&dir)?;
    }
    let key: [u8; 32] = std::array::from_fn(|i| {
        let hex = "2e6d4973f48dfdd1314fe470a10c6c56d5929d1dde2d261c14c6ac5d29b86b44";
        u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()
    });
    let (dispatcher, watch) = crate::ota::scripts(&key, ORIGINAL)?;
    fs::write(ota.join("dispatcher"), dispatcher)?;
    fs::write(ota.join("watch"), watch)?;
    fs::write(ota.join("public.key"), key)?;
    fs::write(ota.join("original"), OEM)?;
    fs::remove_file(local(START))?;
    fs::hard_link(ota.join("dispatcher"), local(START))?;
    fs::write(local(CONTROL).join("ota"), "battery")?;
    fs::write(local("/data/etc/arm_passed.txt"), "")?;
    fs::write(local("/data/etc/adb_flag"), "")?;
    fs::write(local(HISTORY), "history")?;
    fs::write(local(MQTT), "private")?;
    fs::write(
        tmp.path().join("mounts"),
        "tmpfs /tmp tmpfs rw 0 0\n/dev/rknand_data /data ext4 rw,relatime 0 0\n",
    )?;
    fs::create_dir(tmp.path().join("battery"))?;
    fs::write(tmp.path().join("battery/status"), "Charging\n")?;
    fs::write(tmp.path().join("battery/capacity"), "50\n")?;
    let mut text = String::new();
    for name in &FILES[..4] {
        text.push_str(&format!("{}  {name}\n", sha(local(ROOT).join(name))?));
    }
    fs::write(local(ROOT).join("manifest"), &text)?;
    fs::write(ota.join("active"), format!("{}\n", digest(text.as_bytes())))?;
    Ok((tmp, host, ota))
}

#[test]
fn recovery_from_usb_survives_disconnect_and_interrupted_repair_without_snowapp() -> Result<()> {
    let (_tmp, host, ota) = device()?;
    let run = |restore| usb::recovery::run(&host, restore);
    let active = read(ota.join("active"));
    let root = local(ROOT);
    run(false)?;
    run(false)?;
    assert!(run(true).is_err());
    let copy = host.join(format!("recovery-{}", active.trim()));
    assert_eq!(fs::read_dir(&copy)?.count(), 3);
    fs::write(local(CONTROL).join("recovery"), "")?;
    fs::remove_file(root.join("air-service"))?;
    fs::write(root.join("air-display"), "damaged")?;
    fs::remove_file(root.join("manifest"))?;
    assert!(run(false).is_err());
    UNPLUG_ON_PUSH.with(|v| v.set(true));
    assert!(run(true).is_err());
    assert!(OFFLINE.with(|v| v.replace(false)));
    assert!(!ota.join("disabled").exists());
    FAULT_AFTER.with(|v| {
        v.set(Some((
            "    cd \"$1\" || exit 1",
            "echo partial >air-display",
        )))
    });
    assert!(run(true).is_err());
    assert!(!ota.join("disabled").exists());
    assert!(!root.join("air-service").exists());
    CUT.with(|v| v.set(Some("    mv -f .repair \"$f\"")));
    assert!(run(true).is_err());
    assert!(ota.join("disabled").is_file());
    assert_eq!(read(root.join("air-service")), "station");
    assert_eq!(read(root.join("air-display")), "damaged");
    run(true)?;
    assert!(!ota.join("disabled").exists());
    assert_eq!(read(root.join("air-display")), "old");
    assert_eq!(sha(root.join("manifest"))?, active.trim());
    assert_eq!(read(ota.join("active")), active);
    assert_eq!(read(local(HISTORY)), "history");
    assert_eq!(read(local(MQTT)), "private");
    assert_eq!(
        fs::metadata(local(START))?.ino(),
        fs::metadata(ota.join("dispatcher"))?.ino()
    );
    Ok(())
}

#[test]
fn recovery_refuses_stale_or_unsafe_files_and_unsafe_device_states() -> Result<()> {
    let (tmp, host, ota) = device()?;
    let run = |restore| usb::recovery::run(&host, restore);
    run(false)?;
    fs::write(local(CONTROL).join("returned"), "")?;
    let active = read(ota.join("active"));
    let panel = local(ROOT).join("air-display");
    fs::write(&panel, "broken")?;
    fs::write(ota.join("active"), format!("{}\n", digest(b"other")))?;
    assert!(run(true).is_err());
    fs::write(ota.join("active"), &active)?;
    for f in ["install", "trial", "previous"] {
        fs::write(ota.join(f), "1")?;
        assert!(run(true).is_err());
        fs::remove_file(ota.join(f))?;
    }
    fs::write(tmp.path().join("battery/capacity"), "49")?;
    assert!(run(true).is_err());
    fs::write(tmp.path().join("battery/capacity"), "50")?;
    symlink(local(MQTT), local(ROOT).join(".repair"))?;
    assert!(run(true).is_err());
    fs::remove_file(local(ROOT).join(".repair"))?;
    let saved = host.join(format!("recovery-{}/air-display", active.trim()));
    fs::write(&saved, "wrong")?;
    assert!(run(true).is_err());
    assert_eq!(read(&panel), "broken");
    assert!(!ota.join("disabled").exists());
    fs::write(&saved, "old")?;
    run(true)?;
    assert_eq!(read(panel), "old");
    Ok(())
}
