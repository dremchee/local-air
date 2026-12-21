use super::*;
use crate::supervisor::shutdown::fixture;

#[test]
fn shell_launched_vendor_scripts_block_appliance_wifi() {
    fixture("vendor-scripts", |_, dir| {
        let proc = dir.join("proc");
        let pid = proc.join("17");
        fs::create_dir_all(&pid).unwrap();
        for (name, argv, stock) in [
            (
                "sh",
                "/bin/sh\0/data/bin/miio/miio_client_helper_nomqtt.sh\0",
                true,
            ),
            ("busybox", "busybox\0ash\0/data/bin/watchdog.sh\0", true),
            ("ash", "ash\0/data/bin/miio/miio.sh\0", true),
            ("miio_client_hel", "", true),
            ("miio_client", "", true),
            ("SnowApp", "", true),
            ("sh", "/bin/sh\0/data/.cgs1-ha/boot.sh\0", false),
            ("sh", "sh\0appliance-guard.sh\0", false),
            ("busybox", "busybox\0cat\0/data/bin/miio/miio.sh\0", false),
        ] {
            fs::write(pid.join("comm"), format!("{name}\n")).unwrap();
            fs::write(pid.join("cmdline"), argv).unwrap();
            let network = Network::processes_at(&proc, Some(dir)).unwrap();
            assert_eq!(network.vendor, stock, "{name}: {argv:?}");
            assert_eq!(network.permits(Action::Up), !stock);
            assert_eq!(check_appliance_start(&proc, dir).is_err(), stock);
        }
        fs::remove_file(pid.join("cmdline")).unwrap();
        check_appliance_start(&proc, dir).unwrap();
        fs::write(pid.join("comm"), "udhcpc\n").unwrap();
        check_appliance_start(&proc, dir).unwrap();
        fs::create_dir(pid.join("cmdline")).unwrap();
        assert!(check_appliance_start(&proc, dir).is_err());
    });
}

#[test]
fn only_the_verified_appliance_client_requests_option_42() {
    let usage = "[-s PROG] [-O OPT]... (default /usr/share/udhcpc/default.script)";
    assert!(supports_hook(usage));
    for required in ["-s PROG", "-O OPT", DEFAULT_SCRIPT] {
        assert!(!supports_hook(&usage.replace(required, "")));
    }
    let defaults = [
        "-i",
        "wlan0",
        "-x",
        "hostname:Qingping-Air-Monitor",
        "-R",
        "-b",
    ];
    assert!(lease_command(None).get_args().eq(defaults));
    fixture("dhcp-unavailable", |_, dir| {
        fs::create_dir(dir.join("wifi.udhcpc.next")).unwrap();
        assert!(publish_hook(dir, LEASE_SCRIPT).is_err());
        assert!(lease_command(Some(dir)).get_args().eq(defaults));
    });
}

