//! Exercise the actual stage/upload shell scripts with a private transport.
//! No adb binary is linked into the unit-test path.
use super::*;
mod recovery;
use std::cell::{Cell, RefCell};
const WORK: &str = "/tmp/air-station.Abc123";
const SPACE: u64 = 14000;
thread_local! {
    static HOME: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
    static PARTIAL: Cell<bool> = const { Cell::new(false) };
    // USB can disappear before cleanup, or after a command committed on the CGS1.
    static OFFLINE: Cell<bool> = const { Cell::new(false) };
    static UNPLUG_ON_PUSH: Cell<bool> = const { Cell::new(false) };
    static LOSE_REPLY: Cell<Option<&'static str>> = const { Cell::new(None) };
    static FAULT_AFTER: Cell<Option<(&'static str, &'static str)>> = const { Cell::new(None) };
    // Lose power right after a line of the script.
    static CUT: Cell<Option<&'static str>> = const { Cell::new(None) };
    static FAIL_COPY: Cell<bool> = const { Cell::new(false) };
    static LOW: Cell<bool> = const { Cell::new(false) };
    // There is room only once nothing is left of an earlier attempt.
    static TIGHT: Cell<bool> = const { Cell::new(false) };
}
fn local(path: &str) -> PathBuf {
    HOME.with(|dir| {
        let dir = dir.borrow();
        assert!(dir.is_absolute() && path.starts_with('/') && !path.contains(".."));
        dir.join(&path[1..])
    })
}
fn fixture() -> Result<tempfile::TempDir> {
    let tmp = tempfile::tempdir_in("/tmp")?;
    HOME.with(|p| p.replace(tmp.path().to_owned()));
    for dir in [ROOT, UPDATES, WORK, CONTROL] {
        fs::create_dir_all(local(dir))?;
    }
    for path in [START, MQTT] {
        fs::create_dir_all(local(path).parent().unwrap())?;
    }
    for (name, content) in [
        ("launcher", "launcher"),
        ("original", OEM),
        ("air-service", "station"),
        ("keep", ""),
        ("air-display", "old"),
        ("appliance-guard.sh", "true\n"),
    ] {
        let path = local(ROOT).join(name);
        fs::write(&path, content)?;
        executable(&path)?;
    }
    fs::write(
        local(ROOT).join("manifest"),
        format!("{}  air-display\n", digest(b"old")),
    )?;
    fs::hard_link(local(ROOT).join("launcher"), local(START))?;
    fs::write(local(CONTROL).join("ready"), "1")?;
    fs::write(local(CONTROL).join("session"), path(&local(WORK))?)?;
    fs::write(local(WORK).join("shutdown.token"), "")?;
    fs::write(local(WORK).join("panel.version"), "base")?;
    fs::write(tmp.path().join("mounts"), "tmpfs /tmp tmpfs rw 0 0\n")?;
    fs::write(tmp.path().join("memory"), "MemFree: 60000 kB\n")?;
    Ok(tmp)
}
pub(crate) fn transport(args: &[&str]) -> Result<String> {
    ensure!(!OFFLINE.with(Cell::get), "USB disconnected");
    match args {
        ["pull", source, dest] => {
            fs::copy(local(source), dest)?;
            Ok(String::new())
        }
        ["push", files @ .., dest] => {
            for file in files {
                let mut to = local(dest);
                if to.is_dir() {
                    to.push(Path::new(file).file_name().unwrap());
                }
                if UNPLUG_ON_PUSH.with(|v| v.replace(false)) {
                    fs::write(to, "partial")?;
                    OFFLINE.with(|v| v.set(true));
                    bail!("USB disconnected during push");
                }
                if PARTIAL.with(|v| v.replace(false)) {
                    fs::write(to, "partial")?;
                    bail!("simulated lost transfer");
                }
                fs::copy(file, to)?;
            }
            Ok(String::new())
        }
        ["shell", s] => {
            if s.contains("cp -Rp /tmp/pair-refresh.") && FAIL_COPY.with(|v| v.replace(false)) {
                bail!("simulated failure after disarming");
            }
            let dir = local("/");
            let base = path(&dir)?.trim_end_matches('/');
            let cut = match CUT.with(Cell::get) {
                Some(line) if s.lines().any(|l| l == line) => {
                    CUT.with(|v| v.set(None));
                    // A repeated line is cut at its first occurrence.
                    s.replacen(&format!("\n{line}\n"), &format!("\n{line}\nexit 1\n"), 1)
                }
                _ => (*s).to_owned(),
            };
            let s = cut.as_str();
            let uid = fs::metadata(&dir)?.uid();
            // Power, firmware identity and capacity are independent of the staged bytes.
            let free = if LOW.with(Cell::get) { 12544 } else { 50000 };
            let mount = format!(
                "mount -t tmpfs -o size=24m,mode=0700,nosuid,nodev air-panel-dev {ROOT}/panels"
            );
            let script = s
                .replace(
                    "sleep 8",
                    &format!("cp {WORK}/next.health {WORK}/pair.health"),
                )
                .replace("command -v pidof >/dev/null", "pidof() { return 1; }")
                .replace(&upgrade::stage_lock(), "")
                .replace(
                    &upgrade::preflight_for(
                        WORK,
                        12544,
                        &format!("{}/switch", promote::destination()),
                    ),
                    &format!(
                        "cd {ROOT}\ntest {}/switch -ef {START}\n",
                        promote::destination()
                    ),
                )
                .replace("/tmp/pair-refresh.", &format!("{base}/tmp/pair-refresh."))
                .replace("/tmp/air-usb.", &format!("{base}/tmp/air-usb."))
                .replace("df -k /tmp", "df -k .")
                .replace(&upgrade::preflight(WORK, SPACE), "")
                .replace(&upgrade::preflight(WORK, 12288), "")
                .replace(
                    "/sys/class/power_supply/battery/",
                    &format!("{base}/battery/"),
                )
                .replace(
                    "/sys/devices/2005e000.i2c/i2c-3/3-0061",
                    &format!("{base}/scd"),
                )
                .replace("/usr/lib/fonts/Roboto-Regular.ttf", &format!("{base}/font"))
                .replace(
                    "11a35e073b2fb13d459743d0f57c51d21dabcea45d47e2111430dac215fe9598",
                    &digest(b"vendor app"),
                )
                .replace("df -k /data", "df -k .")
                .replace(
                    "df -k .",
                    &if TIGHT.with(Cell::get) {
                        format!("(echo header; if find {base}/data/.local-air | grep -Eq '/(\\.usb[^/]*|ready|previous|incoming|trash)$'; then echo disk 0 0 12544; else echo disk 0 0 50000; fi)")
                    } else {
                        format!("(echo header; echo disk 0 0 {free})")
                    },
                )
                .replace(
                    &mount,
                    &format!("echo air-panel-dev {ROOT}/panels tmpfs rw 0 0 > /proc/mounts"),
                )
                .replace("/data/", &format!("{base}/data/"))
                .replace(CONTROL, path(&local(CONTROL))?)
                .replace(WORK, path(&local(WORK))?)
                .replace("/proc/mounts", &format!("{base}/mounts"))
                .replace("/proc/meminfo", &format!("{base}/memory"))
                // macOS appends '@' to file modes for extended attributes.
                .replace("$1==\"drwx------\"", "substr($1,1,10)==\"drwx------\"")
                .replace("$2==\"-rw-------\"", "substr($2,1,10)==\"-rw-------\"")
                .replace("$3==0", &format!("$3=={uid}"))
                .replace("$4==0", &format!("$4=={uid}"))
                .replace(releases::CURRENT.launcher, &digest(b"launcher"))
                .replace(
                    releases::CURRENT.manifest,
                    &digest(format!("{}  air-display\n", digest(b"old")).as_bytes()),
                )
                .replace(ORIGINAL, &digest(OEM.as_bytes()))
                .replace("\nsync\n", "\n:\n");
            for forbidden in [
                "reboot",
                "mount -t ",
                "poweroff",
                "/proc/",
                "/sys/",
                "kill ",
            ] {
                assert!(!script.contains(forbidden));
            }
            let script = match FAULT_AFTER.with(Cell::get) {
                Some((marker, fault)) if script.lines().any(|line| line == marker) => {
                    FAULT_AFTER.with(|v| v.set(None));
                    script.replacen(
                        &format!("\n{marker}\n"),
                        &format!("\n{marker}\n{fault}\n"),
                        1,
                    )
                }
                _ => script,
            };
            let output = cmd("/bin/sh", &dir)
                .args(["-c", &checksum(&script)])
                .output()?;
            ensure!(
                output.status.success(),
                "{}{}: {script}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            if LOSE_REPLY
                .with(Cell::get)
                .is_some_and(|marker| s.contains(marker))
            {
                LOSE_REPLY.with(|v| v.set(None));
                OFFLINE.with(|v| v.set(true));
                bail!("lost USB reply");
            }
            Ok(String::from_utf8(output.stdout)?
                .replace(&format!("{base}/"), "/")
                .trim()
                .into())
        }
        _ => bail!("unexpected mock command"),
    }
}
fn arm_panel() -> Vec<u8> {
    let mut bytes = b"\x7fELF\x01\x01".to_vec();
    bytes.resize(18, 0);
    bytes.extend(b"\x28\x00 --station-panel LOCAL_AIR_PANEL_SHA256");
    bytes
}
#[test]
fn panel_private_stage_and_reuse() -> Result<()> {
    let tmp = fixture()?;
    let display = tmp.path().join("binary");
    fs::write(&display, arm_panel())?;
    let version = panel::release(&display)?;
    let prefix = panel::guard(WORK, "base", &format!("cmp -s launcher {START}"));
    let upload = || panel::upload(&prefix, &version, &display, false);
    for marker in [
        "panel.request",
        "shutdown.request",
        "shutdown.done",
        "shutdown.ready",
        "station.stop",
        "return.request",
        "panel.stop",
    ] {
        let p = local(WORK).join(marker);
        fs::write(&p, "")?;
        assert!(upload().is_err());
        fs::remove_file(p)?;
    }
    assert!(!local(ROOT).join("panels").exists());
    PARTIAL.with(|v| v.set(true));
    assert!(upload().is_err());
    let slots = local(ROOT).join("panels");
    assert_eq!(fs::read_dir(&slots)?.count(), 0);
    upload()?;
    let slot = local(&panel_path(&version)?);
    assert_eq!(fs::metadata(&slot)?.mode() & 0o777, 0o700);
    assert_eq!(sha(&slot)?, version);
    fs::remove_file(&display)?;
    upload()?;
    fs::write(&slot, "bad")?;
    assert!(upload().is_err());
    let mut bytes = arm_panel();
    bytes.truncate(38);
    fs::write(&display, &bytes)?;
    assert!(panel::release(&display).is_err());
    fs::remove_file(local(WORK).join("panel.version"))?;
    for action in ["base", "try"] {
        assert!(panel::run(action, None)
            .unwrap_err()
            .to_string()
            .contains("no confirmed reload"));
    }
    Ok(())
}
#[test]
fn an_ota_installation_accepts_a_ram_panel_between_updates() -> Result<()> {
    let tmp = fixture()?;
    let ota = local(BASE).join("ota");
    fs::create_dir(&ota)?;
    fs::write(ota.join("dispatcher"), "dispatcher")?;
    fs::write(ota.join("original"), OEM)?;
    let active = sha(local(ROOT).join("manifest"))? + "\n";
    fs::write(ota.join("active"), &active)?;
    let prefix = panel::guard(WORK, "base", &panel::ota_guard());
    let prepare = || panel::prepare_ram(&prefix, "base", 512);
    // The launcher still boots the pair, so this is not an OTA start.
    assert!(prepare().is_err());
    fs::remove_file(local(START))?;
    fs::hard_link(ota.join("dispatcher"), local(START))?;
    for marker in ["install", "trial"] {
        fs::write(ota.join(marker), "2010\n")?;
        assert!(prepare().is_err());
        fs::remove_file(ota.join(marker))?;
    }
    for (name, good) in [("active", active.as_str()), ("original", OEM)] {
        fs::write(ota.join(name), "other\n")?;
        assert!(prepare().is_err());
        fs::write(ota.join(name), good)?;
    }
    assert!(!local(ROOT).join("panels").exists());
    prepare()?;
    let display = tmp.path().join("binary");
    fs::write(&display, arm_panel())?;
    panel::upload(&prefix, &panel::release(&display)?, &display, true)?;
    assert_eq!(read(local(ROOT).join("air-display")), "old");
    assert_eq!(read(local(START)), "dispatcher");
    Ok(())
}
#[test]
fn ram_requires_exclusive_slot_memory_and_own_mount() -> Result<()> {
    let tmp = fixture()?;
    let prefix = panel::guard(WORK, "base", &format!("cmp -s launcher {START}"));
    let prepare = || panel::prepare_ram(&prefix, "base", 512);
    let slots = local(ROOT).join("panels");
    fs::create_dir(&slots)?;
    executable(&slots)?;
    let marker = slots.join(".existing");
    fs::write(&marker, "")?;
    assert!(prepare().is_err());
    fs::remove_file(marker)?;
    fs::write(
        tmp.path().join("mounts"),
        format!("other {} tmpfs rw 0 0\n", slots.display()),
    )?;
    assert!(prepare().is_err());
    fs::write(tmp.path().join("mounts"), "tmpfs /tmp tmpfs rw 0 0\n")?;
    fs::write(tmp.path().join("memory"), "MemFree: 24000 kB\n")?;
    let reason = prepare().unwrap_err().to_string();
    assert!(reason.contains("24000 KiB free, need more than 25088 KiB"));
    fs::write(tmp.path().join("memory"), "MemFree: 50000 kB\n")?;
    prepare()?;
    prepare()?;
    let display = tmp.path().join("binary");
    fs::write(&display, arm_panel())?;
    panel::upload(&prefix, &panel::release(&display)?, &display, true)?;
    assert_eq!(read(local(ROOT).join("air-display")), "old");
    Ok(())
}
#[test]
fn panel_liveness_requires_only_display_replacement() {
    let before = Sample {
        pids: [1, 2, 3],
        cycle: 100,
        displayed: 99,
    };
    for (pids, cycle, displayed, good) in [
        ([1, 2, 4], 103, 102, true),
        ([1, 9, 4], 103, 102, false),
        ([1, 2, 3], 103, 102, false),
        ([1, 2, 4], 103, 99, false),
        ([1, 2, 4], 100, 101, false),
    ] {
        assert_eq!(
            panel::advancing(
                &before,
                &Sample {
                    pids,
                    cycle,
                    displayed
                }
            ),
            good
        );
    }
}

fn assemble(dir: &Path, panel: &str) -> Result<upgrade::Bundle> {
    fs::create_dir(dir)?;
    let files = FILES.map(|f| dir.join(f));
    let [original, station, display, guard, manifest, launcher] = &files;
    fs::write(original, OEM)?;
    fs::write(station, "station")?;
    fs::write(display, panel)?;
    fs::write(guard, "true\n")?;
    let mut body = String::new();
    for (p, name) in files.iter().take(4).zip(FILES) {
        body += &format!("{}  {name}\n", sha(p)?);
    }
    fs::write(manifest, body)?;
    fs::write(launcher, format!("#!/bin/sh\n# {}\n", sha(manifest)?))?;
    let hook = make_switch(dir, &upgrade::destination(), "old_manifest", "old_launcher")?;
    Ok(upgrade::Bundle { files, hook })
}
fn tamper(p: PathBuf, validation: &str) -> Result<()> {
    let orig = fs::read(&p)?;
    fs::write(&p, "bad")?;
    assert!(
        checked(validation).is_err(),
        "accepted modified {}",
        p.display()
    );
    fs::write(&p, orig)?;
    Ok(())
}
#[test]
fn pair_transfer_validation_and_rollback_reservation() -> Result<()> {
    let tmp = fixture()?;
    let bundle = assemble(&tmp.path().join("bundle"), "new")?;
    let stage = upgrade::destination();
    let dest = local(&stage);
    let upload = || upgrade::upload(WORK, &bundle, SPACE, None);
    PARTIAL.with(|v| v.set(true));
    assert!(upload().is_err());
    assert!(!dest.exists());
    assert!(fs::read_dir(local(UPDATES))?.all(|p| !p
        .unwrap()
        .file_name()
        .to_string_lossy()
        .contains(stage.rsplit('/').next().unwrap())));
    upload()?;
    let validation = bundle.staged(&stage)?;
    checked(&validation)?;
    assert!(upload().is_err());
    for p in [
        "next/air-service",
        "next/air-display",
        "next/manifest",
        "next/launcher",
        "next/original",
        "switch",
        "original",
        "next/appliance-guard.sh",
    ] {
        tamper(dest.join(p), &validation)?;
    }
    fs::create_dir(dest.join("previous"))?;
    assert!(checked(&validation).is_err());
    fs::remove_dir(dest.join("previous"))?;
    let display = dest.join("next/air-display");
    fs::set_permissions(&display, fs::Permissions::from_mode(0o600))?;
    assert!(checked(&validation).is_err());
    executable(&display)?;
    checked(&validation)?;
    fs::write(&bundle.files[2], "post-snapshot")?;
    assert!(checked(bundle.staged(&stage)?).is_err());
    assert_eq!(read(display), "new");
    assert_eq!(read(local(START)), "launcher");
    let prefix = upgrade::stage_lock()
        + &promote::active(WORK)
        + &validation
        + &upgrade::profile_guard("123456789");
    assert!(
        prefix.len() + 420 < 4096,
        "oversized arm script: {}",
        prefix.len()
    );
    Ok(())
}
#[test]
fn saved_profile_requires_same_inode_and_effective_revision() -> Result<()> {
    use serde_json::json;
    let _tmp = fixture()?;
    let profile = local(MQTT);
    assert_eq!(upgrade::profile_identity()?, "absent");
    let mut health = json!({"simulated":false,"mqtt_source":"profile","mqtt_revision":0,"mqtt_profile_error":false,"mqtt":null});
    assert!(upgrade::profile_applied(&health, "absent"));
    fs::write(&profile, "first")?;
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o600))?;
    let token = upgrade::profile_identity()?;
    checked(upgrade::profile_guard(&token))?;
    assert!(!upgrade::profile_applied(&health, &token));
    health["mqtt_revision"] = json!(2);
    for link in [
        json!(null),
        json!({"connected":true}),
        json!({"connected":false}),
    ] {
        health["mqtt"] = link;
        assert!(upgrade::profile_applied(&health, &token));
    }
    for (key, value) in [
        ("mqtt_profile_error", json!(true)),
        ("mqtt_profile_pending", json!(true)),
        ("mqtt_revision", json!(true)),
        ("mqtt", json!({})),
        ("mqtt_source", json!("cli")),
        ("simulated", json!(true)),
    ] {
        let mut data = health.clone();
        data[key] = value;
        assert!(!upgrade::profile_applied(&data, &token));
    }
    let fresh = profile.with_extension("replacement");
    fs::write(&fresh, "second")?;
    fs::set_permissions(&fresh, fs::Permissions::from_mode(0o600))?;
    fs::rename(&fresh, &profile)?;
    assert_ne!(upgrade::profile_identity()?, token);
    assert!(checked(upgrade::profile_guard(&token)).is_err());
    for mode in [0o644, 0o666] {
        fs::set_permissions(&profile, fs::Permissions::from_mode(mode))?;
        assert!(upgrade::profile_identity().is_err());
    }
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o600))?;
    fs::hard_link(&profile, &fresh)?;
    assert!(upgrade::profile_identity().is_err());
    fs::remove_file(&profile)?;
    symlink(fresh, &profile)?;
    assert!(upgrade::profile_identity().is_err());
    Ok(())
}
fn promotion(dir: &Path, panel: &str) -> Result<([PathBuf; 3], String)> {
    let bundle = assemble(dir, panel)?;
    let version = digest(panel.as_bytes());
    let slot = local(&panel_path(&version)?);
    fs::create_dir_all(slot.parent().unwrap())?;
    fs::write(&slot, panel)?;
    executable(&slot)?;
    let [_, _, _, _, manifest, launcher] = bundle.files;
    Ok(([manifest, launcher, bundle.hook], version))
}
#[test]
fn promotion_preserves_base_across_failed_and_successful_refresh() -> Result<()> {
    let tmp = fixture()?;
    let stage = promote::destination();
    let dest = local(&stage);
    let live = format!("cd {ROOT}\ntest launcher -ef {START}\n");
    let (old, version) = promotion(&tmp.path().join("first"), "trial")?;
    let (next, other) = promotion(&tmp.path().join("second"), "replacement")?;
    let script = promote::current(WORK, &version, 12345, "launcher")?;
    assert!(script.len() + 520 < 4096);
    let manifest = read(&old[0]);
    assert_eq!(promote::replace_panel(&manifest, &other)?, read(&next[0]));
    for body in [
        "",
        &manifest.repeat(2),
        &manifest.replace("  air-display", " air-display"),
        &read(&next[0]),
    ] {
        assert!(promote::replace_panel(body, &other).is_err());
    }
    let upload = || promote::upload(&old, &live, &version, SPACE, None);
    PARTIAL.with(|v| v.set(true));
    assert!(upload().is_err());
    assert!(!dest.exists());
    upload()?;
    let validate = promote::validate(&stage, &old, false)?;
    checked(&validate)?;
    assert_eq!(read(local(START)), "launcher");
    let panel = dest.join("next/air-display");
    assert_eq!(read(&panel), "trial");
    assert_ne!(
        fs::metadata(&panel)?.ino(),
        fs::metadata(local(&panel_path(&version)?))?.ino()
    );
    assert_eq!(
        fs::metadata(local(ROOT).join("air-service"))?.ino(),
        fs::metadata(dest.join("next/air-service"))?.ino()
    );
    for file in [
        "next/launcher",
        "next/air-display",
        "switch",
        "next/manifest",
    ] {
        tamper(dest.join(file), &validate)?;
    }
    fs::remove_file(local(START))?;
    fs::hard_link(dest.join("switch"), local(START))?;
    let replace = promote::Replacement {
        armed: format!("cd {ROOT}\ntest {stage}/switch -ef {START}\n"),
        old,
        size: 5,
    };
    let refresh = || promote::upload(&next, &live, &other, SPACE, Some(&replace));
    LOW.with(|v| v.set(true));
    assert!(refresh().is_err());
    LOW.with(|v| v.set(false));
    assert_eq!(read(&panel), "trial");
    assert_eq!(read(local(START)), read(dest.join("switch")));
    PARTIAL.with(|v| v.set(true));
    assert!(refresh().is_err());
    assert_eq!(read(&panel), "trial");
    refresh()?;
    checked(promote::validate(&stage, &next, false)?)?;
    assert_eq!(read(local(START)), "launcher");
    assert_eq!(read(panel), "replacement");
    assert_eq!(read(local(ROOT).join("air-display")), "old");
    Ok(())
}

