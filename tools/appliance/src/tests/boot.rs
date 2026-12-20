use super::*;

const GUARD: &str = r###"
cmp -s original "$start" || exit 3
cat air-display >>"$result" || exit 3
echo >>"$result"
if test "$scenario" = early_failure; then exit 7; fi
ln launcher arm && mv -f arm "$start" || exit 4
echo rearmed >>"$result"
exit 7
"###;
const S12: &str = r###"
exec 3>&1
export result="$PWD/result" start="$PWD/start"
export scenario=$1
sync() {
    if cmp -s "$start" "$PWD/oem"; then : >"$PWD/disarmed"; fi
}
cp() {
    command cp "$@" || return 1
    if test "$scenario" = bad_copy; then echo broken >"$3"; fi
}
mv() {
    if test "$1" = "$root"; then
        test -f disarmed && cmp -s "$start" oem || exit 91
        command mv "$@" || return 1
        if test "$scenario" = interrupt; then exit 0; fi
    elif test "$1" = "$next" && test "$scenario" = failed_move; then
        return 1
    elif test "$2" = "$root" && test "$scenario" = failed_rollback; then
        return 1
    else
        command mv "$@"
    fi
}
. "$start"
wait
"###;
fn localize(script: &str, base: &Path) -> Result<String> {
    let text = checksum(script)
        .replace(ROOT, path(&base.join("bundle"))?)
        .replace(START, path(&base.join("start"))?)
        .replace(CONTROL, path(&base.join("control"))?);
    assert!(!["/data/", CONTROL, "$(pidof ", "reboot", "poweroff"]
        .iter()
        .any(|w| text.contains(*w)));
    Ok(text)
}
fn bundle(base: &Path, folder: &Path, version: &str, station: &str) -> Result<(String, String)> {
    fs::create_dir(folder)?;
    let mut manifest = String::new();
    for (name, data) in [
        ("original", OEM),
        ("air-service", &format!("{station}\n")),
        ("air-display", version),
        ("appliance-guard.sh", GUARD),
    ] {
        fs::write(folder.join(name), data)?;
        manifest.push_str(&format!("{}  {name}\n", digest(data.as_bytes())));
    }
    let hash = digest(manifest.as_bytes());
    fs::write(folder.join("manifest"), manifest)?;
    let script = template("appliance-start.sh.in")?
        .replace("@STOCK@", OEM)
        .replace("@WIFI@", "restore_saved_wifi() { :; }")
        .replace("@ORIGINAL@", &digest(OEM.as_bytes()))
        .replace("@MANIFEST@", &hash)
        .replace("$(pidof air-service) $(pidof air-display)", "")
        .replace("&& sync", "&& :");
    let launcher = folder.join("launcher");
    fs::write(&launcher, localize(&script, base)?)?;
    for name in ["air-service", "air-display", "launcher", "original"] {
        executable(&folder.join(name))?;
    }
    fs::write(folder.join("keep"), "")?;
    Ok((hash, sha(launcher)?))
}
#[derive(Clone, Copy, PartialEq)]
enum Layout {
    Pair,
    LegacyPanel,
    StagedPanel,
}

