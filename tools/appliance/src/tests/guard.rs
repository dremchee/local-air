use super::*;
type Files = &'static [(&'static str, Option<&'static str>)];
const FILES: Files = &[
    ("data/etc/init.d/start.sh", Some("original")),
    ("@BUNDLE/original", Some("original")),
    ("@BUNDLE/launcher", Some("hook")),
    ("@HISTORY", Some("db")),
    ("data/etc/arm_passed.txt", Some("")),
    ("data/etc/adb_flag", Some("")),
    (
        "data/etc/setting.ini",
        Some("pm25_enabled=true\nco2_type=2\n"),
    ),
    ("tmp/air-appliance/.keep", Some("")),
    ("proc/uptime", Some("100.00 0.00")),
    ("sys/class/backlight/rk28_bl/actual_brightness", Some("1")),
    ("sys/devices/2005e000.i2c/i2c-3/3-0058/iaq_init", Some("")),
    (
        "sys/devices/2005e000.i2c/i2c-3/3-0044/temper_humidy",
        Some(""),
    ),
    ("sys/class/power_supply/battery/status", Some("Charging")),
    ("dev/ttyS0", Some("")),
    ("dev/dri/card0", Some("")),
    ("dev/input/event0", Some("")),
    ("dev/input/event1", Some("")),
    ("dev/null", Some("")),
];
type Case = (&'static str, bool, Files, i32, bool, &'static str);
const CASES: &[Case] = &[
    (
        "good_io",
        false,
        &[("usr/bin/io", Some(""))],
        7,
        false,
        "armed\nworker",
    ),
    (
        "bad_io",
        false,
        &[("usr/bin/io", Some(""))],
        7,
        false,
        "worker",
    ),
    ("missing_io", false, &[], 7, false, "worker"),
    (
        "shutdown_dirty",
        false,
        &[("usr/bin/io", Some(""))],
        8,
        false,
        "armed\nworker",
    ),
    (
        "shutdown_dirty_link",
        false,
        &[("usr/bin/io", Some(""))],
        8,
        false,
        "armed\nworker",
    ),
    (
        "shutdown_clean",
        false,
        &[("usr/bin/io", Some(""))],
        9,
        false,
        "armed\nworker\nhistory\nsync\nreboot charge",
    ),
    ("trial", false, &[], 7, false, "worker"),
    ("ota", true, &[], 7, false, "worker\nconfirmed"),
    ("ota_stall", true, &[], 7, false, "worker\nforced"),
    (
        "shutdown_usb",
        false,
        &[],
        9,
        false,
        "worker\nhistory\nsync\nreboot",
    ),
    (
        "shutdown_ota",
        true,
        &[],
        9,
        false,
        "worker\nconfirmed\nhistory\nsync\nreboot",
    ),
    ("keep", true, &[], 7, true, "worker\nsync"),
    ("early_failure", true, &[], 7, false, "worker"),
    ("stall", true, &[], 7, false, "worker\nforced"),
    (
        "missing_launcher",
        true,
        &[("@BUNDLE/launcher", None)],
        7,
        false,
        "worker\nforced",
    ),
    ("changed_original", true, &[], 7, false, "worker\nforced"),
    ("malformed_health", true, &[], 7, false, "worker\nforced"),
    ("panel_ahead", true, &[], 7, false, "worker\nforced"),
    ("panel_behind", true, &[], 7, false, "worker\nforced"),
    ("old_panel", true, &[], 7, false, "worker\nforced"),
    ("frozen_worker", true, &[], 7, false, "worker\nforced"),
    ("one_pair", true, &[], 7, false, "worker\nforced"),
    ("closing", true, &[], 7, false, "worker"),
    ("stopping", true, &[], 7, false, "worker"),
    ("delayed_panel", true, &[], 7, true, "worker\nsync"),
    ("partial_record", true, &[], 7, false, "worker\nforced"),
    ("catch_up", true, &[], 7, true, "worker\nsync"),
    (
        "bad_original",
        true,
        &[("data/etc/init.d/start.sh", Some("wrong"))],
        2,
        false,
        "",
    ),
    (
        "bad_oem",
        true,
        &[("@BUNDLE/original", Some("wrong"))],
        2,
        false,
        "",
    ),
    ("missing_history", true, &[("@HISTORY", None)], 2, false, ""),
    (
        "missing_flag",
        true,
        &[("data/etc/adb_flag", None)],
        2,
        false,
        "",
    ),
    (
        "bad_config",
        true,
        &[(
            "data/etc/setting.ini",
            Some("pm25_enabled=true\nco2_type=3"),
        )],
        2,
        false,
        "",
    ),
    (
        "scd30_missing_driver",
        true,
        &[("data/etc/setting.ini", Some("co2_type=1"))],
        3,
        false,
        "",
    ),
    (
        "scd30_no_ttyS0",
        false,
        &[
            ("usr/bin/io", Some("")),
            ("data/etc/setting.ini", Some("co2_type=1")),
            ("dev/ttyS0", None),
            (
                "sys/devices/2005e000.i2c/i2c-3/3-0061/name",
                Some("co2_scd30"),
            ),
            ("sys/devices/2005e000.i2c/i2c-3/3-0061/scd30_co2", Some("")),
            (
                "sys/devices/2005e000.i2c/i2c-3/3-0061/scd30_read_data",
                Some(""),
            ),
            (
                "sys/devices/2005e000.i2c/i2c-3/3-0061/scd30_ready_status",
                Some(""),
            ),
            (
                "sys/devices/2005e000.i2c/i2c-3/3-0061/scd30_set_interval",
                Some(""),
            ),
            (
                "sys/devices/2005e000.i2c/i2c-3/3-0061/scd30_triggle_measure",
                Some(""),
            ),
        ],
        7,
        false,
        "armed\nworker",
    ),
    ("missing_device", true, &[("dev/ttyS0", None)], 3, false, ""),
    ("clock_failure", true, &[], 7, true, "worker\nsync"),
    (
        "clock_failure_missing_device",
        true,
        &[("dev/ttyS0", None)],
        3,
        false,
        "",
    ),
    ("clock_failure_busy_SnowApp", true, &[], 4, false, ""),
    (
        "clock_failure_shutdown_no_receipt",
        false,
        &[],
        8,
        false,
        "worker",
    ),
    ("busy_SnowApp", true, &[], 4, false, ""),
    ("busy_watchdog.sh", true, &[], 4, false, ""),
    ("busy_air-service", true, &[], 4, false, ""),
    ("busy_air-display", true, &[], 4, false, ""),
    ("busy_miio_client", true, &[], 4, false, ""),
    ("busy_miio_helper", true, &[], 4, false, ""),
    ("busy_miio_client_helper_nomqtt.sh", true, &[], 4, false, ""),
    ("busy_miio_client_hel", true, &[], 4, false, ""),
    ("busy_miio_recv_line", true, &[], 4, false, ""),
    ("busy_miio_send_line", true, &[], 4, false, ""),
    ("busy_miio.sh", true, &[], 4, false, ""),
    (
        "shutdown_ok",
        false,
        &[],
        9,
        false,
        "worker\nhistory\nsync\nreboot charge",
    ),
    (
        "shutdown_discharge",
        false,
        &[("sys/class/power_supply/battery/status", Some("Discharging"))],
        9,
        false,
        "worker\nhistory\nsync\npoweroff",
    ),
    (
        "shutdown_late_return",
        false,
        &[],
        7,
        false,
        "worker\nhistory\nsync",
    ),
    (
        "shutdown_plugged",
        false,
        &[("sys/class/power_supply/battery/status", Some("Discharging"))],
        9,
        false,
        "worker\nhistory\nsync\nreboot charge",
    ),
    (
        "shutdown_unplugged",
        false,
        &[],
        9,
        false,
        "worker\nhistory\nsync\npoweroff",
    ),
    (
        "shutdown_full",
        false,
        &[("sys/class/power_supply/battery/status", Some("Full"))],
        9,
        false,
        "worker\nhistory\nsync\nreboot charge",
    ),
    ("shutdown_return", false, &[], 7, false, "worker"),
    ("shutdown_error", false, &[], 7, false, "worker"),
    ("shutdown_no_receipt", false, &[], 8, false, "worker"),
    ("shutdown_short", false, &[], 8, false, "worker"),
    ("shutdown_link", false, &[], 8, false, "worker"),
    ("bad_history", false, &[], 8, false, "worker\nhistory"),
    (
        "unknown_power",
        false,
        &[("sys/class/power_supply/battery/status", Some("Unknown"))],
        8,
        false,
        "worker\nhistory\nsync",
    ),
];