#[test]
fn archived_switches_are_only_valid_for_offline_inspect() -> Result<()> {
    use releases::{ARCHIVED_BASES, CURRENT, PREVIOUS};

    let bundle = tempfile::tempdir()?;
    let dest = tempfile::tempdir()?;
    for dir in [bundle.path(), dest.path()] {
        fs::write(dir.join("manifest"), "new manifest")?;
        fs::write(dir.join("launcher"), "#!/bin/sh\n:\n")?;
    }
    let hook = bundle.path().join("switch");
    let write =
        |stage: &str, manifest, launcher| make_switch(bundle.path(), stage, manifest, launcher);
    let validate = |inspect| upgrade::validate_switch(dest.path(), &hook, inspect);
    let rejected = |inspect| {
        assert_eq!(
            validate(inspect).unwrap_err().to_string(),
            format!("inconsistent release: {}", hook.display())
        );
    };

    let stage = CURRENT.pair();
    write(&stage, CURRENT.manifest, CURRENT.launcher)?;
    validate(false)?;
    validate(true)?;
    for base in ARCHIVED_BASES {
        write(&base.pair(), base.manifest, base.launcher)?;
        validate(true)?;
        rejected(false);
        for (manifest, launcher) in [
            (base.manifest, CURRENT.launcher),
            (CURRENT.manifest, base.launcher),
        ] {
            write(&base.pair(), manifest, launcher)?;
            rejected(true);
            rejected(false);
        }
    }

    // A valid historical pair cannot be moved to another stage.
    write(&stage, PREVIOUS.manifest, PREVIOUS.launcher)?;
    rejected(true);
    rejected(false);

    write(&stage, CURRENT.manifest, CURRENT.launcher)?;
    fs::write(dest.path().join("manifest"), "different release")?;
    rejected(true);
    rejected(false);
    Ok(())
}