#[test]
fn hook_records_only_private_servers_and_always_preserves_oem_result() {
    fixture("dhcp-hook", |_, dir| {
        let stock = dir.join("default.script");
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o700)
            .open(&stock)
            .unwrap()
            .write_all(
                br#"#!/bin/sh
[ -f "${0%/*}/clock.lease" ] && [ ! -s "${0%/*}/clock.lease" ] || exit 88
printf '%s|%s|%s' "$1" "$2" "$ip"
exit "$status"
"#,
            )
            .unwrap();
        publish_hook(
            dir,
            &LEASE_SCRIPT.replace(DEFAULT_SCRIPT, r#""${0%/*}/default.script""#),
        )
        .unwrap();
        let script = dir.join(HOOK);
        assert_eq!(fs::metadata(&script).unwrap().mode() & 0o7777, 0o700);
        assert!(!dir.join("wifi.udhcpc.next").exists());
        let receipt = dir.join("clock.dhcp");
        let lease = dir.join("clock.lease");
        let generation = || fs::read_to_string(&lease).unwrap();
        let run = |event: &str, servers: &str, status: i32| {
            let mut cmd = Command::new(&script);
            cmd.current_dir("/")
                .args([event, "two words"])
                .env_clear()
                .env("PATH", "/bin:/usr/bin")
                .env("ip", "192.168.1.3")
                .env("interface", "wlan0")
                .env("status", status.to_string());
            if !servers.is_empty() {
                cmd.env("ntpsrv", servers);
            }
            let out = cmd.output().unwrap();
            assert_eq!(out.status.code(), Some(status));
            assert!(out.stderr.is_empty());
            assert_eq!(
                out.stdout,
                format!("{event}|two words|192.168.1.3").as_bytes()
            );
        };
        run(
            "bound",
            "8.8.8.8 127.0.0.1 10.1.2.999 10.01.2.3 10.2.3.4 10.2.3.4 10.2.3.5",
            0,
        );
        assert_eq!(
            fs::read_to_string(&receipt).unwrap(),
            "192.168.1.3 10.2.3.4 10.2.3.5\n"
        );
        assert_eq!(fs::metadata(&receipt).unwrap().mode() & 0o7777, 0o600);
        let first = generation();
        assert!(!first.trim().is_empty());
        assert_eq!(fs::metadata(&lease).unwrap().mode() & 0o7777, 0o600);
        run("renew", "172.15.1.1 172.32.0.1 172.31.0.1", 0);
        assert_eq!(
            fs::read_to_string(&receipt).unwrap(),
            "192.168.1.3 172.31.0.1\n"
        );
        let second = generation();
        assert_ne!(first, second);
        run("renew", "172.15.1.1 172.32.0.1 172.31.0.1", 0);
        assert_eq!(generation(), second);

        // A signal can complete well before DHCP returns, or after a fast hook.
        let net = Network {
            hooked: true,
            ..connected(1)
        };
        let mut monitor = Monitor::default();
        for fast in [false, true] {
            let old = generation();
            fs::write(dir.join("wifi.dhcp"), "renew").unwrap();
            pending_lease(dir);
            let reply = || run("renew", "172.15.1.1 172.32.0.1 172.31.0.1", 0);
            if fast {
                reply();
            }
            monitor.applied(&net, Some(dir), Action::Renew(9));
            assert!(!dir.join("wifi.dhcp").exists());
            if !fast {
                assert!(generation().is_empty());
                reply();
            }
            assert!(!generation().trim().is_empty());
            assert_ne!(old, generation());
        }

        // A retained address after a radio outage is not a DHCP receipt.
        let lost = Network {
            hooked: true,
            associated: false,
            profile: None,
            ..connected(1)
        };
        assert_eq!(monitor.observe(&lost, Some(dir)), None);
        assert!(generation().is_empty());
        assert_eq!(monitor.observe(&net, Some(dir)), None);
        assert_eq!(monitor.observe(&net, Some(dir)), Some(Action::Renew(9)));
        pending_lease(dir);
        monitor.applied(&net, Some(dir), Action::Renew(9));
        run("renew", "10.2.3.4", 17);
        assert!(generation().is_empty() && !receipt.exists());
        assert_eq!(monitor.observe(&net, Some(dir)), None);
        let retry = monitor
            .observe(&net, Some(dir))
            .expect("retry a failed lease with IPv4 still assigned");
        assert_eq!(retry, Action::RetryRenew(9));
        monitor.applied(&net, Some(dir), retry);
        run("renew", "10.2.3.5", 0);
        assert_eq!(
            fs::read_to_string(&receipt).unwrap(),
            "192.168.1.3 10.2.3.5\n"
        );
        assert_eq!(monitor.observe(&net, Some(dir)), None);
        assert_eq!(monitor.observe(&net, Some(dir)), None);
        assert!(!generation().is_empty());

        for (event, servers, result) in [
            ("renew", "", 0),
            ("renew", "192.168.1.3 10.8.8.8;false $(touch injected)", 0),
            ("deconfig", "10.0.0.1", 0),
            ("bound", "10.0.0.1", 17),
        ] {
            run("bound", "192.168.1.1", 0);
            assert!(receipt.is_file());
            run(event, servers, result);
            assert_eq!(generation().is_empty(), event == "deconfig" || result != 0);
            assert!(!receipt.exists());
        }
        assert!(!dir.join("injected").exists());

        let servers: Vec<_> = (100..116).map(|i| format!("192.168.100.{i}")).collect();
        run("bound", &servers.join(" "), 0);
        assert_eq!(
            fs::read_to_string(&receipt).unwrap(),
            format!("192.168.1.3 {}\n", servers[..15].join(" "))
        );
        run("renew", "", 0);
        assert!(!receipt.exists());
        fs::create_dir(&receipt).unwrap();
        run("bound", "10.1.1.1", 0);
        run("renew", "10.1.1.1", 23);
        fs::remove_dir(&receipt).unwrap();
        fs::write(dir.join("return.request"), []).unwrap();
        run("renew", "10.1.1.1", 0);
        assert!(!receipt.exists());
    });
}

