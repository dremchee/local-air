use super::*;
const START_GUARD: &str = r###"
cmp -s "$root/original" "$start" || exit 3
echo rust >>"$result"
if test -f keep; then cp launcher "$start"; echo rearmed >>"$result"; fi
case "$scenario" in
    crash_*)
        mkdir "$fixture_work"
        echo "$fixture_work" >"$control/session"
        if test "$scenario" != crash_unarmed; then : >"$fixture_work/pm25.armed"; fi
        if test "$scenario" != crash_clean && test "$scenario" != crash_clean_no_io; then
            echo ticket >"$fixture_work/pm25.dirty"
        fi
        if test "$scenario" = crash_panel; then ln -s "$root/panels/test/air-display" "$slot"; fi
        if test "$scenario" = crash_binary; then echo damaged >> air-service; fi
        if test "$scenario" = crash_manifest; then echo changed >> manifest; fi
        if test "$scenario" = crash_io; then echo damaged >> "$io"; fi
        if test "$scenario" = crash_no_io || test "$scenario" = crash_clean_no_io; then rm "$io"; fi
        if test "$scenario" = crash_link; then
            rm "$fixture_work/pm25.dirty" && ln -s missing "$fixture_work/pm25.dirty"
        fi;;
esac
exit 7
"###;
const CLEANER: &str = r###"#!/bin/sh
test "$PWD" = "$fixture_work" && test "$*" = --appliance-pm25-off && test -f pm25.dirty || exit 23
test -e return.request && test -e station.stop && test -e panel.stop || exit 24
echo off >>"$result"
case "$scenario" in
    crash_fail) exit 6;;
    crash_lingers) exit 0;;
    *) rm pm25.dirty;;
esac
"###;
#[test]
fn oem_recovery() -> Result<()> {
    for sh in shells() {
        for scenario in [
            "trial",
            "keep",
            "damaged",
            "tampered",
            "missing",
            "crash_dirty",
            "crash_clean",
            "crash_panel",
            "crash_fail",
            "crash_lingers",
            "crash_binary",
            "crash_manifest",
            "crash_io",
            "crash_link",
            "crash_timeout",
            "crash_no_io",
            "crash_clean_no_io",
            "crash_unarmed",
        ] {
            check(sh, scenario)?;
        }
    }
    Ok(())
}
fn check(sh: &str, scenario: &str) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().canonicalize()?;
    let root = base.join("bundle");
    fs::create_dir(&root)?;
    let control = base.join("control");
    let start = base.join("start");
    let work = base.join("air-station.123456");
    let io = base.join("io");
    fs::write(&io, "fixture hardware utility")?;
    executable(&io)?;
    let proc = base.join("mock-proc");
    fs::create_dir_all(proc.join("123"))?;
    let slot = proc.join("123/exe");
    let original = root.join("original");
    fs::write(&original, OEM)?;
    let mut source = checksum(
        template("appliance-guard.sh")?
            .split_once("test -f /data/etc/arm_passed.txt")
            .unwrap()
            .0,
    )
    .replace("/usr/bin/io", path(&io)?)
    .replace(
        "c1c63f3c0d1aa31b6d144b55222b7eb8fdccd9986e675e1c34e737c6068c8bdd",
        &sha(&io)?,
    )
    .replace("kill -KILL \"$cleaner\"", "echo timeout >>\"$result\"");
    if scenario == "crash_timeout" {
        source = source.replace(
            "    \"$root/air-service\" --appliance-pm25-off &\n    cleaner=$!",
            r###"
    cleaner=456
    mkdir "/proc/$cleaner"
    ln -s "$root/air-service" "/proc/$cleaner/exe"
    echo "$cleaner (air-service) D $$" >"/proc/$cleaner/stat"
    sleep() { echo tick >>"$result"; }
"###,
        );
    }
    let redirect = |script: &str| {
        script
            .replace(ROOT, root.to_str().unwrap())
            .replace(START, start.to_str().unwrap())
            .replace(CONTROL, control.to_str().unwrap())
            .replace(
                "/tmp/air-station.",
                base.join("air-station.").to_str().unwrap(),
            )
            .replace("/proc/", &format!("{}/", proc.display()))
    };
    let script = root.join("appliance-guard.sh");
    let guard = redirect(&source) + START_GUARD;
    assert!(!["kill -", "/sbin/", "/data/", "/proc/"]
        .iter()
        .any(|w| guard.contains(*w)));
    fs::write(&script, guard)?;
    let binary = root.join("air-service");
    fs::write(&binary, CLEANER)?;
    executable(&binary)?;
    let manifest = root.join("manifest");
    let mut hashes = String::new();
    for p in [&script, &original, &binary] {
        hashes.push_str(&format!(
            "{}  {}\n",
            sha(p)?,
            p.file_name().unwrap().to_str().unwrap()
        ));
    }
    fs::write(&manifest, hashes)?;
    let hook = checksum(&redirect(&template("appliance-start.sh.in")?))
        .replace("@WIFI@", "restore_saved_wifi() { :; }")
        .replace("@STOCK@", OEM)
        .replace("@ORIGINAL@", &sha(&original)?)
        .replace("@MANIFEST@", &sha(&manifest)?)
        .replace("&& sync", "&& :")
        .replacen(
            "    mkdir ",
            &format!(
                "{}\n    mkdir ",
                r###"
    pidof() {
        if test "$1" = air-display && test -L "$slot"; then echo 123; fi
    }
    sleep() { echo drain >>"$result"; rm "$slot"; }
    export result root start scenario control io slot
"###
            ),
            1,
        );
    assert!(!["/data/", "/proc/", "reboot", "poweroff", "&& sync"]
        .iter()
        .any(|w| hook.contains(*w)));
    fs::write(root.join("launcher"), &hook)?;
    fs::write(&start, hook)?;
    match scenario {
        "damaged" => fs::write(&script, "echo bad >>\"$result\"")?,
        "tampered" => fs::write(&manifest, "")?,
        "keep" => fs::write(root.join("keep"), "")?,
        "missing" => fs::remove_dir_all(&root)?,
        _ => (),
    }
    let result = base.join("result");
    ok(
        cmd(sh, &base)
            .args(["-c", ". \"$1\"; wait", "sh"])
            .arg(&start)
            .env("result", &result)
            .env("scenario", scenario)
            .env("fixture_work", &work)
            .env("io", &io)
            .env("slot", &slot),
        scenario,
    )?;
    let expected = match scenario {
        "trial" | "crash_clean" | "crash_clean_no_io" => "rust oem",
        "keep" => "rust rearmed oem",
        "crash_panel" => "rust drain off oem",
        "crash_dirty" => "rust off oem",
        "crash_fail" | "crash_lingers" => "rust off",
        "crash_timeout" => "rust tick tick tick tick tick timeout",
        s if s.starts_with("crash_") => "rust",
        _ => "oem",
    };
    assert_eq!(
        read(result).lines().collect::<Vec<_>>().join(" "),
        expected,
        "{sh} {scenario}"
    );
    assert_eq!(control.join("returned").exists(), expected.contains("oem"));
    if scenario.starts_with("crash_") {
        let dirty = work.join("pm25.dirty");
        assert_eq!(
            dirty.exists() || dirty.is_symlink(),
            !expected.contains("oem"),
            "{scenario}"
        );
    }
    if scenario != "missing" {
        assert_eq!(read(start), OEM);
    }
    assert!(!root.join("keep").exists());
    Ok(())
}