/// The OEM file is a private backup and is intentionally absent in fresh checkouts.
/// Rebuild with two independent dummy ARM images. The old development bundle
/// must not pass today's installer checks. No device is involved.
#[test]
fn local_build_replaces_obsolete_development_bundle() -> Result<()> {
    let archive = root().join("station/recordings/paired-AK1EgZ/bundle");
    if !archive.exists()
        || BASE != "/data/.local-air"
        || ROOT != "/data/.local-air/appliance"
        || UPDATES != BASE
    {
        return Ok(());
    }
    let inspect =
        |dir: &Path| upgrade::run("inspect", Some(dir.to_owned()), None, None, None, None);
    assert!(inspect(&archive).is_err());
    let tmp = tempfile::tempdir()?;
    let original = archive.join("original");
    let out = tmp.path().join("release");
    let station = tmp.path().join("collector");
    let display = tmp.path().join("display");
    let mut bytes = arm_panel();
    bytes.extend(b" wifi.lock clock_available wifi.pending wifi.json indices");
    fs::write(&display, &bytes)?;
    bytes.extend(b" --appliance-pm25-off panel.version LOCAL_AIR_RTC_FAILED");
    fs::write(&station, &bytes)?;
    upgrade::run(
        "build",
        Some(out.clone()),
        Some(original),
        Some(station.clone()),
        Some(display.clone()),
        None,
    )?;
    for (file, name) in [(station, "air-service"), (display, "air-display")] {
        assert_eq!(sha(&file)?, sha(out.join(name))?);
        fs::write(file, "later build")?;
    }
    inspect(&out)?;
    for name in FILES.into_iter().chain(["switch"]) {
        let file = out.join(name);
        let saved = fs::read(&file)?;
        fs::write(&file, [saved.as_slice(), b"\n# changed\n"].concat())?;
        assert!(inspect(&out).is_err(), "accepted modified {name}");
        fs::write(&file, saved)?;
    }
    inspect(&out)
}

