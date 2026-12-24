use super::*;

#[test]
fn signed_launcher_and_local_steps_parse_separately() -> Result<()> {
    for profile in [STOCK, ORIGINAL] {
        for key in [None, Some([17; 32])] {
            let v = variant(
                profile,
                &std::array::from_fn(|_| "a".repeat(64)),
                key.as_ref().map(|k| k.as_slice()),
            )?;
            let launcher = v["launcher"]
                .as_str()
                .unwrap()
                .replace("@STOCK@", "        :");
            let script = launcher
                .split_once("<<'END_LOCAL_INSTALL'\n")
                .unwrap()
                .1
                .split_once("\nEND_LOCAL_INSTALL")
                .unwrap()
                .0;
            assert_eq!(script.contains("END_WATCH"), key.is_some());
            assert!(
                !script.contains("@LAUNCHER@")
                    && !script.contains("@WORK@")
                    && !script.contains("@TMP@")
            );
            assert!(launcher.contains(&digest(format!("{script}\n").as_bytes())));
            for s in [&launcher[..], script] {
                let file = tempfile::NamedTempFile::new()?;
                fs::write(file.path(), s)?;
                syntax(file.path())?;
            }
        }
    }
    Ok(())
}

#[test]
fn lcd_commit_requires_the_booted_launcher_and_live_pair() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let base = dir.path().canonicalize()?;
    let work = base.join("air-station.123456");
    let root = base.join("app");
    let control = base.join("control");
    let start = base.join("start");
    let battery = base.join("battery");
    for path in [&work, &root, &control, &battery] {
        fs::create_dir(path)?;
    }
    let file = ":
";
    let hash = digest(file.as_bytes());
    let v = variant(&hash, &std::array::from_fn(|_| hash.clone()), None)?;
    let launcher = v["launcher"].as_str().unwrap().replace("@STOCK@", ":");
    for name in FILES {
        fs::write(root.join(name), file)?;
    }
    fs::write(root.join("manifest"), v["manifest"].as_str().unwrap())?;
    fs::write(root.join("launcher"), &launcher)?;
    fs::write(&start, file)?;
    fs::write(battery.join("status"), "Charging")?;
    fs::write(battery.join("capacity"), "80")?;
    fs::write(work.join("panel.version"), "base")?;
    fs::write(work.join("shutdown.token"), "ticket")?;
    fs::write(control.join("session"), work.to_str().unwrap())?;
    fs::write(control.join("ready"), "20")?;
    fs::write(
        control.join("install.launcher"),
        digest(launcher.as_bytes()),
    )?;
    let script = launcher
        .split_once("<<'END_LOCAL_INSTALL'\n")
        .unwrap()
        .1
        .split_once("\nEND_LOCAL_INSTALL")
        .unwrap()
        .0
        .replace(ROOT, root.to_str().unwrap())
        .replace(START, start.to_str().unwrap())
        .replace(CONTROL, control.to_str().unwrap())
        .replace("/sys/class/power_supply/battery", battery.to_str().unwrap())
        .replace(
            "/tmp/air-station.",
            base.join("air-station.").to_str().unwrap(),
        )
        .replace(
            "sleep 8",
            r#"echo "cycle=$next displayed=$next" >"$work/pair.health""#,
        )
        .replace("\nsync\n", "\n:\n");
    let script = if Path::new("/usr/bin/sha256sum").exists() {
        script
    } else {
        script.replace("sha256sum ", "shasum -a 256 ")
    };
    let run = |next: &str| -> Result<bool> {
        fs::write(work.join("pair.health"), "cycle=20 displayed=20\n")?;
        Ok(std::process::Command::new("/bin/sh")
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .current_dir(&work)
            .env("next", next)
            .args(["-ec", &script, "install.sh", "install"])
            .status()?
            .success())
    };
    fs::write(root.join("launcher"), "changed")?;
    assert!(!run("22")?);
    fs::write(root.join("launcher"), &launcher)?;
    assert!(!run("20")?);
    assert!(!root.join("keep").exists());
    assert_eq!(fs::read_to_string(&start)?, file);
    assert!(run("22")?);
    assert_eq!(fs::read_to_string(&start)?, launcher);
    assert!(root.join("keep").is_file());
    assert!(!run("24")?);
    Ok(())
}

#[test]
fn ota_can_be_enabled_with_the_launcher_of_a_browser_installation() -> Result<()> {
    let hashes: [String; 3] = std::array::from_fn(|n| digest(&[n as u8]));
    let oem = "#!/bin/sh\necho '$& $1'\n";
    let expected = digest(oem.as_bytes());
    let key = [17; 32];
    let known = launchers(oem, &expected, &hashes, &key)?;
    for (plan_key, hash) in [Some(&key[..]), None].into_iter().zip(&known) {
        // The replacement made by usb-install.ts.
        let plan = variant(&expected, &hashes, plan_key)?;
        let (start, end) = plan["launcher"]
            .as_str()
            .and_then(|s| s.split_once("@STOCK@"))
            .context("launcher")?;
        let written = format!("{start}echo '$& $1'\n{end}");
        assert_eq!(*hash, digest(written.as_bytes()));
    }
    // A plan with another key is a different launcher, and so is the CLI's.
    let other = launchers(oem, &expected, &hashes, &[18; 32])?;
    let (_, cli) = launch_files(oem, &expected, &hashes)?;
    let all = [&known[0], &known[1], &other[0], &digest(cli.as_bytes())];
    for (i, hash) in all.iter().enumerate() {
        assert!(!all[..i].contains(hash));
    }
    Ok(())
}