fn exercise(sh: &str, scenario: &str, expected: &str, layout: Layout) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let root = base.join("bundle");
    let stage = base.join("stage");
    fs::create_dir(&stage)?;
    let start = base.join("start");
    let next = stage.join("next");
    let previous = stage.join("previous");
    fs::write(base.join("oem"), OEM)?;
    fs::write(stage.join("original"), OEM)?;
    let mut script = template("appliance-upgrade.sh.in")?
        .replace("@STAGE@", path(&stage)?)
        .replace("@ORIGINAL@", &digest(OEM.as_bytes()));
    for (folder, name) in [(&root, "old"), (&next, "new")] {
        let station = if layout == Layout::StagedPanel {
            "old"
        } else {
            name
        };
        let (manifest, launcher) = bundle(&base, folder, name, station)?;
        let key = name.to_ascii_uppercase();
        script = script
            .replace(&format!("@{key}_MANIFEST@"), &manifest)
            .replace(&format!("@{key}_LAUNCHER@"), &launcher);
    }
    if layout == Layout::StagedPanel {
        // The RAM slot disappears at boot. Only the station is shared.
        fs::remove_file(next.join("air-service"))?;
        fs::hard_link(root.join("air-service"), next.join("air-service"))?;
    }
    let legacy = layout == Layout::LegacyPanel;
    let hash = if legacy {
        sha(next.join("air-display"))?
    } else {
        String::new()
    };
    let slot = root.join("panels").join(&hash);
    if legacy {
        fs::create_dir_all(&slot)?;
        fs::rename(next.join("air-display"), slot.join("air-display"))?;
        match scenario {
            "damaged_panel" => fs::write(slot.join("air-display"), "different")?,
            "occupied_target" => fs::write(next.join("air-display"), "occupied")?,
            "missing_panel" => fs::remove_file(slot.join("air-display"))?,
            _ => (),
        }
    }
    let switch = stage.join("switch");
    fs::write(&switch, localize(&script.replace("@PANEL@", &hash), &base)?)?;
    fs::hard_link(&switch, &start)?;
    if scenario == "collision" {
        fs::create_dir(&previous)?;
    } else if scenario == "dangling" {
        symlink(base.join("absent"), &previous)?;
    } else if let Some((action, name)) = scenario.split_once(' ') {
        let p = base.join(name);
        match action {
            "tamper" => fs::write(&p, read(&p) + "\n")?,
            "remove" => fs::remove_file(p)?,
            "link" => {
                fs::rename(&p, base.join("real"))?;
                symlink(base.join("real"), p)?;
            }
            _ => bail!("unknown fixture"),
        }
    }
    // Opaque data must be left entirely untouched, including inode identity.
    let mut preserved = Vec::new();
    for (name, data) in [
        ("history.sqlite3", "SQLite format 3\0fixture"),
        ("display.json", r#"{"version":1,"pm25_enabled":false}"#),
        ("weather.json", r#"{"version":1}"#),
        ("forecast.addr", "fixture"),
        ("web-cert.v1", "fixture certificate"),
        ("web-key.v1", "fixture key"),
        (
            "mqtt.json",
            r#"{"revision":7,"enabled":true,"password":"fixture"}"#,
        ),
    ] {
        let file = base.join(name);
        fs::write(&file, data)?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600))?;
        preserved.push((file.metadata()?.ino(), sha(&file)?, file));
    }
    ok(cmd(sh, &base).args(["-ec", S12, "S12", scenario]), scenario)?;
    let launched = matches!(expected, "new" | "old");
    let want = if scenario == "early_failure" {
        format!("{expected}\noem")
    } else if launched {
        format!("{expected}\nrearmed\noem")
    } else {
        expected.into()
    };
    let events = fs::read_to_string(base.join("result")).unwrap_or_default();
    assert_eq!(events.trim(), want, "{sh} {scenario}");
    let disarmed = base.join("disarmed").exists();
    if matches!(scenario, "bad_copy" | "link stage/switch") {
        assert_eq!(start.metadata()?.ino(), switch.metadata()?.ino());
        assert!(!disarmed);
    } else {
        assert_eq!(read(&start), OEM);
        assert!(disarmed);
        assert_ne!(start.metadata()?.ino(), switch.metadata()?.ino());
        assert_ne!(
            start.metadata()?.ino(),
            stage.join("original").metadata()?.ino()
        );
    }
    assert_eq!(base.join("control/returned").exists(), launched);
    if launched {
        assert!(!root.join("keep").exists());
        assert_eq!(read(root.join("air-display")), expected);
        let station = if layout == Layout::StagedPanel {
            "old"
        } else {
            expected
        };
        assert_eq!(read(root.join("air-service")), format!("{station}\n"));
    }
    if legacy && scenario == "occupied_target" {
        assert_eq!(read(next.join("air-display")), "occupied");
    }
    if legacy && expected == "old" && !matches!(scenario, "missing_panel" | "damaged_panel") {
        assert_eq!(sha(slot.join("air-display"))?, hash);
    }
    if expected == "new" || matches!(scenario, "interrupt" | "failed_rollback") {
        assert_eq!(read(previous.join("air-service")), "old\n");
        assert!(previous.join("keep").exists());
        assert_eq!(next.exists(), expected != "new");
        assert_eq!(root.exists(), expected == "new");
    } else {
        assert!(next.exists() && root.exists());
        match scenario {
            "collision" => assert_eq!(fs::read_dir(&previous)?.count(), 0),
            "dangling" => assert!(previous.is_symlink()),
            _ => assert!(!previous.exists()),
        }
    }
    if layout == Layout::StagedPanel {
        if expected == "new" {
            assert_eq!(
                root.join("air-service").metadata()?.ino(),
                previous.join("air-service").metadata()?.ino()
            );
            assert_eq!(read(previous.join("air-display")), "old");
        }
        // Simulate fresh tmpfs and source the actual start file left by the
        // failed session. A stale control directory must not hide a boot loop.
        if launched {
            fs::remove_dir_all(base.join("control"))?;
        }
        ok(
            cmd(sh, &base).args(["-ec", S12, "S12", "second_boot"]),
            scenario,
        )?;
        assert_eq!(read(base.join("result")), format!("{events}oem\n"));
        assert!(!base.join("control").exists());
        assert_eq!(read(&start), OEM);
    }
    for (inode, digest, file) in preserved {
        assert!(!file.is_symlink());
        assert_eq!(
            (file.metadata()?.ino(), sha(&file)?),
            (inode, digest),
            "{scenario}"
        );
    }
    Ok(())
}