#[test]
fn pair_replaces_only_a_verified_pending_panel() -> Result<()> {
    let tmp = fixture()?;
    let pending = promote::destination();
    let stage = upgrade::destination();
    let (old, version) = promotion(&tmp.path().join("trial"), "trial")?;
    let live = format!("cd {ROOT}\ntest launcher -ef {START}\n");
    promote::upload(&old, &live, &version, SPACE, None)?;
    fs::remove_file(local(START))?;
    fs::hard_link(local(&pending).join("switch"), local(START))?;
    let station = local(ROOT).join("air-service");
    let inode = fs::metadata(&station)?.ino();
    let panel = local(&pending).join("next/air-display");
    let bundle = assemble(&tmp.path().join("pair"), "pair")?;
    let previous = promote::Replacement {
        armed: upgrade::pending_preflight(WORK, "absent"),
        old,
        size: 5,
    };
    let replace = || upgrade::upload(WORK, &bundle, SPACE, Some((&previous, "absent")));
    checked(&previous.armed)?;
    checked(previous.replaceable(SPACE)?)?;
    // No credit for the running collector, other panel links, or a bad copy.
    assert!(checked(previous.replaceable(50000)?).is_err());
    let link = tmp.path().join("link");
    fs::hard_link(&panel, &link)?;
    assert!(replace().is_err());
    fs::remove_file(link)?;
    tamper(panel.clone(), &previous.replaceable(SPACE)?)?;
    PARTIAL.with(|v| v.set(true));
    assert!(replace().is_err());
    let original = fs::read(&bundle.files[2])?;
    fs::write(&bundle.files[2], "corrupt")?;
    assert!(replace().is_err());
    fs::write(&bundle.files[2], original)?;
    fs::create_dir(local(&stage))?;
    assert!(replace().is_err());
    fs::remove_dir(local(&stage))?;
    assert_eq!(read(&panel), "trial");
    assert_eq!(read(local(START)), read(local(&pending).join("switch")));
    replace()?;
    checked(bundle.staged(&stage)?)?;
    assert!(!local(&pending).exists());
    assert_eq!(read(local(START)), "launcher");
    assert_eq!(fs::metadata(&station)?.ino(), inode);
    assert_ne!(
        fs::metadata(local(&stage).join("next/air-service"))?.ino(),
        inode
    );
    assert_eq!(read(station), "station");
    assert_eq!(read(local(ROOT).join("air-display")), "old");
    assert_eq!(read(local(&stage).join("next/air-display")), "pair");
    Ok(())
}

#[test]
fn failed_flash_copy_keeps_bootable_base() -> Result<()> {
    let tmp = fixture()?;
    let pending = promote::destination();
    let (old, version) = promotion(&tmp.path().join("trial"), "trial")?;
    let live = format!("cd {ROOT}\ntest launcher -ef {START}\n");
    promote::upload(&old, &live, &version, SPACE, None)?;
    fs::remove_file(local(START))?;
    fs::hard_link(local(&pending).join("switch"), local(START))?;
    let bundle = assemble(&tmp.path().join("pair"), "pair")?;
    let previous = promote::Replacement {
        armed: upgrade::pending_preflight(WORK, "absent"),
        old,
        size: 5,
    };
    FAIL_COPY.with(|v| v.set(true));
    let err = upgrade::upload(WORK, &bundle, SPACE, Some((&previous, "absent"))).unwrap_err();
    assert!(err.to_string().contains("after disarming"));
    checked(&live)?;
    assert!(!local(&upgrade::destination()).exists());
    assert_eq!(read(local(ROOT).join("air-service")), "station");
    assert_eq!(read(local(ROOT).join("air-display")), "old");
    Ok(())
}

fn usb_fixture() -> Result<(tempfile::TempDir, upgrade::Bundle)> {
    let tmp = fixture()?;
    let base = tmp.path();
    fs::remove_dir_all(local(CONTROL))?;
    fs::remove_dir_all(local(BASE))?;
    fs::remove_file(local(START))?;
    fs::write(local(START), OEM)?;
    fs::create_dir_all(base.join("battery"))?;
    fs::write(base.join("battery/status"), "Charging\n")?;
    fs::write(base.join("battery/capacity"), "90\n")?;
    fs::write(base.join("font"), "font")?;
    fs::write(base.join("mounts"), "tmpfs /tmp tmpfs rw 0 0\n")?;
    for (name, data) in [
        ("/data/etc/setting.ini", "co2_type=2\npm25_enabled=true\n"),
        ("/data/bin/SnowApp", "vendor app"),
        ("/data/etc/serial_flag", ""),
    ] {
        fs::create_dir_all(local(name).parent().unwrap())?;
        fs::write(local(name), data)?;
    }
    let package = assemble(&base.join("package"), "new panel")?;
    let files = &package.files;
    // A readable SQLite schema alone does not mean the board was provisioned.
    fs::write(
        &files[1],
        format!(
            r#"#!/bin/sh
case "$1" in
 --setup-station)
    db={0}
    if test ! -s "$db" || grep -qx schema "$db"; then echo initialized >"$db"; fi ;;
 --device-history) test -s {0} ;;
 *) exit 1 ;;
esac
"#,
            local(HISTORY).display()
        ),
    )?;
    let mut manifest = String::new();
    for (file, name) in files[..4].iter().zip(FILES) {
        manifest += &format!("{}  {name}\n", sha(file)?);
    }
    fs::write(&files[4], manifest)?;
    Ok((tmp, package))
}

#[test]
fn usb_scd30_requires_matching_driver_before_staging() -> Result<()> {
    let (tmp, package) = usb_fixture()?;
    let expected = digest(OEM.as_bytes());
    let stage = || usb::stage(&package.files, &expected, true);
    let setting = local("/data/etc/setting.ini");
    let dir = tmp.path().join("scd");
    fs::create_dir(&dir)?;
    fs::write(&setting, "co2_type=1")?;
    fs::write(dir.join("name"), "co2_scd30")?;
    for attr in [
        "co2",
        "ready_status",
        "read_data",
        "set_interval",
        "triggle_measure",
    ] {
        assert!(stage().is_err());
        assert!(!local(ROOT).exists());
        fs::write(dir.join(format!("scd30_{attr}")), "")?;
    }
    for bad in ["co2_type=2", "co2_type=1\nco2_type=2", "co2_type=3", ""] {
        fs::write(&setting, bad)?;
        assert!(stage().is_err());
        assert_eq!(read(local(START)), OEM);
    }
    fs::write(&setting, "co2_type=1")?;
    stage()?;
    assert_eq!(read(local(START)), read(&package.files[5]));
    Ok(())
}

#[test]
fn usb_retries_incomplete_station_setup_before_arming() -> Result<()> {
    for partial in ["", "schema"] {
        let (_tmp, package) = usb_fixture()?;
        let expected = digest(OEM.as_bytes());
        let stage = |install| usb::stage(&package.files, &expected, install);
        // Lose USB just after the verified programs have been published.
        LOSE_REPLY.with(|v| v.set(Some("mv \"$incoming\"")));
        assert!(stage(true).is_err());
        assert!(OFFLINE.with(|v| v.replace(false)));
        assert_eq!(read(local(START)), OEM);
        fs::write(local(HISTORY), partial)?;
        let other = local(BASE).join("other");
        fs::hard_link(local(HISTORY), &other)?;
        assert!(stage(false).is_err());
        assert!(stage(true).is_err());
        assert_eq!(read(&other), partial);
        assert_eq!(read(local(START)), OEM);
        fs::remove_file(other)?;
        stage(false)?;
        assert_eq!(read(local(HISTORY)), partial);
        assert_eq!(read(local(START)), OEM);
        stage(true)?;
        assert_eq!(read(local(HISTORY)), "initialized\n");
        assert_eq!(read(local(START)), read(&package.files[5]));
    }
    Ok(())
}