#[test]
fn only_a_live_session_hook_can_hold_clock_pending() {
    fixture("dhcp-marker", |_, dir| {
        let args = format!("udhcpc\0-i\0wlan0\0-s\0{}\0", dir.join(HOOK).display());
        assert!(uses_hook(args.as_bytes(), dir));
        assert!(!uses_hook(args.as_bytes(), Path::new("/other")));
        assert!(!uses_hook(b"udhcpc\0-i\0wlan0\0", dir));
        let path = dir.join("clock.lease");
        let mut monitor = Monitor::default();
        let original = Network {
            hooked: true,
            ..connected(1)
        };
        let other = Network {
            hooked: true,
            ..connected(2)
        };
        monitor.observe(&original, Some(dir));
        pending_lease(dir);
        fs::write(&path, "ready").unwrap();
        assert_eq!(monitor.observe(&other, Some(dir)), None);
        assert!(fs::read(&path).unwrap().is_empty());
        assert_eq!(monitor.observe(&original, Some(dir)), None);
        assert_eq!(
            monitor.observe(&original, Some(dir)),
            Some(Action::Renew(9))
        );
        for legacy in [
            connected(1),
            Network {
                dhcp: false,
                client: None,
                ..connected(1)
            },
        ] {
            let mut monitor = Monitor::default();
            let net = Network {
                hooked: true,
                associated: false,
                ..connected(1)
            };
            pending_lease(dir);
            assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o600);
            fs::write(&path, "ready").unwrap();
            monitor.observe(&net, Some(dir));
            assert!(fs::read(&path).unwrap().is_empty());
            monitor.observe(&legacy, Some(dir));
            assert!(!path.exists());
        }
    });
}

#[test]
fn retry_requires_the_same_hook_client_and_an_unacknowledged_lease() {
    fixture("dhcp-retry", |_, dir| {
        let marker = dir.join("clock.lease");
        let mut m = Monitor::default();
        let mut net = Network {
            hooked: true,
            ..connected(1)
        };
        let retry = Action::RetryRenew(9);
        let poll = |m: &mut Monitor, n: &Network| m.observe(n, Some(dir));
        assert_eq!(poll(&mut m, &net), None);
        pending_lease(dir);
        assert_eq!(poll(&mut m, &net), None);
        // A slow but successful renewal cancels the tentative retry.
        fs::write(&marker, "current").unwrap();
        assert_eq!(poll(&mut m, &net), None);
        assert!(!lease_pending(dir));
        pending_lease(dir);
        assert_eq!(poll(&mut m, &net), None);
        net.client = Some(10);
        assert_eq!(poll(&mut m, &net), None);
        assert!(!net.permits(retry));
        assert_eq!(poll(&mut m, &net), Some(Action::RetryRenew(10)));
        net.client = None;
        net.hooked = false;
        for _ in 0..3 {
            assert_eq!(poll(&mut m, &net), None);
            assert!(lease_pending(dir));
        }
        // A legacy or static connection has no hook to wait for.
        net.client = Some(9);
        assert!(!net.permits(retry));
        assert_eq!(poll(&mut m, &net), None);
        assert!(!marker.exists());
        net.dhcp = false;
        net.client = None;
        pending_lease(dir);
        assert_eq!(poll(&mut m, &net), None);
        assert!(!marker.exists());
        assert_eq!(poll(&mut m, &net), None);
    });
}

#[test]
fn monitor_invalidates_server_on_wifi_loss_profile_change_or_rollback() {
    fixture("dhcp-clear", |_, dir| {
        let receipt = dir.join("clock.dhcp");
        for net in [
            Network {
                associated: false,
                ..connected(1)
            },
            Network {
                ipv4: false,
                ..connected(1)
            },
            Network {
                client: None,
                ..connected(1)
            },
            connected(2),
        ] {
            let mut m = Monitor {
                previous: Some(1),
                ..Monitor::default()
            };
            fs::write(&receipt, "192.168.1.3 10.1.1.1\n").unwrap();
            m.observe(&connected(1), Some(dir));
            assert!(receipt.exists());
            m.observe(&net, Some(dir));
            assert!(!receipt.exists());
        }
        fs::write(&receipt, "192.168.1.3 10.1.1.1\n").unwrap();
        fs::write(dir.join("wifi.dhcp"), "renew").unwrap();
        Monitor::default().observe(&connected(1), Some(dir));
        assert!(!receipt.exists());
    });
}