#[test]
fn staged_panel_failure_leaves_an_independent_next_boot() -> Result<()> {
    for shell in shells() {
        for (case, expected) in [
            ("early_failure", "new"),
            ("failure_after_rearm", "new"),
            ("tamper stage/next/air-display", "old"),
            ("remove stage/next/air-display", "old"),
            ("failed_move", "old"),
            ("interrupt", ""),
            // Both manifests refer to the same collector inode.
            ("tamper stage/next/air-service", "oem"),
        ] {
            exercise(shell, case, expected, Layout::StagedPanel)?;
        }
    }
    Ok(())
}
#[test]
fn upgrade_and_rollback() -> Result<()> {
    for shell in shells() {
        exercise(shell, "upgrade", "new", Layout::Pair)?;
        exercise(shell, "interrupt", "", Layout::Pair)?;
        for case in [
            "failed_move",
            "collision",
            "dangling",
            "tamper stage/original",
            "link stage/original",
            "tamper stage/next/launcher",
            "tamper stage/next/manifest",
            "tamper stage/next/air-service",
            "remove stage/next/keep",
            "link stage/next",
            "link stage/next/keep",
            "link stage/next/air-display",
        ] {
            exercise(shell, case, "old", Layout::Pair)?;
        }
        for case in [
            "bad_copy",
            "failed_rollback",
            "link stage/switch",
            "remove bundle/keep",
            "tamper bundle/launcher",
            "tamper bundle/manifest",
            "tamper bundle/appliance-guard.sh",
            "link bundle",
            "link bundle/manifest",
        ] {
            exercise(shell, case, "oem", Layout::Pair)?;
        }
    }
    Ok(())
}
#[test]
fn promote_and_rollback() -> Result<()> {
    for shell in shells() {
        for case in [
            "upgrade",
            "damaged_panel",
            "occupied_target",
            "missing_panel",
            "tamper stage/next/manifest",
            "link stage/next",
            "failed_move",
            "tamper stage/next/launcher",
            "tamper stage/next/appliance-guard.sh",
            "remove stage/next/keep",
            "interrupt",
        ] {
            exercise(
                shell,
                case,
                match case {
                    "upgrade" => "new",
                    "interrupt" => "",
                    _ => "old",
                },
                Layout::LegacyPanel,
            )?;
        }
    }
    Ok(())
}