#[test]
fn usb_trial_and_host_rollback() -> Result<()> {
    let (tmp, package) = usb_fixture()?;
    let base = tmp.path();
    let files = &package.files;
    let expected = digest(OEM.as_bytes());
    let host = base.join("USB backups").join("this-device");
    let saved = host.join("start.sh");
    let install = || usb::stage(files, &expected, true);
    usb::stage(files, &expected, false)?;
    assert!(!local(BASE).exists());
    assert!(!host.exists());
    usb::backup(&host, &files[0], &expected)?;
    assert_eq!(fs::metadata(&saved)?.mode() & 0o777, 0o600);
    LOW.with(|v| v.set(true));
    assert!(install().is_err());
    LOW.with(|v| v.set(false));
    PARTIAL.with(|v| v.set(true));
    assert!(install().is_err());
    assert_eq!(read(local(START)), OEM);
    assert!(!local(ROOT).exists());
    install()?;
    assert_eq!(read(local(HISTORY)), "initialized\n");
    assert!(!local(ROOT).join("keep").exists());
    assert_eq!(read(local(START)), read(&files[5]));
    assert!(install().is_err());
    fs::write(&saved, "damaged")?;
    assert!(usb::backup(&host, &files[0], &expected).is_err());
    assert_eq!(read(&saved), "damaged");
    assert!(usb::rollback(&host, &expected).is_err());
    fs::write(&saved, OEM)?;
    fs::write(local(HISTORY), "user history")?;

    // The trial launcher restores the OEM file before starting either process.
    fs::remove_file(local(START))?;
    fs::copy(local(ROOT).join("original"), local(START))?;
    fs::create_dir(local(CONTROL))?;
    fs::write(local(CONTROL).join("session"), WORK)?;
    fs::write(local(CONTROL).join("ready"), "20")?;
    fs::write(local(WORK).join("pair.health"), "cycle=22 displayed=22\n")?;
    fs::write(local(WORK).join("next.health"), "cycle=25 displayed=22\n")?;
    assert!(usb::confirm_trial(files, WORK).is_err());
    assert_eq!(read(local(START)), OEM);
    assert!(!local(ROOT).join("keep").exists());
    fs::write(local(WORK).join("next.health"), "cycle=26 displayed=26\n")?;
    FAULT_AFTER.with(|v| v.set(Some((": >keep", "exit 1"))));
    assert!(usb::confirm_trial(files, WORK).is_err());
    assert!(FAULT_AFTER.with(Cell::get).is_none());
    assert_eq!(read(local(START)), OEM);
    assert!(!local(ROOT).join("keep").exists());
    fs::write(local(WORK).join("next.health"), "cycle=29 displayed=29\n")?;
    usb::confirm_trial(files, WORK)?;
    assert!(local(ROOT).join("keep").is_file());
    assert_eq!(read(local(START)), read(&files[5]));
    assert!(usb::confirm_trial(files, WORK).is_err());
    fs::remove_file(local(ROOT).join("original"))?;
    PARTIAL.with(|v| v.set(true));
    assert!(usb::rollback(&host, &expected).is_err());
    assert_eq!(read(local(START)), read(&files[5]));
    assert!(!local(WORK).join("return.request").exists());
    usb::rollback(&host, &expected)?;
    assert!(local(WORK).join("return.request").is_file());
    assert!(!local(ROOT).join("keep").exists());
    assert_eq!(read(local(START)), OEM);
    assert_eq!(read(local(HISTORY)), "user history");
    assert_eq!(read(local("/data/bin/SnowApp")), "vendor app");
    Ok(())
}

#[test]
fn usb_disconnect_during_install_and_restore() -> Result<()> {
    let (tmp, package) = usb_fixture()?;
    let files = &package.files;
    let host = tmp.path().join("USB backups/this-device");
    let expected = digest(OEM.as_bytes());
    usb::backup(&host, &files[0], &expected)?;
    let install = || usb::stage(files, &expected, true);
    let reconnect = || assert!(OFFLINE.with(|v| v.replace(false)));

    fs::write(tmp.path().join("mounts"), "/dev/disk /tmp ext4 rw 0 0\n")?;
    assert!(usb::stage(files, &expected, false).is_err());
    assert!(install().is_err());
    fs::write(tmp.path().join("mounts"), "tmpfs /tmp tmpfs rw 0 0\n")?;
    fs::write(tmp.path().join("memory"), "MemFree: 0 kB\n")?;
    assert!(install().is_err());
    fs::write(tmp.path().join("memory"), "MemFree: 60000 kB\n")?;
    UNPLUG_ON_PUSH.with(|v| v.set(true));
    assert!(install().is_err());
    reconnect();
    assert_eq!(read(local(START)), OEM);
    assert!(!local(BASE).exists(), "partial USB upload reached flash");
    assert!(!local(HISTORY).exists());

    FAULT_AFTER.with(|v| v.set(Some(("cd \"$incoming\"", "echo corrupt >air-display"))));
    assert!(install().is_err());
    assert!(FAULT_AFTER.with(Cell::get).is_none());
    assert!(!local(ROOT).exists());
    assert_eq!(fs::read_dir(local(BASE))?.count(), 0);
    assert_eq!(read(local(START)), OEM);

    // The next attempt reuses the verified directory, without another push.
    LOSE_REPLY.with(|v| v.set(Some("mv \"$incoming\"")));
    assert!(install().is_err());
    reconnect();
    let panel = local(ROOT).join("air-display");
    let inode = fs::metadata(&panel)?.ino();
    assert_eq!(read(local(START)), OEM);
    assert!(!local(HISTORY).exists());
    usb::stage(files, &expected, false)?;

    // An acknowledged file transfer can be followed by a lost commit reply.
    LOSE_REPLY.with(|v| v.set(Some("mv -f pending.$$")));
    assert!(install().is_err());
    reconnect();
    assert_eq!(fs::metadata(&panel)?.ino(), inode);
    assert_eq!(read(local(START)), read(&files[5]));
    assert!(install().is_err());
    fs::write(local(HISTORY), "measurements")?;
    let entries = || {
        fs::read_dir(local(START).parent().unwrap())
            .unwrap()
            .count()
    };
    let original_count = entries();
    UNPLUG_ON_PUSH.with(|v| v.set(true));
    assert!(usb::rollback(&host, &expected).is_err());
    reconnect();
    assert_eq!(
        entries(),
        original_count,
        "restore upload leaked a flash file"
    );
    assert_eq!(read(local(START)), read(&files[5]));

    LOSE_REPLY.with(|v| v.set(Some("mv -f \"$restore\"")));
    assert!(usb::rollback(&host, &expected).is_err());
    reconnect();
    assert_eq!(read(local(START)), OEM);
    usb::rollback(&host, &expected)?;
    assert_eq!(entries(), original_count);
    assert_eq!(read(local(HISTORY)), "measurements");
    assert_eq!(read(host.join("start.sh")), OEM);
    install()?;
    assert_eq!(read(local(HISTORY)), "measurements");
    Ok(())
}

#[test]
fn old_panel_and_retained_pair_are_not_new_candidates() -> Result<()> {
    let _fixture = fixture()?;
    let old = releases::PREVIOUS.panel();
    let pair = releases::PREVIOUS.pair();
    fs::create_dir_all(local(&old).join("next"))?;
    fs::create_dir_all(local(&pair).join("previous"))?;
    assert!(!local(&promote::destination()).exists());
    assert!(!local(&upgrade::destination()).exists());
    for stage in [promote::destination(), upgrade::destination()] {
        let report = checked(releases::stage_report(&stage))?;
        assert!(report.contains(&format!("legacy={}/next", old.rsplit('/').next().unwrap())));
        assert!(report.contains(&format!(
            "retained={}/previous",
            pair.rsplit('/').next().unwrap()
        )));
        assert!(report.contains("staged=no"));
        releases::check_capacity(&stage, 49_999)?;
        let message = releases::check_capacity(&stage, 50_000)
            .unwrap_err()
            .to_string();
        assert!(message.contains("short by 1 KiB"), "{message}");
        assert!(!local(&stage).exists());
        fs::create_dir(local(&stage))?;
        assert!(releases::check_capacity(&stage, 1).is_err());
    }
    Ok(())
}