#[test]
fn station_serializes_network_actions_and_acknowledges_completed_leases() {
    let dir = std::env::temp_dir().join(format!("station-wireless-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    assert!(exclusive(&dir).is_err());
    prepare(&dir).unwrap();
    assert!(prepare(&dir).is_err());
    let lease = exclusive(&dir).unwrap();
    assert!(exclusive(&dir).is_err());
    drop(lease);
    // A child that another test spawns at this moment shares the open lock
    // until it executes, so the lock can stay taken for an instant.
    let _parent = (0..200)
        .find_map(|_| {
            exclusive(&dir)
                .map_err(|_| std::thread::sleep(std::time::Duration::from_millis(10)))
                .ok()
        })
        .unwrap();
    let mut monitor = Monitor {
        previous: Some(5),
        released: Some(9),
        pending: Some(Candidate::Command(Action::Renew(9), Some(6))),
        ..Default::default()
    };
    let mut net = Network {
        up: true,
        supplicant: true,
        associated: true,
        profile: Some(6),
        ipv4: true,
        dhcp: true,
        client: Some(9),
        ..Default::default()
    };
    let receipt = dir.join("wifi.dhcp");
    fs::write(&receipt, "6").unwrap();
    let pending = dir.join("wifi.pending");
    fs::write(&pending, []).unwrap();
    assert_eq!(monitor.observe(&net, Some(&dir)), None);
    assert!(receipt.exists());
    fs::remove_file(pending).unwrap();
    assert_eq!(monitor.observe(&net, Some(&dir)), None);
    assert_eq!(monitor.previous, Some(6));
    assert_eq!(monitor.released, None);
    assert!(!receipt.exists());
    fs::write(&receipt, "renew").unwrap();
    net.associated = false;
    assert_eq!(monitor.observe(&net, Some(&dir)), None);
    assert!(receipt.exists());
    net.associated = true;
    assert_eq!(monitor.observe(&net, Some(&dir)), None);
    assert_eq!(monitor.observe(&net, Some(&dir)), Some(Action::Release(9)));
    monitor.applied(&net, Some(&dir), Action::Release(9));
    assert!(receipt.exists());
    net.ipv4 = false;
    assert_eq!(monitor.observe(&net, Some(&dir)), None);
    assert_eq!(monitor.observe(&net, Some(&dir)), Some(Action::Renew(9)));
    monitor.applied(&net, Some(&dir), Action::Renew(9));
    assert!(!receipt.exists());
    net.ipv4 = true;
    assert_eq!(monitor.observe(&net, Some(&dir)), None);
    assert_eq!(monitor.observe(&net, Some(&dir)), None);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn disconnected_and_scanning_are_distinct() {
    let monitor = Monitor::default();
    let mut net = Network::default();
    assert_eq!(monitor.plan(&net, false), Some(Action::Up));
    net.up = true;
    assert_eq!(monitor.plan(&net, false), Some(Action::Supplicant));
    net.supplicant = true;
    net.parse("wpa_state=SCANNING");
    assert_eq!(monitor.plan(&net, false), None);
    net.parse("wpa_state=DISCONNECTED");
    assert_eq!(monitor.plan(&net, false), Some(Action::Reconnect));
    net.vendor = true;
    assert_eq!(monitor.plan(&net, false), None);
}
#[test]
fn lease_and_profile_changes_target_only_one_wlan_client() {
    assert!(wlan(b"udhcpc\0-i\0wlan0\0"));
    assert!(!wlan(b"udhcpc\0-i\0wlan01\0"));
    assert!(!wlan(b"udhcpc\0-i\0eth0\0-x\0wlan0\0"));
    let mut n = Network {
        up: true,
        supplicant: true,
        ..Default::default()
    };
    n.parse("wpa_state=COMPLETED\nssid=private\nid=7");
    assert!(!serde_json::to_string(&n).unwrap().contains("private"));
    let mut monitor = Monitor::default();
    assert_eq!(monitor.plan(&n, false), Some(Action::Lease));
    n.dhcp = true;
    assert_eq!(monitor.plan(&n, false), None);
    n.client = Some(45);
    assert_eq!(monitor.plan(&n, false), Some(Action::Renew(45)));
    n.ipv4 = true;
    monitor.previous = Some(7);
    assert_eq!(monitor.plan(&n, false), None);
    monitor.previous = Some(6);
    assert_eq!(monitor.plan(&n, false), Some(Action::Release(45)));
    n.vendor = true;
    assert_eq!(monitor.plan(&n, false), None);
}

fn connected(id: u32) -> Network {
    Network {
        up: true,
        supplicant: true,
        associated: true,
        profile: Some(id),
        ipv4: true,
        dhcp: true,
        client: Some(9),
        ..Default::default()
    }
}

// Drive the real monitor without a clock, a network interface or any process.
fn pair(m: &mut Monitor, n: &Network, expected: Option<Action>) {
    assert_eq!(m.observe(n, None), None);
    assert_eq!(m.observe(n, None), expected);
    if let Some(action) = expected {
        m.applied(n, None, action);
    }
}

#[test]
fn cold_start_without_ap_and_dhcp_outage_eventually_recover() {
    let mut m = Monitor::default();
    let mut n = Network::default();
    pair(&mut m, &n, Some(Action::Up));
    n.up = true;
    pair(&mut m, &n, Some(Action::Supplicant));
    n.supplicant = true;
    n.parse("wpa_state=SCANNING");
    pair(&mut m, &n, None);
    n.parse("wpa_state=INACTIVE");
    pair(&mut m, &n, Some(Action::Reconnect));

    n = Network {
        ipv4: false,
        dhcp: false,
        client: None,
        ..connected(1)
    };
    pair(&mut m, &n, Some(Action::Lease));
    // Backgrounding the client does not mean DHCP answered.
    n.dhcp = true;
    n.client = Some(9);
    for _ in 0..3 {
        pair(&mut m, &n, Some(Action::Renew(9)));
    }
    n.ipv4 = true;
    pair(&mut m, &n, None);
    assert!(!usable_ipv4(
        "inet 0.0.0.0/0\n inet 127.0.0.1/8\n inet 169.254.1.1/16"
    ));
    assert!(usable_ipv4(
        "inet6 ::1/128\n    inet 192.0.2.1/24 scope global wlan0"
    ));
}

#[test]
fn same_profile_after_link_loss_renews_once_without_release() {
    let mut m = Monitor::default();
    let n = connected(1);
    pair(&mut m, &n, None);
    for disconnected in [true, false] {
        let lost = Network {
            associated: false,
            disconnected,
            profile: None,
            ..connected(1)
        };
        assert_eq!(m.observe(&lost, None), None);
        pair(&mut m, &n, Some(Action::Renew(9)));
        pair(&mut m, &n, None);
    }
}

#[test]
fn each_profile_change_refreshes_the_lease_even_with_a_leftover_address() {
    let mut m = Monitor::default();
    pair(&mut m, &connected(1), None);
    for id in [2, 1] {
        let mut n = connected(id);
        // Observations of different networks do not add up.
        assert_eq!(m.observe(&connected(3), None), None);
        pair(&mut m, &n, Some(Action::Release(9)));
        n.ipv4 = false;
        pair(&mut m, &n, Some(Action::Renew(9)));
        pair(&mut m, &n, Some(Action::Renew(9)));
        n.ipv4 = true;
        pair(&mut m, &n, None);
        assert_eq!(m.previous, Some(id));
    }
}

#[test]
fn failed_release_and_interrupted_renewal_do_not_lose_the_client() {
    let mut m = Monitor::default();
    pair(&mut m, &connected(1), None);
    let mut n = connected(2);
    assert_eq!(m.observe(&n, None), None);
    assert_eq!(m.observe(&n, None), Some(Action::Release(9)));
    // No applied() on failure. Multiple clients and static IPs block recovery.
    n.client = None;
    pair(&mut m, &n, None);
    n.dhcp = false;
    pair(&mut m, &n, None);
    n = connected(2);
    pair(&mut m, &n, Some(Action::Release(9)));
    // The AP changed while udhcpc was released. Even with a leftover
    // address, do not release again or leave the client idle.
    n = connected(1);
    pair(&mut m, &n, Some(Action::Renew(9)));
    pair(&mut m, &n, None);
}

#[test]
fn rechecks_ownership_after_status_queries() {
    assert!(wlan(b"udhcpc\0--interface=wlan0\0"));
    let mut n = connected(1);
    assert!(n.permits(Action::Renew(9)));
    assert!(n.permits(Action::Release(9)));
    assert!(!n.permits(Action::Lease));
    n.client = Some(10);
    assert!(!n.permits(Action::Release(9)));
    n.client = None;
    assert!(!n.permits(Action::Renew(9)));
    assert!(!n.permits(Action::Lease));
    n.dhcp = false;
    assert!(n.permits(Action::Lease));
    n.vendor = true;
    assert!(!n.permits(Action::Lease));
    assert!(!n.permits(Action::Reconnect));
}

#[test]
fn replacing_supplicant_invalidates_only_live_profile_and_old_lease() {
    fixture("wifi-restart", |_, dir| {
        let marker = dir.join("wifi.attempted");
        for (contents, should_retry) in [("local", true), ("", false), ("unknown", false)] {
            let mut monitor = Monitor {
                previous: Some(3),
                ..Monitor::default()
            };
            let mut net = connected(3);
            net.supplicant = false;
            net.profile = None;
            net.associated = false;
            fs::write(&marker, contents).unwrap();
            fs::write(dir.join("wifi.active"), []).unwrap();
            fs::write(dir.join("wifi.dhcp"), "3").unwrap();
            fs::write(dir.join("clock.dhcp"), "192.168.1.3 192.168.1.1\n").unwrap();
            assert_eq!(monitor.observe(&net, Some(dir)), None);
            assert_eq!(monitor.observe(&net, Some(dir)), Some(Action::Supplicant));
            assert!(marker.exists(), "a failed start must leave the panel alone");
            monitor.applied(&net, Some(dir), Action::Supplicant);
            assert_eq!(!marker.exists(), should_retry);
            assert!(dir.join("wifi.active").exists());
            assert!(!dir.join("clock.dhcp").exists());
            // The new daemon may re-use the same numeric network id.
            assert_eq!(monitor.observe(&connected(3), Some(dir)), None);
            assert_eq!(
                monitor.observe(&connected(3), Some(dir)),
                Some(Action::Release(9))
            );
        }
    });
}

#[test]
fn restarted_radio_rechecks_the_disabled_oem_id_and_requires_ok() {
    fixture("wifi-oem-restart", |_, dir| {
        let script = restore_script()
            .replace("/tmp/air-appliance", ".")
            .replace("/data/etc/wifi/wifi.conf", "./profile")
            .replace("/usr/sbin/wpa_cli", "./cli")
            .replace(device_paths::WIFI, "./local");
        assert!(!script.contains("/data/") && !script.contains("/usr/sbin/"));
        fs::write(dir.join("profile"), "ssid=office\n").unwrap();
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o700)
            .open(dir.join("cli"))
            .unwrap()
            .write_all(
                br#"#!/bin/sh
case "$3" in
    status) echo wpa_state=INACTIVE ;;
    list_networks) printf '%s\toffice\tany\t[DISABLED]\n' "$(cat id)" ;;
    enable_network) echo "$4" >> actions; cat answer ;;
    *) exit 5 ;;
esac
"#,
            )
            .unwrap();
        let select = |cwd: &Path| {
            Command::new("/bin/sh")
                .args(["-c", &script])
                .current_dir(cwd)
                .status()
                .unwrap()
                .success()
        };
        let mut m = Monitor::default();
        let mut n = Network {
            up: true,
            ipv4: true,
            ..Default::default()
        };
        m.applied(&n, Some(dir), Action::Supplicant);
        assert!(!dir.join("wifi.dhcp").exists(), "preserve a static address");
        m.restore(&n, dir, |_| panic!("no control socket yet"));
        n.supplicant = true;
        fs::write(dir.join("wifi.pending"), []).unwrap();
        m.restore(&n, dir, |_| panic!("pending transaction"));
        assert_eq!(m.oem_attempts, 12);
        assert!(!dir.join("actions").exists());
        fs::remove_file(dir.join("wifi.pending")).unwrap();
        fs::write(dir.join("id"), "6").unwrap();
        fs::write(dir.join("answer"), "FAIL").unwrap();
        m.restore(&n, dir, select);
        fs::write(dir.join("id"), "12").unwrap();
        fs::write(dir.join("answer"), "OK").unwrap();
        m.restore(&n, dir, select);
        m.restore(&n, dir, |_| panic!("already restored"));
        assert_eq!(fs::read_to_string(dir.join("actions")).unwrap(), "6\n12\n");
        assert_eq!(
            fs::read_to_string(dir.join("profile")).unwrap(),
            "ssid=office\n"
        );
        for (associated, expired) in [(true, false), (false, true)] {
            let mut monitor = Monitor::default();
            monitor.applied(&n, Some(dir), Action::Supplicant);
            n.associated = associated;
            if expired {
                for _ in 0..12 {
                    monitor.restore(&n, dir, |_| false);
                }
            }
            monitor.restore(&n, dir, |_| panic!("no longer eligible"));
            assert_eq!(monitor.oem_attempts, 0);
        }
    });
}

