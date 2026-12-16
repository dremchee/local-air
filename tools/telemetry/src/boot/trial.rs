//! Rehearse the exact one-shot hook before any requested guarded reboot.
use super::*;

fn write(out: &Path, name: &str, s: &str) -> Result<()> {
    create(out.join(name))?.write_all(s.as_bytes())?;
    Ok(())
}
fn hook(original: &str, panel: bool) -> Result<String> {
    let split = original
        .find("if [ ! -f $Passed_File ]")
        .context("unexpected launcher format")?;
    let (prefix, launch) = original.split_at(split);
    Ok(commands::hook(
        BOOT,
        START,
        prefix.strip_prefix("#!/bin/sh\n").unwrap_or(prefix),
        launch,
        if panel { "boot-panel" } else { "boot" },
        &commands::orphan(BOOT),
    ))
}
fn prepare(out: &Path, panel: bool) -> Result<Vec<PathBuf>> {
    let original = out.join("original");
    adb_timeout(&["pull", START, text(&original)?], 25)?;
    ensure!(sha(&original)? == ORIGINAL, "unexpected launcher revision");
    write(out, "once", &hook(&fs::read_to_string(&original)?, panel)?)?;
    write(
        out,
        "previous",
        &format!(
            "{}\n",
            adb_timeout(&["shell", "cat /proc/sys/kernel/random/boot_id"], 25)?
        ),
    )?;
    write(
        out,
        "boot-guard.sh",
        &device_paths::render(include_str!(
            "../../../../station/scripts/boot/boot-guard.sh"
        )),
    )?;
    let mut files = vec![original, out.join("previous"), out.join("boot-guard.sh")];
    for (path, feature) in [
        (
            "target/armv7-unknown-linux-musleabihf/release/local-air",
            "station.stop",
        ),
        (
            "../panel/target/armv7-unknown-linux-musleabihf/release/air-display",
            "--boot-panel",
        ),
    ]
    .into_iter()
    .take(if panel { 2 } else { 1 })
    {
        let path = Path::new(STATION).join(path);
        let bytes = fs::read(&path)?;
        ensure!(
            bytes
                .windows(feature.len())
                .any(|w| w == feature.as_bytes()),
            "rebuild {} with {feature} support",
            path.display()
        );
        device_paths::check_layout(&bytes).map_err(anyhow::Error::msg)?;
        files.push(path);
    }
    let mut manifest = create(out.join("manifest"))?;
    for f in &files {
        writeln!(
            manifest,
            "{}  {}",
            sha(f)?,
            f.file_name().context("filename")?.to_string_lossy()
        )?
    }
    ensure!(
        std::process::Command::new("sh")
            .arg("-n")
            .arg(out.join("once"))
            .status()?
            .success(),
        "invalid hook syntax"
    );
    Ok(files)
}
fn rehearse(out: &Path, panel: bool) -> Result<()> {
    let dir = adb_timeout(&["shell", "umask 077; mktemp -d /tmp/air-once.XXXXXX"], 25)?;
    ensure!(
        pattern!(r"^/tmp/air-once\.[a-zA-Z0-9]{6}$").is_match(&dir),
        "unexpected rehearsal directory"
    );
    let push = |name: &str| adb_timeout(&["push", text(&out.join(name))?, &format!("{dir}/")], 25);
    push("boot-guard.sh")?;
    let digest = sha(out.join("boot-guard.sh"))?;
    let mut scripts = vec![];
    for (mode, outcome, status) in [
        ("success", "result=0 reason=exit", ""),
        ("failure", "result=42 reason=exit", ""),
        ("stall", "reason=stalled", ""),
        ("panel-success", "result=0 reason=exit", "0"),
        ("panel-failure", "reason=panel_exited", "42"),
        ("panel-stall", "reason=panel_stalled", "137"),
        ("panel-silent", "reason=panel_stalled", "143"),
        ("worker-stall", "reason=stalled", "0"),
    ] {
        if !status.is_empty() && !panel {
            continue;
        }
        let verify = if status.is_empty() {
            String::new()
        } else {
            commands::verify(status, mode)
        };
        let script = format!("{mode}.sh");
        write(
            out,
            &script,
            &commands::hook(
                &dir,
                &format!("{dir}/start"),
                "",
                &format!("    echo returned >>{dir}/returned"),
                mode,
                "",
            ),
        )?;
        push(&script)?;
        scripts.push(script);
        let result = checked_timeout(
            commands::rehearse(&dir, &digest, mode, outcome, &verify),
            25,
        )?;
        println!("{mode} {result}");
        write(out, &format!("{mode}.log"), &format!("{result}\n"))?;
    }
    checked_timeout(format!("cd {dir} && rm start original returned guard.log station.log boot-guard.sh {} && rmdir {dir}",scripts.join(" ")),25)?;
    Ok(())
}
fn install(out: &Path, mut files: Vec<PathBuf>, panel: bool) -> Result<()> {
    let previous = fs::read_to_string(out.join("previous"))?;
    ensure!(
        pattern!(r"^[a-f0-9-]{36}$").is_match(previous.trim()),
        "invalid boot ID"
    );
    let mut bytes = 0;
    for f in &files {
        bytes += fs::metadata(f)?.len()
    }
    let space = 12288 + bytes.div_ceil(1024);
    let checks = commands::preflight(
        previous.trim(),
        START,
        ORIGINAL,
        HISTORY,
        &space.to_string(),
    );
    checked_timeout(&checks, 25)?;
    pull_history(out, "before", 25)?;
    checked_timeout(format!("{checks}umask 077; mkdir {BOOT}"), 25)?;
    files.extend([out.join("once"), out.join("manifest")]);
    let once = sha(out.join("once"))?;
    let staged = (|| -> Result<String> {
        let dest = format!("{BOOT}/");
        let mut push = vec!["push"];
        for path in &files {
            push.push(text(path)?)
        }
        push.push(&dest);
        adb_timeout(&push, 25)?;
        let stage = commands::install(
            BOOT,
            if panel { "air-display" } else { "" },
            &sha(out.join("manifest"))?,
            &once,
            START,
        );
        checked_timeout(format!("{checks}{stage}"), 25)
    })();
    // Every preflight refuses while BOOT exists, so a failed install must not
    // leave it behind. start.sh is untouched until arm, and `armed` is only a
    // second link to it.
    let result = match staged {
        Ok(result) => result,
        Err(e) => {
            let cleanup = remove_staged(&files);
            return settle(
                Err(e),
                cleanup,
                &format!("remove {BOOT} over USB before the next install"),
            );
        }
    };
    println!("{result}");
    write(out, "preflight.log", &format!("{result}\n"))?;
    let script = format!("set -e\n{checks}{}", commands::arm(BOOT, &once, START));
    ensure!(script.len() < 4096, "hook too long");
    let state = adb_timeout(&["shell", &script], 25)?;
    println!("{state}");
    ensure!(
        state.ends_with("BOOT_ONCE_ARMED"),
        "reboot was not confirmed"
    );
    Ok(())
}
fn remove_staged(files: &[PathBuf]) -> Result<String> {
    let mut names = vec!["armed"];
    for path in files {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("non-UTF-8 file name")?;
        ensure!(
            pattern!(r"^[A-Za-z0-9._-]+$").is_match(name),
            "unexpected staged file name"
        );
        names.push(name);
    }
    checked_timeout(
        format!(
            "if test -d {BOOT} && test ! -L {BOOT}; then cd {BOOT}; rm -f {}; cd /; rmdir {BOOT}; fi",
            names.join(" ")
        ),
        25,
    )
}
fn cleanup(out: &Path) -> Result<()> {
    ensure!(
        sha(out.join("original"))? == ORIGINAL,
        "unexpected original"
    );
    let panel = has_panel(out)?;
    let verify = if panel {
        pin("panel.log", &sha(out.join("panel.log"))?)
    } else {
        String::new()
    };
    let script = commands::clean(
        BOOT,
        START,
        ORIGINAL,
        [
            &sha(out.join("manifest"))?,
            &sha(out.join("guard.log"))?,
            &sha(out.join("station.log"))?,
        ],
        &verify,
        if panel { "air-display panel.log" } else { "" },
    );
    println!("{}", checked_timeout(script, 25)?);
    Ok(())
}