#[test]
fn status_follows_the_boot_link_even_if_other_slots_exist() -> Result<()> {
    let _fixture = fixture()?;
    let panel = promote::destination();
    let pair = upgrade::destination();
    let old_pair = releases::PREVIOUS.pair();
    let old_panel = releases::PREVIOUS.panel();
    fs::create_dir_all(local(&old_panel).join("next"))?;
    fs::create_dir_all(local(&old_pair).join("previous"))?;
    for stage in [&panel, &pair] {
        let report = checked(releases::stage_report(stage))?;
        assert!(
            report.starts_with("next=appliance\nstaged=no\n"),
            "{report}"
        );
    }
    for (stage, kind) in [
        (&pair, "upgrade"),
        (&panel, "promotion"),
        (&old_pair, "upgrade"),
        (&old_panel, "promotion"),
    ] {
        fs::create_dir_all(local(stage))?;
        let switch = local(stage).join("switch");
        fs::write(&switch, "switch")?;
        fs::remove_file(local(START))?;
        fs::hard_link(&switch, local(START))?;
        for slot in [&panel, &pair] {
            let report = checked(releases::stage_report(slot))?;
            assert!(report.starts_with(&format!("next={kind}\n")), "{report}");
        }
    }
    fs::remove_file(local(START))?;
    fs::write(local(START), "unidentified")?;
    assert!(checked(releases::boot_status()).is_err());
    Ok(())
}

fn leftovers() -> Vec<String> {
    fs::read_dir(local(UPDATES))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains('.'))
        .collect()
}
#[test]
fn pair_upload_leaves_no_flash_copy_or_cleans_it() -> Result<()> {
    let tmp = fixture()?;
    let bundle = assemble(&tmp.path().join("bundle"), "new")?;
    let stage = upgrade::destination();
    // A failed flash copy removes its partial directory on the CGS1 itself.
    FAULT_AFTER.with(|v| v.set(Some(("trap 'exit 1' 1 2 15", "false"))));
    assert!(upgrade::upload(WORK, &bundle, SPACE, None).is_err());
    assert!(leftovers().is_empty(), "{:?}", leftovers());
    assert!(!local(&stage).exists());
    assert!(fs::read_dir(local("/tmp"))?.all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with("pair-refresh.")));
    // USB lost after the copy: the incoming copy stays, status reports it,
    // and cleanup removes it once the cable is back.
    LOSE_REPLY.with(|v| v.set(Some("mkdir -m 700")));
    assert!(upgrade::upload(WORK, &bundle, SPACE, None).is_err());
    OFFLINE.with(|v| v.set(false));
    assert_eq!(
        leftovers(),
        [format!("{}.incoming", stage.rsplit('/').next().unwrap())]
    );
    assert!(checked(releases::stage_report(&stage))?.contains("leftover="));
    assert!(releases::check_capacity(&stage, SPACE).is_ok());
    releases::cleanup()?;
    assert!(leftovers().is_empty());
    // The RAM copy of the disconnected attempt expires at reboot.
    upgrade::upload(WORK, &bundle, SPACE, None)?;
    checked(bundle.staged(&stage)?)?;
    assert!(leftovers().is_empty());
    Ok(())
}
#[test]
fn cleanup_keeps_unknown_files_and_armed_switches() -> Result<()> {
    let _tmp = fixture()?;
    let odd = local(&format!("{}.Ab12Cd", promote::destination()));
    fs::create_dir(&odd)?;
    fs::write(odd.join("notes"), "")?;
    assert!(releases::cleanup().is_err());
    assert!(odd.join("notes").exists());
    fs::remove_file(odd.join("notes"))?;
    fs::write(odd.join("switch"), "")?;
    fs::remove_file(local(START))?;
    fs::hard_link(odd.join("switch"), local(START))?;
    assert!(releases::cleanup().is_err());
    assert!(odd.join("switch").exists());
    Ok(())
}
#[test]
fn cancel_without_a_running_station() -> Result<()> {
    let _tmp = fixture()?;
    let stage = local(&promote::destination());
    fs::create_dir(&stage)?;
    fs::write(stage.join("switch"), "switch")?;
    assert!(releases::disarm("panel").is_err());
    fs::remove_file(local(START))?;
    fs::hard_link(stage.join("switch"), local(START))?;
    // A degraded station: no ready marker, no session.
    fs::remove_dir_all(local(CONTROL))?;
    assert!(releases::disarm("pair").is_err());
    fs::write(local(ROOT).join("air-display"), "corrupt")?;
    assert!(releases::disarm("panel").is_err());
    fs::write(local(ROOT).join("air-display"), "old")?;
    let launcher = local(ROOT).join("launcher");
    fs::write(&launcher, "corrupt")?;
    assert!(releases::disarm("panel").is_err());
    fs::write(&launcher, "launcher")?;
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o600))?;
    assert!(releases::disarm("panel").is_err());
    assert_eq!(read(local(START)), "switch");
    executable(&launcher)?;
    releases::disarm("panel")?;
    assert_eq!(read(local(START)), "launcher");
    assert!(stage.join("switch").exists());
    Ok(())
}
fn retained(stage: &Path) -> Result<()> {
    let previous = stage.join("previous");
    fs::create_dir_all(previous.join("panels/abc"))?;
    for name in FILES.iter().chain(&["keep"]) {
        fs::copy(local(ROOT).join(name), previous.join(name))?;
    }
    fs::write(stage.join("switch"), "switch")?;
    fs::write(stage.join("original"), OEM)?;
    Ok(())
}
#[test]
fn prune_retained_base_only_when_nothing_is_armed() -> Result<()> {
    let _tmp = fixture()?;
    let old = local(&releases::PREVIOUS.pair());
    let armed = local(&releases::PREVIOUS.panel());
    retained(&old)?;
    retained(&armed)?;
    fs::create_dir(armed.join("next"))?;
    fs::remove_file(local(START))?;
    fs::hard_link(old.join("switch"), local(START))?;
    assert!(releases::prune().is_err());
    assert!(old.exists());
    fs::remove_file(local(START))?;
    fs::hard_link(local(ROOT).join("launcher"), local(START))?;
    releases::prune()?;
    assert!(!old.exists());
    assert!(armed.join("previous").exists() && armed.join("next").exists());
    Ok(())
}
fn flash_trial(base: &Path) -> Result<PathBuf> {
    let dir = base.join("panels").join(digest(b"trial"));
    fs::create_dir_all(&dir)?;
    let file = dir.join("air-display");
    fs::write(&file, "trial")?;
    Ok(file)
}

#[test]
fn prune_checks_whole_stage_before_removing_flash_trials() -> Result<()> {
    let _tmp = fixture()?;
    let stage = local(&promote::destination());
    retained(&stage)?;
    let previous = stage.join("previous");
    let panel = flash_trial(&previous)?;
    let launcher = local(ROOT).join("launcher");
    fs::write(&launcher, "broken")?;
    assert!(releases::prune().is_err());
    assert_eq!(read(previous.join("launcher")), "launcher");
    fs::write(&launcher, "launcher")?;
    for extra in [
        stage.join("notes"),
        previous.join("restore.notes"),
        panel.with_file_name(".notes"),
    ] {
        fs::write(&extra, "keep me")?;
        assert!(releases::prune().is_err());
        assert_eq!(read(&extra), "keep me");
        assert_eq!(read(&panel), "trial");
        assert_eq!(read(previous.join("launcher")), "launcher");
        fs::remove_file(extra)?;
    }
    fs::write(&panel, "unrelated")?;
    assert!(releases::prune().is_err());
    assert_eq!(read(&panel), "unrelated");
    fs::write(&panel, "trial")?;
    releases::prune()?;
    assert!(!stage.exists());
    Ok(())
}

#[test]
fn prune_after_switch_before_updating_host_pins() -> Result<()> {
    let _tmp = fixture()?;
    let stage = local(&releases::PREVIOUS.panel());
    retained(&stage)?;
    let base = local(ROOT);
    fs::write(base.join("launcher"), "new launcher")?;
    let hook = make_switch(
        &base,
        &releases::PREVIOUS.panel(),
        releases::PREVIOUS.manifest,
        releases::PREVIOUS.launcher,
    )?;
    fs::rename(hook, stage.join("switch"))?;
    fs::write(base.join("launcher"), "changed after switch")?;
    assert!(releases::prune().is_err());
    assert!(stage.join("previous/launcher").is_file());
    fs::write(base.join("launcher"), "new launcher")?;
    releases::prune()?;
    assert!(!stage.exists());
    Ok(())
}