#[test]
fn association_can_obtain_an_address_before_panel_retry_expires() {
    let now = Instant::now();
    for action in [Action::Reconnect, Action::Supplicant] {
        let mut schedule = Schedule::default();
        schedule.attempted(action, now);
        let mut net = Network {
            dhcp: false,
            client: None,
            ipv4: false,
            ..connected(1)
        };
        let tick = |s: &mut Schedule, n: &Network, t| {
            s.poll(n, None, now + Duration::from_secs(t), |_| unreachable!())
        };
        assert_eq!(tick(&mut schedule, &net, 5), None);
        assert_eq!(tick(&mut schedule, &net, 10), Some(Action::Lease));
        schedule.attempted(Action::Lease, now + Duration::from_secs(10));
        net.dhcp = true;
        net.client = Some(9);
        for t in (15..=35).step_by(5) {
            assert_eq!(tick(&mut schedule, &net, t), None);
        }
        assert_eq!(tick(&mut schedule, &net, 40), Some(Action::Renew(9)));
    }
}

#[test]
fn short_radio_outage_during_dhcp_backoff_invalidates_the_old_lease() {
    fixture("dhcp-gap", |_, dir| {
        let now = Instant::now();
        let mut s = Schedule::default();
        let online = Network {
            hooked: true,
            ..connected(1)
        };
        s.monitor.applied(&online, Some(dir), Action::Renew(9));
        s.attempted(Action::Renew(9), now);
        fs::write(dir.join("clock.dhcp"), "192.168.1.3 192.168.1.1\n").unwrap();
        pending_lease(dir);
        fs::write(dir.join("clock.lease"), "first").unwrap();
        let offline = Network {
            associated: false,
            disconnected: true,
            profile: None,
            status: None,
            ..online
        };
        let mut tick = |net: &Network, t| {
            s.poll(
                net,
                Some(dir),
                now + Duration::from_secs(t),
                |_| unreachable!(),
            )
        };
        assert_eq!(tick(&offline, 5), None);
        assert!(!dir.join("clock.dhcp").exists());
        assert!(lease_pending(dir));
        for t in [10, 15, 20, 25] {
            assert_eq!(tick(&online, t), None);
        }
        assert_eq!(tick(&online, 30), Some(Action::Renew(9)));
    });
}