pub fn run(mut args: Args) -> Result<()> {
    let panel = args.flag("--panel");
    let reboot = args.flag("--reboot");
    let clean = args.path("--cleanup")?;
    args.done()?;
    if let Some(path) = clean {
        ensure!(
            !panel && !reboot,
            "--cleanup cannot be combined with other options"
        );
        return cleanup(&path);
    }
    let base = Path::new(STATION).join("recordings");
    mkdir(&base)?;
    let out = private_directory().prefix("boot-").tempdir_in(base)?.keep();
    println!("{}", out.display());
    let files = prepare(&out, panel)?;
    rehearse(&out, panel)?;
    if reboot {
        install(&out, files, panel)?
    }
    Ok(())
}

#[test]
fn hook_restores_launcher_before_trial() -> Result<()> {
    for panel in [true, false] {
        let hook = hook(
            "#!/bin/sh\nx=1\nif [ ! -f $Passed_File ]; then echo ok; fi\n",
            panel,
        )?;
        assert!(hook.find("/bin/mv").unwrap() < hook.find("boot-guard.sh").unwrap());
        assert_eq!(hook.contains("boot-panel"), panel);
        assert!(hook.contains("/proc/$air_pid/exe"));
        let mut script = tempfile::NamedTempFile::new()?;
        write!(script, "{hook}")?;
        assert!(std::process::Command::new("sh")
            .arg("-n")
            .arg(script.path())
            .status()?
            .success());
    }
    assert!(hook("", false).is_err());
    assert!(commands::arm(BOOT, "hash", START).contains("if ! /sbin/reboot; then mv armed"));
    Ok(())
}
