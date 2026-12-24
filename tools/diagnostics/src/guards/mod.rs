//! Exercise existing supervisor functions in throwaway directories with a
//! private PATH. Validate the substitutions before invoking either shell.
mod battery;
mod display;
mod pm25;
mod shutdown;
use crate::{
    process::{checked, output},
    station,
};
use anyhow::{ensure, Context, Result};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{symlink, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::tempdir;
/// System directories come first: a wrapper earlier on PATH may exec "the
/// next rm on PATH", which the private PATH of a guard check doesn't have.
fn find(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    ["/bin", "/usr/bin"]
        .into_iter()
        .map(PathBuf::from)
        .chain(std::env::split_paths(&path))
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}
/// Host watchdog for one scenario, not a device limit. A stub that hangs on
/// purpose sleeps longer, so a guard that fails to kill it still fails here.
const SCENARIO_SECONDS: u64 = 30;
fn executable(path: &Path, data: &str) -> Result<()> {
    fs::write(path, data)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}
fn excerpt<'a>(s: &'a str, start: &str, end: &str) -> Result<&'a str> {
    let part = &s[s.find(start).with_context(|| format!("missing {start}"))?..];
    Ok(&part[..part.find(end).with_context(|| format!("missing {end}"))?])
}
fn substitute(body: &mut String, old: &str, new: &str, count: usize) -> Result<()> {
    let n = body.matches(old).count();
    ensure!(
        n != 0 && (count == 0 || count == n),
        "review changed guard: {old}"
    );
    *body = body.replace(old, new);
    Ok(())
}
fn isolate(name: &str, source: &str) -> Result<String> {
    let mut body;
    match name {
        "check-battery" => {
            body = excerpt(
                source,
                "battery_preflight() {",
                "# Capability for the worker",
            )?
            .to_owned();
            for (path, stub, count) in [
                ("/sys/class/power_supply/battery", "battery", 1),
                ("/sys/power/autosleep", "autosleep", 1),
                ("./air-service", "worker_stub", 2),
                ("$supply/", "$supply.", 4),
            ] {
                substitute(&mut body, path, stub, count)?;
            }
            ensure!(
                !body.contains('/') && !body.contains(".."),
                "unexpected path"
            );
            body.push_str(battery::FIXTURE);
        }
        "check-shutdown" => {
            body = excerpt(source, "shutdown_id=", "\ncase \"$mode\" in\n    verify)")?.to_owned();
            for (path, stub) in [
                ("/proc/sys/kernel/random/uuid", "uuid"),
                ("/sys/class/power_supply/battery/status", "battery"),
                ("./air-service --device-history >/dev/null", "check_db"),
                ("/bin/sync", "flush"),
                ("/sbin/reboot charge", "record charge"),
                ("/sbin/poweroff", "record off"),
            ] {
                substitute(&mut body, path, stub, 1)?;
            }
            ensure!(!body.contains('/'), "unexpected path");
            body.push_str(shutdown::FIXTURE);
        }
        "check-pm25-guard" => {
            body = excerpt(source, "pm25_io_ok()", "# Each private deployment")?.to_owned()
                + excerpt(source, "stop_panel()", "monitor_dev()")?;
            for (path, stub) in [
                ("/usr/bin/io", "./io"),
                ("\"/proc/$worker\"", "\"worker\""),
                ("\"/proc/$cleaner\"", "\"cleaner\""),
                ("kill -", "signal -"),
            ] {
                substitute(&mut body, path, stub, 0)?;
            }
            for bad in [
                "/proc/", "/sys/", "/data/", "/dev/tty", "/usr/", "/sbin/", "kill ",
            ] {
                ensure!(!body.contains(bad), "unexpected effect {bad}");
            }
            body.push_str(pm25::FIXTURE);
        }
        _ => {
            body = function(source, "verify_return")?;
            for path in [
                "/proc/",
                "/sys/",
                "/data/",
                "/tmp/LCK",
                "/dev/input",
                "/dev/tty",
            ] {
                substitute(&mut body, path, &format!("fake{path}"), 0)?;
            }
            substitute(&mut body, "kill -KILL", "signal -KILL", 0)?;
            body = body.replace("fake/proc/uptime", "uptime");
            for bad in ["kill ", "adb ", "reboot", "poweroff", " --panel"] {
                ensure!(!body.contains(bad), "unexpected effect {bad}");
            }
            body = format!("{}{body}\nverify_return", display::FIXTURE);
        }
    }
    Ok(body)
}
fn function(source: &str, key: &str) -> Result<String> {
    Ok(excerpt(source, &format!("{key}() {{"), "\n}")?.to_owned() + "\n}")
}
fn read(path: PathBuf) -> Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        other => Ok(other?),
    }
}
fn shell_cmd(shell: &Path, tools: &Path, cwd: &Path, script: &str) -> Command {
    let mut c = Command::new(shell);
    c.args(["-c", script])
        .current_dir(cwd)
        .env_clear()
        .env("PATH", tools);
    c
}
/// Runs every scenario in `/bin/sh` and, if installed, dash. `only` selects one
/// of them by file name.
pub fn run(name: &str, only: Option<&str>) -> Result<()> {
    let mut shells = vec![PathBuf::from("/bin/sh")];
    shells.extend(find("dash"));
    if let Some(only) = only {
        ensure!(matches!(only, "sh" | "dash"), "expected sh or dash");
        shells.retain(|s| s.ends_with(only));
        if shells.is_empty() {
            // Nobody reads the output of a passed check there.
            ensure!(std::env::var_os("CI").is_none(), "{only} is not installed");
            println!("SKIP {name}: {only} is not installed");
        }
    }
    let dev = station().join("scripts/dev");
    let body = isolate(name, &fs::read_to_string(dev.join("co2-trial.sh"))?)?;
    let tools = tempdir()?;
    let root = tools.path();
    // Scenarios hard-link the stubs they execute. macOS scans every new
    // executable file, which takes longer than running most scenarios.
    let tools_list = match name {
        "check-battery" => {
            executable(&root.join("worker_stub"), battery::WORKER)?;
            "cat rm ln grep mkdir"
        }
        "check-shutdown" => "cat rm ln wc grep",
        "check-pm25-guard" => {
            let exe = std::env::current_exe()?;
            symlink(exe, root.join("diagnostics"))?;
            executable(
                &root.join("flock"),
                "#!/bin/sh\ntest \"$*\" = 8 || exit 1\nexec diagnostics __flock <&8\n",
            )?;
            executable(&root.join("pm25_stub"), pm25::STUB)?;
            "cat rm wc mkdir grep awk sleep"
        }
        _ => {
            executable(&root.join("display_stub"), display::DISPLAY)?;
            "cat head tail rm mktemp grep awk sleep"
        }
    };
    for tool in tools_list.split_whitespace() {
        symlink(
            find(tool).context("missing shell utility")?,
            root.join(tool),
        )?;
    }
    for shell in shells {
        if name == "check-display-return" {
            check_display(
                &shell,
                root,
                &fs::read_to_string(dev.join("dev.sh"))?,
                &body,
            )
            .with_context(|| shell.display().to_string())?;
            continue;
        }
        let mut count = 0;
        let mut test = |label: &str, scenario: &str, calls: &str, trace: &[&str]| -> Result<()> {
            let dir = tempdir()?;
            let path = dir.path();
            if name == "check-pm25-guard" {
                fs::hard_link(root.join("pm25_stub"), path.join("air-service"))?;
                executable(&path.join("io"), "exit 1\n")?;
            }
            checked(
                &mut shell_cmd(&shell, root, path, &format!("{body}\n{scenario}")),
                SCENARIO_SECONDS,
            )
            .with_context(|| format!("{} {label}", shell.display()))?;
            let actual = read(path.join("trace"))?;
            ensure!(
                actual.lines().eq(trace.iter().copied()),
                "{label}: {actual:?} != {trace:?}"
            );
            if name == "check-battery" {
                ensure!(
                    read(path.join("calls"))?
                        .lines()
                        .eq(calls.split_whitespace()),
                    "{label}: worker calls"
                );
                if label == "arm twice" {
                    let p = path.join("battery.ready");
                    ensure!(
                        fs::read(&p)? == b"600\n"
                            && p.metadata()?.permissions().mode() & 0o077 == 0,
                        "invalid battery ticket"
                    );
                }
                ensure!(
                    !path.join("shutdown.request").exists() && !path.join("pm25.dirty").exists(),
                    "{label}: unrelated action"
                );
            }
            count += 1;
            Ok(())
        };
        if name == "check-battery" {
            for (label, s, c, t) in battery::CASES {
                test(label, s, c, t)?
            }
        } else {
            let cases = if name == "check-shutdown" {
                shutdown::CASES
            } else {
                pm25::CASES
            };
            for (label, s, t) in cases {
                test(label, s, "", &t.split_whitespace().collect::<Vec<_>>())?
            }
        }
        println!("PASS {}: {count} {name} rehearsals", shell.display());
    }
    Ok(())
}
fn snapshot(root: &Path) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root)? {
        let e = entry?;
        let path = e.path();
        if e.file_type()?.is_dir() {
            files.extend(snapshot(&path)?);
        } else {
            ensure!(e.file_type()?.is_file());
            files.insert(path.clone(), fs::read(path)?);
        }
    }
    Ok(files)
}
fn check_display(shell: &Path, tools: &Path, dev: &str, script: &str) -> Result<()> {
    let valid_dir = function(dev, "valid_dir")?;
    let report = function(dev, "report")?;
    for &(name, changes, expected, calls, ok) in display::CASES {
        let mut files: BTreeMap<_, _> = display::BASE.iter().copied().collect();
        for &(key, value) in changes {
            if let Some(v) = value {
                files.insert(key, v);
            } else {
                files.remove(key);
            }
        }
        let dir = tempdir()?;
        let root = dir.path();
        for (k, v) in files {
            let p = root.join(k);
            fs::create_dir_all(p.parent().unwrap())?;
            if k == "air-display" {
                fs::hard_link(tools.join("display_stub"), p)?;
            } else {
                fs::write(p, format!("{v}\n"))?;
            }
        }
        let before = snapshot(&root.join("fake"))?;
        let result = output(&mut shell_cmd(shell, tools, root, script), SCENARIO_SECONDS)
            .with_context(|| name.to_owned())?;
        let stdout = String::from_utf8(result.stdout)?;
        ensure!(
            result.status.success() == ok
                && stdout.contains(" restarted=43 ") == ok
                && stdout.contains(expected)
                && (expected.is_empty() || stdout.contains(" physical=unverified")),
            "{name}: {stdout} {}",
            String::from_utf8_lossy(&result.stderr)
        );
        ensure!(
            read(root.join("calls"))?
                .lines()
                .eq(calls
                    .chars()
                    .map(|c| if c == 's' { "--scanout" } else { "--inspect" })),
            "{name}: calls"
        );
        ensure!(
            before == snapshot(&root.join("fake"))?
                && !fs::read_dir(root)?.any(|e| e
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("return.")),
            "{name}: unexpected write"
        );
    }
    let dir = tempdir()?;
    let root = dir.path();
    for (name, valid) in [
        ("/tmp/air-dev.abc123", true),
        ("../air-dev.abc123", false),
        ("/tmp/air-dev.abc123/..", false),
        ("/tmp/air-dev.abc12;", false),
        ("/tmp/air-dev.abc123\nfoo", false),
    ] {
        ensure!(
            output(
                shell_cmd(
                    shell,
                    tools,
                    root,
                    &format!("{valid_dir}\nvalid_dir \"$1\"")
                )
                .args(["test", name]),
                SCENARIO_SECONDS
            )?
            .status
            .success()
                == valid,
            "{name}: directory validation"
        );
    }
    for line in [
        "",
        "123.45 return_display scanout=active physical=unverified\n",
    ] {
        fs::write(
            root.join("trial.log"),
            format!(
                "1 battery_guard returned charge=80\n{}{line}123.45 restarted=43\n",
                "unrelated\n".repeat(10)
            ),
        )?;
        let script = format!(
            "set -eu\ndir=.\nremote() {{ {} -c \"$1\"; }}\n{report}\nreport",
            shell.display()
        );
        let out = checked(
            &mut shell_cmd(shell, tools, root, &script),
            SCENARIO_SECONDS,
        )?;
        ensure!(
            out.contains("battery_guard returned charge=80")
                && out.matches("return_display ").count() == 1
                && out.contains("scanout=unknown") == line.is_empty()
                && out.contains("physical=unverified"),
            "invalid host report: {out}"
        );
    }
    println!(
        "PASS {}: {} return paths, 2 host reports",
        shell.display(),
        display::CASES.len()
    );
    Ok(())
}