#[test]
fn cooldown_respects_radio_budget_and_fresh_panel_receipts() {
    fixture("dhcp-schedule", |_, dir| {
        let now = Instant::now();
        let mut s = Schedule::default();
        let mut net = Network {
            associated: false,
            disconnected: true,
            profile: None,
            hooked: true,
            ..connected(1)
        };
        s.monitor.applied(&net, Some(dir), Action::Supplicant);
        s.attempted(Action::Supplicant, now);
        let poll = |s: &mut Schedule, n: &Network, t| {
            s.poll(n, Some(dir), now + Duration::from_secs(t), |_| {
                panic!("unexpected OEM selection")
            })
        };
        for t in [5, 10, 15, 20] {
            assert_eq!(poll(&mut s, &net, t), None);
            assert_eq!(s.monitor.oem_attempts, 12);
        }
        net.associated = true;
        net.disconnected = false;
        net.profile = Some(1);
        assert_eq!(poll(&mut s, &net, 25), None);
        assert_eq!(poll(&mut s, &net, 30), Some(Action::Release(9)));
        s.monitor.applied(&net, Some(dir), Action::Release(9));
        s.attempted(Action::Release(9), now + Duration::from_secs(30));
        assert_eq!(poll(&mut s, &net, 35), None);
        assert_eq!(poll(&mut s, &net, 40), Some(Action::Renew(9)));
        s.monitor.applied(&net, Some(dir), Action::Renew(9));
        s.attempted(Action::Renew(9), now + Duration::from_secs(40));
        net.profile = Some(2);
        fs::write(dir.join("clock.lease"), "first").unwrap();
        assert_eq!(poll(&mut s, &net, 45), None);
        assert!(lease_pending(dir));
        fs::write(dir.join("clock.lease"), "second").unwrap();
        fs::write(dir.join("wifi.dhcp"), "2").unwrap();
        for t in [50, 55, 60, 65, 70] {
            assert_eq!(poll(&mut s, &net, t), None);
            assert_eq!(fs::read(dir.join("clock.lease")).unwrap(), b"second");
        }
        assert!(!dir.join("wifi.dhcp").exists());
    });
}