fn simulated() -> Result<String> {
    let mut script = template("appliance-guard.sh")?;
    for (start, end, replacement) in [
        ("if test \"${1:-}\" = --recover-pm25; then", "\nfi\n", ""),
        (
            "    exec \"$root/air-service\" --appliance",
            "alive() {",
            r###"
    exec /bin/sh -c 'echo "${LOCAL_AIR_RTC_FAILED-unset}" >"$fixture/rtc-env"'
) || exit 93
worker_start
parent=123
stamp=1
"###,
        ),
    ] {
        let begin = script.find(start).unwrap();
        let stop = begin
            + script[begin..].find(end).unwrap()
            + if replacement.is_empty() { end.len() } else { 0 };
        script.replace_range(begin..stop, replacement);
    }
    for (start, end, replacement) in [
        ("alive() {", "\n}", "alive() { test \"$running\" = yes; }"),
        (
            "    if alive && test \"$(readlink",
            "\n    fi",
            "    if alive; then worker_force_stop; fi",
        ),
    ] {
        let begin = script.find(start).unwrap();
        let stop = begin + script[begin..].find(end).unwrap() + end.len();
        script.replace_range(begin..stop, replacement);
    }
    script = script
        .replace("wait \"$parent\"", "worker_wait")
        .replace("/sbin/reboot", "fake_reboot")
        .replace("/sbin/poweroff", "fake_poweroff")
        .replace("&& sync", "&& fake_sync")
        .replace("\"$root/air-service\" --device-history", "fake_history")
        .replace("test -c ", "test -e ");
    for prefix in ["/data/", "/tmp/", "/proc/", "/sys/", "/dev/", "/usr/bin/io"] {
        let starts:Vec<_>=script.match_indices(prefix).filter_map(|(i,_)| {
            (i==0||!matches!(script.as_bytes()[i-1],b'a'..=b'z'|b'A'..=b'Z'|b'0'..=b'9'|b'_'|b'.'|b'/'|b'-')).then_some(i)
        }).collect();
        for i in starts.into_iter().rev() {
            script.insert_str(i, "$fixture");
        }
    }
    assert!(!script.contains("/sbin/") && !script.contains("/proc/$parent/exe"));
    for cmd in ["reboot", "poweroff", "kill", "sync", "adb"] {
        assert!(!script.split_whitespace().any(|s| s == cmd));
    }
    assert_eq!(script.matches("worker_start").count(), 1);
    assert_eq!(script.matches("worker_wait").count(), 1);
    Ok(script)
}
#[test]
fn guard_scenarios() -> Result<()> {
    let script = simulated()?;
    let tools = tempfile::tempdir()?;
    for tool in [
        "awk", "cmp", "grep", "mkdir", "ln", "mv", "wc", "cat", "cp", "rm",
    ] {
        let path = ["/usr/bin", "/bin"]
            .map(|dir| Path::new(dir).join(tool))
            .into_iter()
            .find(|p| p.is_file())
            .unwrap();
        symlink(path, tools.path().join(tool))?;
    }
    for &(name, keep, changes, status, rearmed, expected) in CASES {
        let tmp = tempfile::tempdir()?;
        let fixture = tmp.path().canonicalize()?;
        let files: std::collections::BTreeMap<_, _> =
            FILES.iter().chain(changes).copied().collect();
        for (key, value) in files {
            let Some(value) = value else { continue };
            let key = key
                .replace("@BUNDLE", ROOT.trim_start_matches('/'))
                .replace("@HISTORY", HISTORY.trim_start_matches('/'));
            let file = fixture.join(&key);
            fs::create_dir_all(file.parent().unwrap())?;
            fs::write(&file, value)?;
            if key == "usr/bin/io" {
                executable(&file)?;
            }
        }
        let root = fixture.join(ROOT.trim_start_matches('/'));
        if keep {
            fs::write(root.join("keep"), "")?;
        }
        let failed = name.starts_with("clock_failure");
        let out = cmd("/bin/sh", &root)
            .env("PATH", tools.path())
            .env("fixture", &fixture)
            .env(
                "scenario",
                name.strip_prefix("clock_failure_").unwrap_or(name),
            )
            .env("rtc_error", if failed { "yes" } else { "no" })
            .env("LOCAL_AIR_RTC_FAILED", if failed { "stale" } else { "1" })
            .arg("-c")
            .arg(format!(
                "{}\n{script}",
                r###"
case "$scenario" in
    ota|ota_stall|shutdown_ota) set -- --ota; ota_restart=no;;
esac
ota_bound() { return 0; }
ota_confirm() {
    test "$displayed" -eq 20 || exit 95
    echo confirmed >>"$fixture/actions"
}
ota_request() { if test "$scenario" = shutdown_ota; then ota_restart=yes; fi; }
ota_power() { return 0; }
ota_reboot() { echo reboot >>"$fixture/actions"; }
sha256sum() {
    test "$1" = "$fixture/usr/bin/io" || exit 92
    if test "$scenario" = bad_io; then echo wrong; else
        echo c1c63f3c0d1aa31b6d144b55222b7eb8fdccd9986e675e1c34e737c6068c8bdd
    fi
}
hwclock() { test "$*" = '-s -u' || exit 94; test "$rtc_error" = no; }
pidof() { test "$scenario" = "busy_$1"; }
mktemp() {
    test "$*" = "-d $fixture/tmp/air-station.XXXXXX" || exit 91
    mkdir "$fixture/tmp/air-station.test"
    echo "$fixture/tmp/air-station.test"
}
fake_sync() {
    echo sync >>"$fixture/actions"
    case "$scenario" in
        shutdown_late_return) : >"$work/return.request";;
        shutdown_plugged) echo Charging >"$fixture/sys/class/power_supply/battery/status";;
        shutdown_unplugged) echo Discharging >"$fixture/sys/class/power_supply/battery/status";;
    esac
}
fake_history() { echo history >>"$fixture/actions"; test "$scenario" != bad_history; }
fake_reboot() { echo "reboot $*" >>"$fixture/actions"; }
fake_poweroff() { echo poweroff >>"$fixture/actions"; }
worker_start() {
    if test -f "$work/pm25.armed"; then echo armed >>"$fixture/actions"; fi
    : >"$work/shutdown.token"
    running=yes
    ticks=0
    echo worker >>"$fixture/actions"
}
worker_wait() { return "${worker_code:-0}"; }
worker_force_stop() { echo forced >>"$fixture/actions"; running=no; }
sleep() {
    if test "$1" = 30; then return; fi
    if test "$1" = 1; then return; fi
    test "$1" = 2 || exit 92
    ticks=$((ticks+1))
    echo "$((100+ticks*2)).00 0.00" >"$fixture/proc/uptime"
    case "$scenario" in
        stall|ota_stall|force_stop) return;;
        early_failure)
            if test "$ticks" -eq 3; then running=no; worker_code=42; fi
            return;;
        shutdown*|bad_history|unknown_power)
            stop_at=21
            if test "$scenario" = shutdown_usb; then
                stop_at=22
                if test "$ticks" -eq 21; then
                    mkdir "$root/../ota"
                    ln "$start" "$root/../ota/dispatcher"
                    : >keep
                    : >"$work/usb.restart"
                elif test "$ticks" -eq 22; then
                    test -f "$work/shutdown.request" || exit 96
                    cmp -s "$work/shutdown.token" "$work/shutdown.request" || exit 97
                fi
            fi
            if test "$ticks" -eq "$stop_at"; then
                if test "$scenario" != shutdown_no_receipt; then
                    printf '%s\n' '12345678-1234-1234-1234-123456789abc' >"$work/shutdown.ready"
                fi
                if test "$scenario" = shutdown_return; then : >"$work/return.request"; fi
                if test "$scenario" = shutdown_short; then echo short >"$work/shutdown.ready"; fi
                if test "$scenario" = shutdown_link; then
                    mv "$work/shutdown.ready" "$work/receipt"
                    ln -s receipt "$work/shutdown.ready"
                fi
                if test "$scenario" = shutdown_error; then worker_code=42; fi
                if test "$scenario" = shutdown_dirty; then : >"$work/pm25.dirty"; fi
                if test "$scenario" = shutdown_dirty_link; then ln -s missing "$work/pm25.dirty"; fi
                running=no
                return
            fi;;
    esac
    if test "$scenario" = changed_original && test "$ticks" -eq 19; then
        echo changed >"$fixture/data/etc/init.d/start.sh"
    fi
    if test "$scenario" = malformed_health; then
        echo 'cycle=99 displayed=20 junk' >"$work/pair.health"
        return
    fi
    case "$scenario" in
        closing)
            if test "$ticks" -eq 20; then : >"$work/shutdown.request"; fi;;
        stopping)
            if test "$ticks" -eq 20; then : >"$work/station.stop"; fi;;
        panel_ahead)
            echo 'cycle=19 displayed=20' >"$work/pair.health"
            return;;
        panel_behind)
            echo "cycle=$ticks displayed=19" >"$work/pair.health"
            return;;
        old_panel)
            echo "cycle=$((ticks+70)) displayed=$ticks" >"$work/pair.health"
            return;;
        frozen_worker)
            echo "cycle=22 displayed=$((ticks+17))" >"$work/pair.health"
            return;;
        one_pair)
            echo 'cycle=20 displayed=20' >"$work/pair.health"
            return;;
        delayed_panel)
            if test "$ticks" -gt 3 && test "$ticks" -le 23; then
                echo "cycle=$ticks displayed=$((ticks-3))" >"$work/pair.health"
            fi
            if test "$ticks" -eq 24; then running=no; worker_code=42; fi
            return;;
        partial_record)
            printf 'failed\ncycle=20 displayed=20\n' >"$work/pair.health"
            return;;
        catch_up)
            if test "$ticks" -eq 20; then
                echo 'cycle=19 displayed=20' >"$work/pair.health"
                return
            fi
            if test "$ticks" -eq 21 && test -e "$control/ready"; then
                echo early >>"$fixture/actions"
            fi;;
    esac
    echo "cycle=$ticks displayed=$ticks" >"$work/pair.health"
    if test "$ticks" -eq 22; then running=no; worker_code=42; fi
}
"###
            ))
            .output()?;
        assert_eq!(
            out.status.code(),
            Some(status),
            "{name} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let actions = fs::read_to_string(fixture.join("actions")).unwrap_or_default();
        assert_eq!(
            actions.trim(),
            expected,
            "{name} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let env = fixture.join("rtc-env");
        if expected.contains("worker") {
            assert_eq!(
                read(env).trim(),
                if failed { "1" } else { "unset" },
                "{name}"
            );
        } else {
            assert!(!env.exists());
        }
        let armed = fixture.join("tmp/air-station.test/pm25.armed");
        assert!(!armed.is_symlink());
        assert_eq!(armed.exists(), expected.contains("armed"), "{name}");
        if armed.exists() {
            assert_eq!(read(&armed), "");
            assert_eq!(armed.metadata()?.mode() & 0o7777, 0o600);
        }
        assert_eq!(
            read(fixture.join(START.trim_start_matches('/'))) == "hook",
            rearmed,
            "{name}"
        );
        let ready = fixture.join("tmp/air-appliance/ready");
        match name {
            "trial" | "keep" | "clock_failure" | "delayed_panel" => {
                assert_eq!(read(ready).trim(), "20")
            }
            "catch_up" => assert_eq!(read(ready).trim(), "21"),
            "early_failure" | "stall" | "missing_launcher" | "changed_original"
            | "malformed_health" | "panel_ahead" | "panel_behind" | "partial_record"
            | "frozen_worker" | "old_panel" | "one_pair" | "closing" | "stopping" => {
                assert!(!ready.exists())
            }
            _ => (),
        }
        assert!(!fs::read_dir(root)?
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("next.")));
    }
    Ok(())
}
#[test]
fn keep_reuses_only_the_current_pinned_launcher() {
    use releases::{ARCHIVED_BASES, CURRENT};
    let line = |m: &str, l: &str| format!("{m}\n{l}\n");
    assert!(is_current(&line(CURRENT.manifest, CURRENT.launcher)));
    assert!(!is_current(&line(CURRENT.launcher, CURRENT.manifest)));
    assert!(!is_current(CURRENT.manifest));
    assert!(!is_current(&format!(
        "{}{}",
        line(CURRENT.manifest, CURRENT.launcher),
        CURRENT.launcher
    )));
    for old in ARCHIVED_BASES {
        assert!(!is_current(&line(old.manifest, old.launcher)));
    }
}
#[test]
fn require_both_heartbeats_before_keep() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let work = tmp.path().canonicalize()?;
    fs::write(work.join("shutdown.token"), "")?;
    let script = format!(
        "{}{}",
        r###"
sleep() {
    test "$1" = 8
    printf '%s\n' "$second" >pair.health
    if test -n "$stop"; then : >"$stop"; fi
}
"###,
        keep_progress(path(&work)?)
    );
    let first = "cycle=18 displayed=17";
    let good = "cycle=22 displayed=20";
    for (before, after, stop, ok) in [
        (first, good, "", true),
        ("cycle=17 displayed=18", good, "", false),
        (first, "cycle=19 displayed=20", "", false),
        (first, "cycle=30 displayed=20", "", false),
        (first, "cycle=21 displayed=19", "", false),
        (first, "cycle=22 displayed=20\njunk", "", false),
        ("cycle=22 displayed=19", good, "", false),
        ("cycle=21 displayed=20", good, "", false),
        (first, good, "shutdown.request", false),
        (first, good, "panel.stop", false),
    ] {
        fs::write(work.join("pair.health"), format!("{before}\n"))?;
        let out = cmd("/bin/sh", &work)
            .env("second", after)
            .env("stop", stop)
            .arg("-ec")
            .arg(&script)
            .output()?;
        if !stop.is_empty() {
            fs::remove_file(work.join(stop))?;
        }
        assert_eq!(out.status.success(), ok, "{before} {after} {stop}");
    }
    Ok(())
}
