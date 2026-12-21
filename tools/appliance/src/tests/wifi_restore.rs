use super::*;
#[derive(Default)]
struct Case {
    config: Option<&'static str>,
    profiles: Option<&'static str>,
    first: Option<&'static str>,
    next_state: Option<&'static str>,
    expected: Option<&'static str>,
    ended: bool,
    profile: Option<&'static str>,
    block: bool,
    marker: Option<&'static str>,
    missing: bool,
    reject: bool,
}
fn check(c: Case) -> Result<()> {
    // Both shells share the stubs: macOS scans every new executable file, which
    // takes longer than the scenario.
    let stubs = tempfile::tempdir()?;
    let cli = stubs.path().join("fake_cli");
    fs::write(
        &cli,
        r###"#!/bin/sh
test "$1 $2" = "-i wlan0" || exit 3
case "$3" in
    status)
        if test -f status-read; then echo "wpa_state=$next"
        else echo "wpa_state=$first"; touch status-read; fi;;
    list_networks) cat networks;;
    enable_network)
        echo "$4" >>actions
        if test "$reject" = yes && test ! -f rejected; then
            touch rejected
            echo FAIL
        else
            echo OK
        fi;;
    *) echo unexpected >>actions; exit 3;;
esac
"###,
    )?;
    executable(&cli)?;
    // The mock only accepts the inherited descriptor used by the production script.
    let lock = stubs.path().join("flock");
    fs::write(
        &lock,
        "#!/bin/sh\ntest \"$*\" = '-n 8' && test \"$blocked\" = no && : <&8\n",
    )?;
    executable(&lock)?;
    for sh in shells() {
        let temp = tempfile::tempdir()?;
        let base = temp.path();
        for stub in ["fake_cli", "flock"] {
            fs::hard_link(stubs.path().join(stub), base.join(stub))?;
        }
        fs::write(
            base.join("profiles"),
            c.config.unwrap_or("ssid=Room 42\nmac=placeholder\n"),
        )?;
        fs::write(
            base.join("networks"),
            c.profiles
                .unwrap_or("0\tRoom 42\tany\t[DISABLED]\n1\tOther\tany\t\n"),
        )?;
        fs::write(base.join("actions"), "")?;
        let work = base.join("air-station.123456");
        fs::create_dir(&work)?;
        fs::write(base.join("session"), path(&work)?)?;
        if !c.missing {
            fs::write(work.join("wifi.lock"), "")?;
        }
        if let Some(marker) = c.marker {
            fs::write(work.join(marker), "")?;
        }
        if let Some(profile) = c.profile {
            fs::write(base.join("wifi.json"), profile)?;
        }
        if c.ended {
            fs::write(base.join("result"), "")?;
        }
        let script = template("appliance-wifi.sh")?
            .replace("/data/etc/wifi/wifi.conf", "./profiles")
            .replace("/usr/sbin/wpa_cli", "./fake_cli")
            .replace("-lt 60", "-lt 2")
            .replace("/tmp/air-station.", path(&base.join("air-station."))?)
            .replace(device_paths::WIFI, "./wifi.json")
            .replace("/usr/bin/flock", "./flock");
        assert!(!script.contains("/usr/sbin/") && !script.contains("/data/"));
        ok(
            cmd(sh, base)
                .env("first", c.first.unwrap_or("SCANNING"))
                .env("next", c.next_state.unwrap_or("SCANNING"))
                .env("reject", if c.reject { "yes" } else { "no" })
                .env("blocked", if c.block { "yes" } else { "no" })
                .arg("-c")
                .arg(format!(
                    "control=.\nsleep() {{ :; }}\n{script}\nrestore_saved_wifi"
                )),
            sh,
        )?;
        assert_eq!(
            read(base.join("actions")).trim(),
            c.expected.unwrap_or(""),
            "{sh}"
        );
    }
    Ok(())
}

/// Each scenario is a test that runs in every available shell.
macro_rules! scenarios {
    ($($name:ident: $case:expr,)+) => {$(
        #[test]
        fn $name() -> Result<()> {
            check($case)
        }
    )+};
}
scenarios! {
    home: Case {
        expected: Some("0"),
        ..Default::default()
    },
    different_id: Case {
        profiles: Some("7\tRoom 42\tany\t[DISABLED]\n1\tOther\tany\t\n"),
        first: Some("INACTIVE"),
        expected: Some("7"),
        ..Default::default()
    },
    numeric_name: Case {
        config: Some("ssid=01\n"),
        profiles: Some("7\t1\tany\t[DISABLED]\n"),
        ..Default::default()
    },
    other_name: Case {
        config: Some("ssid=Unrelated\n"),
        ..Default::default()
    },
    duplicate: Case {
        profiles: Some("0\tRoom 42\tany\t[DISABLED]\n1\tOther\tany\t\n0\tRoom 42\tany\t[DISABLED]\n1\tOther\tany\t\n"),
        ..Default::default()
    },
    duplicate_config: Case {
        config: Some("ssid=Room 42\nmac=placeholder\nssid=Room 42\nmac=placeholder\n"),
        ..Default::default()
    },
    connected: Case {
        first: Some("COMPLETED"),
        ..Default::default()
    },
    connected_meanwhile: Case {
        next_state: Some("COMPLETED"),
        ..Default::default()
    },
    no_switch: Case {
        profiles: Some("0\tRoom 42\tany\t[DISABLED]\n1\tOther\tany\t[CURRENT]\n"),
        ..Default::default()
    },
    enabled: Case {
        profiles: Some("0\tRoom 42\tany\t\n1\tOther\tany\t\n"),
        ..Default::default()
    },
    temporary: Case {
        profiles: Some("0\tRoom 42\tany\t[TEMP-DISABLED]\n1\tOther\tany\t\n"),
        ..Default::default()
    },
    returned: Case {
        ended: true,
        ..Default::default()
    },
    local_saved: Case {
        profile: Some("[{\"ssid\":\"another\"}]"),
        ..Default::default()
    },
    empty_local: Case {
        profile: Some("[]"),
        expected: Some("0"),
        ..Default::default()
    },
    invalid_local: Case {
        profile: Some("["),
        ..Default::default()
    },
    pending_join: Case {
        marker: Some("wifi.pending"),
        ..Default::default()
    },
    active_profile: Case {
        marker: Some("wifi.active"),
        ..Default::default()
    },
    exclusive_user_operation: Case {
        block: true,
        ..Default::default()
    },
    before_supervisor: Case {
        missing: true,
        ..Default::default()
    },
    stopping_supervisor: Case {
        marker: Some("station.stop"),
        ..Default::default()
    },
    shutdown: Case {
        marker: Some("shutdown.request"),
        ..Default::default()
    },
    non_ok_despite_cli_success: Case {
        reject: true,
        expected: Some("0\n0"),
        ..Default::default()
    },
    forgotten_active_profile: Case {
        marker: Some("wifi.active"),
        profile: Some("[]"),
        ..Default::default()
    },
}