#[test]
fn address_loss_alone_invalidates_dns_but_a_fresh_lease_does_not_need_another_renewal() {
    fixture("dhcp-carrier", |_, dir| {
        let start = Instant::now();
        let mut s = Schedule::default();
        let mut n = Network {
            hooked: true,
            ..connected(1)
        };
        s.monitor.applied(&n, Some(dir), Action::Renew(9));
        s.attempted(Action::Renew(9), start);
        let marker = dir.join("clock.lease");
        pending_lease(dir);
        fs::write(&marker, "first").unwrap();
        let mut observe = |n: &Network, t| {
            s.poll(
                n,
                Some(dir),
                start + Duration::from_secs(t),
                |_| unreachable!(),
            )
        };
        n.ipv4 = false;
        assert_eq!(observe(&n, 5), None);
        assert!(lease_pending(dir));
        n.ipv4 = true;
        assert_eq!(observe(&n, 10), None);
        assert!(lease_pending(dir));
        fs::write(&marker, "new").unwrap();
        for t in [15, 20, 25, 30, 35] {
            assert_eq!(observe(&n, t), None);
            assert_eq!(fs::read(&marker).unwrap(), b"new");
        }
    });
}

#[test]
fn vendor_process_pauses_maintenance_until_a_minute_of_quiet() {
    let mut quiet = 0;
    assert!(!vendor_hold(&mut quiet, false));
    assert!(vendor_hold(&mut quiet, true));
    for _ in 1..VENDOR_QUIET {
        assert!(vendor_hold(&mut quiet, false));
    }
    // Any reappearance restarts the quiet period.
    assert!(vendor_hold(&mut quiet, true));
    for _ in 1..VENDOR_QUIET {
        assert!(vendor_hold(&mut quiet, false));
    }
    assert!(!vendor_hold(&mut quiet, false));
    assert!(!vendor_hold(&mut quiet, false));
}