#[test]
fn recover_base_after_interrupted_switch() -> Result<()> {
    let _tmp = fixture()?;
    let stage = local(&upgrade::destination());
    retained(&stage)?;
    fs::remove_dir(stage.join("previous/panels/abc"))?;
    fs::remove_dir(stage.join("previous/panels"))?;
    fs::create_dir(stage.join("next"))?;
    fs::remove_dir_all(local(CONTROL))?;
    // Still running from the base: nothing to recover.
    assert!(releases::recover().is_err());
    fs::remove_file(local(START))?;
    fs::write(local(START), OEM)?;
    fs::rename(local(ROOT), tmp_aside())?;
    releases::recover()?;
    assert_eq!(read(local(ROOT).join("air-display")), "old");
    assert!(!stage.join("previous").exists());
    assert!(releases::recover().is_err());
    Ok(())
}
fn tmp_aside() -> PathBuf {
    local("/aside")
}
#[test]
fn usb_install_updates_a_base_and_keeps_history() -> Result<()> {
    let (tmp, package) = usb_fixture()?;
    let expected = digest(OEM.as_bytes());
    usb::stage(&package.files, &expected, true)?;
    fs::write(local(HISTORY), "user history")?;
    // Back to OEM startup, as after local-air rollback.
    fs::remove_file(local(START))?;
    fs::write(local(START), OEM)?;
    let newer = tmp.path().join("newer");
    fs::create_dir(&newer)?;
    let files: Vec<PathBuf> = package
        .files
        .iter()
        .map(|f| newer.join(f.file_name().unwrap()))
        .collect();
    for (from, to) in package.files.iter().zip(&files) {
        fs::copy(from, to)?;
    }
    fs::write(&files[2], "newer panel")?;
    let mut manifest = String::new();
    for (file, name) in files[..4].iter().zip(FILES) {
        manifest += &format!("{}  {name}\n", sha(file)?);
    }
    fs::write(&files[4], manifest)?;
    // Autostart enabled: refuse, the running base must not change.
    fs::write(local(ROOT).join("keep"), "")?;
    assert!(usb::stage(&files, &expected, true).is_err());
    fs::remove_file(local(ROOT).join("keep"))?;
    // Power loss between the two renames: no base, the old one set aside.
    let aside = local(&format!("{BASE}/.usb-previous"));
    fs::rename(local(ROOT), &aside)?;
    usb::stage(&files, &expected, true)?;
    assert!(!aside.exists());
    assert_eq!(read(local(ROOT).join("air-display")), "newer panel");
    assert_eq!(read(local(HISTORY)), "user history");
    assert_eq!(read(local(START)), read(&files[5]));
    // A regular update of a stopped base with a trial panel on flash.
    flash_trial(&local(ROOT))?;
    fs::remove_file(local(START))?;
    fs::write(local(START), OEM)?;
    usb::stage(&package.files, &expected, true)?;
    assert!(!aside.exists());
    assert_eq!(read(local(ROOT).join("air-display")), "new panel");
    assert_eq!(read(local(HISTORY)), "user history");
    Ok(())
}
#[test]
fn usb_install_frees_what_an_interrupted_one_left() -> Result<()> {
    let (_tmp, package) = usb_fixture()?;
    let expected = digest(OEM.as_bytes());
    let stage = |install| usb::stage(&package.files, &expected, install);
    let base = local(BASE);
    let ota = base.join("ota");
    let partial = base.join(".usb.a1B2c3");
    let strange = base.join(".usb.strange"); // not a name mktemp makes
    let litter = || -> Result<()> {
        for dir in [&partial, &strange, &base.join(".usb-previous")] {
            fs::create_dir_all(dir)?;
            fs::write(dir.join("air-display"), vec![b'x'; 256 * 1024])?;
        }
        for slot in ["ready", "previous", "incoming", "trash", ".usb-next"] {
            fs::create_dir_all(ota.join(slot))?;
            fs::write(ota.join(slot).join("air-service"), "stale")?;
        }
        fs::write(ota.join("result"), "installed 7\n")?;
        fs::set_permissions(&base, fs::Permissions::from_mode(0o700))?;
        Ok(())
    };
    litter()?;
    fs::remove_dir_all(&strange)?;
    TIGHT.with(|v| v.set(true));
    // The check counts the leftovers as free and leaves them alone.
    stage(false)?;
    assert!(partial.exists() && ota.join("ready").exists());
    // Nothing is removed while something of ours starts the CGS1.
    fs::write(local(START), "other startup")?;
    assert!(stage(true).is_err());
    assert!(partial.exists() && ota.join("ready").exists());
    fs::write(local(START), OEM)?;
    stage(true)?;
    let names = |dir: &Path| -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(&ota), ["result"]);
    assert!(!names(&base).iter().any(|name| name.starts_with(".usb")));
    assert_eq!(read(local(START)), read(&package.files[5]));

    // The same release again, after its old programs were set aside.
    fs::remove_file(local(START))?;
    fs::write(local(START), OEM)?;
    litter()?;
    fs::remove_dir_all(&strange)?;
    fs::write(partial.join("notes"), "keep me")?;
    TIGHT.with(|v| v.set(false));
    stage(true)?;
    assert_eq!(names(&partial), ["notes"]);
    assert!(!base.join(".usb-previous").exists());
    litter()?;
    fs::remove_file(local(START))?;
    fs::write(local(START), OEM)?;
    stage(true)?;
    assert!(strange.join("air-display").exists());
    Ok(())
}

#[test]
fn usb_leaves_unexpected_aside_intact() -> Result<()> {
    let (_tmp, package) = usb_fixture()?;
    let expected = digest(OEM.as_bytes());
    let aside = local(BASE).join(".usb-previous");
    let panel = flash_trial(&aside)?;
    fs::set_permissions(local(BASE), fs::Permissions::from_mode(0o700))?;
    fs::write(aside.join("launcher"), "old launcher")?;
    fs::write(aside.join("notes"), "keep me")?;
    assert!(usb::stage(&package.files, &expected, true).is_err());
    assert_eq!(read(aside.join("notes")), "keep me");
    assert_eq!(read(aside.join("launcher")), "old launcher");
    assert_eq!(read(&panel), "trial");
    assert_eq!(read(local(START)), OEM);
    fs::remove_file(aside.join("notes"))?;
    usb::stage(&package.files, &expected, true)?;
    assert!(!aside.exists());
    Ok(())
}

#[test]
fn profile_schema_markers() -> Result<()> {
    assert_eq!(profile_schema(b"old build")?, 1);
    assert_eq!(profile_schema(b"x LOCAL_AIR_MQTT_PROFILE_SCHEMA_2 y")?, 2);
    assert!(
        profile_schema(b"LOCAL_AIR_MQTT_PROFILE_SCHEMA_2 LOCAL_AIR_MQTT_PROFILE_SCHEMA_3").is_err()
    );
    assert!(profile_schema(b"LOCAL_AIR_MQTT_PROFILE_SCHEMA_").is_err());
    assert_eq!(mqtt_profile_schema_number(), 1);
    Ok(())
}
fn mqtt_profile_schema_number() -> u32 {
    profile_schema(b"LOCAL_AIR_MQTT_PROFILE_SCHEMA_1").unwrap()
}
#[test]
fn usb_rollback_disarms_a_switch_without_a_session() -> Result<()> {
    let (tmp, package) = usb_fixture()?;
    let expected = digest(OEM.as_bytes());
    let host = tmp.path().join("USB backups").join("this-device");
    usb::backup(&host, &package.files[0], &expected)?;
    usb::stage(&package.files, &expected, true)?;
    for stage in [
        upgrade::destination(),
        releases::PREVIOUS.pair(),
        promote::destination(),
        releases::PREVIOUS.panel(),
    ] {
        let dir = local(&stage);
        fs::create_dir_all(dir.join("next"))?;
        fs::write(dir.join("switch"), "switch")?;
        fs::remove_file(local(START))?;
        fs::hard_link(dir.join("switch"), local(START))?;
        // The switch exited at boot: no session, start.sh still linked to it.
        usb::rollback(&host, &expected)?;
        assert_eq!(read(local(START)), OEM, "{stage}");
        assert!(dir.join("next").is_dir() && dir.join("switch").is_file());
        fs::remove_dir_all(&dir)?;
    }
    // An unknown link is never replaced.
    let stray = local(&format!("{UPDATES}/stray"));
    fs::create_dir_all(&stray)?;
    fs::write(stray.join("switch"), "switch")?;
    fs::remove_file(local(START))?;
    fs::hard_link(stray.join("switch"), local(START))?;
    assert!(usb::rollback(&host, &expected).is_err());
    assert_eq!(read(local(START)), "switch");
    // With a live session, a pending panel needs the full promotion checks.
    fs::create_dir_all(local(CONTROL))?;
    fs::write(local(CONTROL).join("session"), WORK)?;
    let panel = local(&promote::destination());
    fs::create_dir_all(&panel)?;
    fs::write(panel.join("switch"), "switch")?;
    fs::remove_file(local(START))?;
    fs::hard_link(panel.join("switch"), local(START))?;
    assert!(usb::rollback(&host, &expected).is_err());
    assert_eq!(read(local(START)), "switch");
    Ok(())
}
#[test]
fn pins_report_needs_a_verified_booted_base() -> Result<()> {
    let _tmp = fixture()?;
    releases::pins()?;
    fs::write(local(ROOT).join("air-display"), "corrupt")?;
    assert!(releases::pins().is_err());
    fs::write(local(ROOT).join("air-display"), "old")?;
    fs::remove_file(local(START))?;
    fs::write(local(START), OEM)?;
    assert!(releases::pins().is_err());
    Ok(())
}