#[test]
fn stale_panel_renew_clears_after_two_quiet_static_observations() {
    fixture("dhcp-static-renew", |_, dir| {
        let request = dir.join("wifi.dhcp");
        let pending = dir.join("wifi.pending");
        let fixed = |id| Network {
            dhcp: false,
            client: None,
            ..connected(id)
        };
        let (one, two, dynamic) = (fixed(1), fixed(2), connected(1));
        let unknown = Network {
            profile: None,
            ..fixed(1)
        };
        let vendor = Network {
            vendor: true,
            ..fixed(1)
        };
        let lost = Network {
            associated: false,
            profile: None,
            ..fixed(1)
        };
        let ambiguous = Network {
            client: None,
            ..connected(1)
        };
        let bare = Network {
            ipv4: false,
            ..fixed(1)
        };
        // (observation, wifi.pending present). None of these may confirm.
        let cases: &[&[(&Network, bool)]] = &[
            &[(&one, false)],
            &[(&one, false), (&two, false)],
            &[(&unknown, false), (&unknown, false)],
            &[(&one, false), (&vendor, false), (&one, false)],
            &[(&one, true), (&one, true)],
            &[(&one, false), (&one, true), (&one, false)],
            &[(&ambiguous, false), (&ambiguous, false)],
            &[(&bare, false), (&bare, false)],
            &[(&lost, false), (&lost, false)],
            &[(&one, false), (&lost, false), (&one, false)],
            // Dynamic addresses keep waiting for an applied DHCP action.
            &[(&dynamic, false), (&dynamic, false)],
            &[(&dynamic, false), (&one, false), (&one, false)],
        ];
        for (case, steps) in cases.iter().enumerate() {
            let mut m = Monitor::default();
            fs::write(&request, "renew").unwrap();
            for &(net, held) in *steps {
                if held {
                    fs::write(&pending, []).unwrap();
                }
                m.observe(net, Some(dir));
                let _ = fs::remove_file(&pending);
            }
            assert_eq!(
                fs::read_to_string(&request).unwrap(),
                "renew",
                "case {case}"
            );
        }
        let mut m = Monitor::default();
        fs::write(dir.join("clock.lease"), "old").unwrap();
        for _ in 0..3 {
            assert_eq!(m.observe(&one, Some(dir)), None);
            assert!(request.exists(), "orphaned DHCP address");
        }
        m.applied(&one, Some(dir), Action::Supplicant);
        assert!(request.exists());
        assert_eq!(m.observe(&bare, Some(dir)), None);
        assert_eq!(m.observe(&one, Some(dir)), None);
        assert!(request.exists());
        assert_eq!(m.observe(&one, Some(dir)), None);
        assert!(!request.exists());
        assert!(!dir.join("clock.lease").exists());
    });
}

#[test]
fn the_report_follows_each_look_and_goes_with_the_supplicant() {
    use device_paths::session::{read_wifi_report, WIFI_STATUS};
    fixture("wifi-report", |_, dir| {
        let path = dir.join(WIFI_STATUS);
        let net = Network {
            status: Some("wpa_state=COMPLETED\nbssid=00:11\nid=2\nssid=home\n".into()),
            ..Network::default()
        };
        // A leftover of an interrupted write does not stop the next one.
        fs::write(dir.join("wifi.status.next"), "old").unwrap();
        for _ in 0..2 {
            publish(dir, Some(&net));
            let text = fs::read_to_string(&path).unwrap();
            let at = text[2..].split_once('\n').unwrap().0.parse().unwrap();
            assert_eq!(
                read_wifi_report(&text, at),
                Some("wpa_state=COMPLETED\nid=2\nssid=home\n")
            );
            assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o600);
        }
        let vendor = Network {
            vendor: true,
            status: net.status.clone(),
            ..Network::default()
        };
        for gone in [None, Some(&Network::default()), Some(&vendor)] {
            publish(dir, Some(&net));
            publish(dir, gone);
            assert!(!path.exists());
        }
        // The command line output stays free of network names.
        assert!(!serde_json::to_string(&net).unwrap().contains("home"));
    });
}