#[test]
fn restore_pins_the_oem_file_and_refuses_a_link() -> Result<()> {
    let _tmp = fixture()?;
    let original = local(ROOT).join("original");
    // A symlink with the right bytes behind it is still refused.
    fs::rename(&original, local(ROOT).join("oem.real"))?;
    std::os::unix::fs::symlink("oem.real", &original)?;
    assert!(restore().is_err());
    assert_eq!(read(local(START)), "launcher");
    assert!(local(ROOT).join("keep").exists());

    fs::remove_file(&original)?;
    fs::rename(local(ROOT).join("oem.real"), &original)?;
    restore()?;
    assert_eq!(read(local(START)), OEM);
    assert!(!local(ROOT).join("keep").exists());
    assert!(local(WORK).join("return.request").exists());
    let leftovers = fs::read_dir(local(ROOT))?
        .filter(|e| {
            e.as_ref()
                .is_ok_and(|e| e.file_name().to_string_lossy().starts_with("restore."))
        })
        .count();
    assert_eq!(leftovers, 0);
    Ok(())
}

#[test]
fn ota_usb_bootstrap_retry_and_original_startup_return() -> Result<()> {
    let dir = fixture()?;
    let key = [42; 32];
    let (dispatcher, watch) = crate::ota::scripts(&key, ORIGINAL)?;
    let files = ["dispatcher", "watch", "public.key"].map(|n| dir.path().join(n));
    fs::write(&files[0], dispatcher)?;
    fs::write(&files[1], watch)?;
    fs::write(&files[2], key)?;
    let profile = local(ROOT);
    let backup = dir.path().join("backup").join("device");
    usb::backup(&backup, &profile.join("original"), &digest(OEM.as_bytes()))?;
    fs::write(local(HISTORY), "history")?;
    let check = format!("cd {ROOT}\ntest launcher -ef {START}\n");
    let enable = || crate::ota::send(&files, WORK, releases::CURRENT.manifest, &check);
    PARTIAL.with(|v| v.set(true));
    assert!(enable().is_err());
    assert_eq!(read(local(START)), "launcher");
    LOSE_REPLY.with(|v| v.set(Some("mv -f pending /data/etc/init.d/start.sh")));
    assert!(enable().is_err());
    assert!(OFFLINE.with(|v| v.replace(false)));
    assert_eq!(read(local(START)), read(&files[0]));
    assert_eq!(fs::read(local(BASE).join("ota/public.key"))?, key);
    assert!(enable().is_err());
    usb::rollback(&backup, &digest(OEM.as_bytes()))?;
    assert_eq!(read(local(START)), OEM);
    assert_eq!(read(local(HISTORY)), "history");
    Ok(())
}

#[test]
fn ota_startup_scripts_change_without_an_unbootable_moment() -> Result<()> {
    let boots = |new: &str| {
        // Either the launcher, or a dispatcher together with the exact
        // supervisor it pins. Anything else would leave the stock startup.
        let start = read(local(START));
        let watch = digest(read(local(BASE).join("ota/watch")).as_bytes());
        if start == read(local(ROOT).join("launcher")) {
            return "launcher";
        }
        assert!(start.contains(&watch), "startup pins another supervisor");
        if start == new {
            "new"
        } else {
            "old"
        }
    };
    let setup = || -> Result<_> {
        let dir = fixture()?;
        let ota = local(BASE).join("ota");
        let manifest = sha(local(ROOT).join("manifest"))?;
        let launcher =
            format!("#!/bin/sh\ntest \"$(checksum \"$root/manifest\")\" = {manifest} &&\n true\n");
        fs::write(local(ROOT).join("launcher"), launcher)?;
        fs::remove_file(local(START))?;
        fs::create_dir(&ota)?;
        fs::create_dir(local("/battery"))?;
        fs::write(local("/battery/status"), "Charging\n")?;
        fs::write(local("/battery/capacity"), "77\n")?;
        let old_watch = "#!/bin/sh\n# old supervisor\n";
        let old = format!("#!/bin/sh\n# {}\n", digest(old_watch.as_bytes()));
        fs::write(ota.join("watch"), old_watch)?;
        fs::write(ota.join("dispatcher"), &old)?;
        fs::hard_link(ota.join("dispatcher"), local(START))?;
        fs::write(ota.join("original"), OEM)?;
        fs::write(ota.join("public.key"), [42; 32])?;
        fs::write(ota.join("active"), format!("{manifest}\n"))?;
        let (dispatcher, watch) = crate::ota::scripts(&[42; 32], ORIGINAL)?;
        let files = ["dispatcher", "watch"].map(|n| dir.path().join(n));
        fs::write(&files[0], &dispatcher)?;
        fs::write(&files[1], watch)?;
        let x = crate::ota::Exchange {
            files,
            old: [digest(old.as_bytes()), digest(old_watch.as_bytes())],
            key: digest(&[42; 32]),
            original: digest(OEM.as_bytes()),
        };
        Ok((dir, x, dispatcher))
    };
    let start = "mv -f start.next /data/etc/init.d/start.sh";
    for (marker, state) in [
        ("cp /tmp/air-usb", "old"),
        (
            "ln -f /data/.local-air/appliance/launcher start.next",
            "old",
        ),
        (start, "launcher"),
        ("mv -f watch.next watch", "launcher"),
        ("mv -f dispatcher.next dispatcher", "launcher"),
        ("ln -f dispatcher start.next", "launcher"),
        ("test dispatcher -ef /data/etc/init.d/start.sh", "new"),
    ] {
        let (_dir, x, new) = setup()?;
        if marker.starts_with("cp") {
            PARTIAL.with(|v| v.set(true));
        } else {
            CUT.with(|v| v.set(Some(marker)));
        }
        assert!(crate::ota::exchange(WORK, &x).is_err(), "{marker}");
        assert!(CUT.with(Cell::get).is_none(), "{marker}");
        assert_eq!(boots(&new), state, "{marker}");
        crate::ota::exchange(WORK, &x).with_context(|| marker.to_owned())?;
        assert_eq!(boots(&new), "new", "{marker}");
        let ota = local(BASE).join("ota");
        assert!(["dispatcher.next", "watch.next", "start.next"]
            .iter()
            .all(|f| !ota.join(f).exists()));
        crate::ota::exchange(WORK, &x)?;
    }
    // Nothing changes under a pending update, a low charge or unknown files.
    for (file, text) in [
        ("/data/.local-air/ota/install", "2014\n"),
        ("/data/.local-air/ota/trial", "2014\n"),
        ("/battery/capacity", "49\n"),
        ("/battery/status", "Discharging\n"),
        ("/data/.local-air/ota/watch", "unknown\n"),
        ("/data/.local-air/ota/public.key", "unknown\n"),
        ("/data/.local-air/ota/active", "unknown\n"),
        ("/data/.local-air/appliance/air-display", "damaged\n"),
    ] {
        let (_dir, x, _) = setup()?;
        fs::write(local(file), text)?;
        let before = read(local(START));
        assert!(crate::ota::exchange(WORK, &x).is_err(), "{file}");
        assert_eq!(read(local(START)), before, "{file}");
        assert!(!local(BASE).join("ota/watch.next").exists(), "{file}");
    }
    Ok(())
}
