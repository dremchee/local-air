use super::*;
use std::os::unix::fs::{symlink, PermissionsExt};

fn changes() -> [Operation; 4] {
    let ssid = || "test".to_string();
    [
        Command::Connect {
            ssid: ssid(),
            password: String::new(),
            security: Security::Open,
            hidden: false,
        }
        .into(),
        Command::Saved { ssid: ssid() }.into(),
        Command::Forget { ssid: ssid() }.into(),
        Operation::Reconnect,
    ]
}

#[test]
fn scan_only_rejects_profile_and_association_commands_before_io() {
    let driver = WifiDriver::scan_only();
    assert!(!driver.resume());
    for operation in changes() {
        assert_eq!(driver.send(operation), Err(Refusal::Unsupported));
    }
    assert!(!driver.busy());

    let mut ctrl = Control::at(Path::new("/nonexistent")).ok().unwrap();
    ctrl.scan_only = true;
    assert!(matches!(
        ctrl.request("REASSOCIATE"),
        Err(Failure::Unavailable)
    ));
    assert!(ctrl.command.borrow().is_none());
}

fn scratch(label: &str) -> PathBuf {
    let path = PathBuf::from(format!("/tmp/test-air-wifi-{}-{label}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
    path
}

fn sample() -> Profile {
    // Public IEEE 802.11i test vector, never a real network.
    Profile::new("IEEE".into(), "password".into(), Security::Wpa2, true)
        .ok()
        .unwrap()
}

#[test]
fn psk_is_bound_to_the_ssid_and_only_valid_credentials_are_accepted() {
    let p = sample();
    assert!(
        p.psk.as_deref()
            == Some("f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e")
    );
    assert!(!serde_json::to_string(&p).unwrap().contains("password"));
    for bad in [
        "",
        "1234567",
        "bad\nline",
        "非ASCII12345678",
        &"x".repeat(64),
    ] {
        assert!(matches!(
            Profile::new("test".into(), bad.into(), Security::Wpa, false),
            Err(Failure::Password)
        ));
    }
    let raw = "a".repeat(64);
    let direct = Profile::new("test".into(), raw.clone(), Security::Wpa, false)
        .ok()
        .unwrap();
    assert!(direct.psk == Some(raw));
    assert!(Profile::new("test".into(), "".into(), Security::Open, false).is_ok());
    assert!(Profile::new("test".into(), "".into(), Security::Wep, false).is_err());
    assert!(Profile::new("a".repeat(33), "".into(), Security::Open, false).is_err());
}

#[test]
fn startup_without_profiles_never_opens_the_control_socket() {
    let dir = scratch("no-profiles");
    let path = dir.join("wpa_supplicant.conf");
    let uid = fs::metadata(&dir).unwrap().uid();
    let open = || panic!("unexpected supplicant access");
    assert!(resume(&path, uid, open, Arc::default()).is_ok());
    assert!(!path.exists());
    assert!(save(&path, &[]).is_ok());
    assert!(resume(&path, uid, open, Arc::default()).is_ok());
    fs::write(&path, b"\xff").unwrap();
    assert!(resume(&path, uid, open, Arc::default()).is_err());
    fs::remove_dir_all(dir).unwrap();
}

fn write_legacy(path: &Path, entries: &[Profile]) {
    fs::write(path, serde_json::to_vec(entries).unwrap()).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn profile_files_are_private_and_reject_malformed_and_linked_data() {
    let dir = scratch("storage");
    let uid = fs::metadata(&dir).unwrap().uid();
    let file = dir.join("wifi.json");
    assert!(legacy_profiles(&file, uid).is_ok_and(|v| v.is_empty()));
    write_legacy(&file, &[sample()]);
    assert!(legacy_profiles(&file, uid).is_ok_and(|v| v.len() == 1));
    assert!(legacy_profiles(&file, uid + 1).is_err());
    let alias = dir.join("alias");
    symlink(&file, &alias).unwrap();
    assert!(legacy_profiles(&alias, uid).is_err());
    fs::remove_file(&alias).unwrap();
    let mut bad = sample();
    bad.psk = Some("00\nbad".into());
    write_legacy(&file, &[bad]);
    assert!(legacy_profiles(&file, uid).is_err());
    write_legacy(&file, &[]);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    assert!(legacy_profiles(&file, uid).is_err());

    let conf = dir.join("wpa_supplicant.conf");
    assert!(save(&conf, &[sample()]).is_ok());
    assert_eq!(fs::metadata(&conf).unwrap().mode() & 0o777, 0o600);
    assert!(profiles(&conf, uid).is_ok_and(|v| v.len() == 1 && v[0] == sample()));
    fs::hard_link(&conf, &alias).unwrap();
    assert!(profiles(&conf, uid).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn scan_decodes_names_without_downgrading_protected_networks() {
    let rows = "bssid / frequency / signal level / flags / ssid\n\
            1\t2412\t-42\t[ESS]\t\\xd0\\x90\n\
            2\t2412\t-73\t[WPA2-PSK-CCMP][ESS]\t\\xd0\\x90\n\
            3\t2412\t-90\t[WPA2-PSK-CCMP][ESS]\t\\xd0\\x90\n\
            4\t2412\t-78\t[WPA2-EAP-CCMP][ESS]\tExample\n\
            5\t2412\t-30\t[ESS]\t\n\
            6\t2412\t-30\t[ESS]\tbad\\x00\n";
    let networks = scan_results(
        rows,
        "id=1\nssid=\\xd0\\x90\nwpa_state=COMPLETED\n",
        &[sample()],
    );
    assert_eq!(networks.len(), 3);
    assert!(networks[0].ssid == "А" && networks[0].connected && !networks[0].saved);
    assert!(networks[0].no_address);
    assert!(!networks[1].no_address);
    assert!(networks[0].security == Security::Wpa2);
    assert_eq!(networks[0].signal, 3);
    assert_eq!(networks[0].level, Some(-73));
    assert!(networks[1].security == Security::Unsupported && !networks[1].away);
    assert!(networks[2].saved && !networks[2].connected && networks[2].away);
    assert!(!networks[0].away);
    assert!(security("[WPA2-SAE-CCMP][ESS]") == Security::Wpa3);
    assert!(security("[WPA-PSK-TKIP][ESS]") == Security::Wpa);
    assert!(security("[WPS][ESS]") == Security::Open);
    assert!(security("[OWE][ESS]") == Security::Unsupported);
    assert!(decode_ssid(" a\\\\b\\\" ").as_deref() == Some(" a\\b\" "));
    assert!(decode_ssid("\\xff").is_none());
}

#[test]
fn scan_keeps_current_network_without_ipv4_even_if_missing_from_scan_rows() {
    for (fields, no_address) in [
        ("", true),
        ("ip_address=169.254.1.1", true),
        ("ip_address=192.168.1.2", false),
    ] {
        let status = format!("wpa_state=COMPLETED\nid=1\nssid=test\n{fields}");
        let networks = scan_results("", &status, &[]);
        assert_eq!(networks.len(), 1);
        assert!(networks[0].connected);
        assert_eq!(networks[0].no_address, no_address);
        let address = networks[0].address.map(|ip| ip.to_string());
        assert_eq!(address.as_deref(), (!no_address).then_some("192.168.1.2"));
    }
    let status = "wpa_state=DISCONNECTED\nid=1\nssid=test";
    assert!(scan_results("", status, &[]).is_empty());
}

#[test]
fn dhcp_hook_must_be_an_executable_private_file_in_the_session() {
    let dir = scratch("hook");
    let uid = fs::metadata(&dir).unwrap().uid();
    let path = dir.join("wifi.udhcpc");
    assert!(private_hook(&dir, uid).is_none());
    fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(private_hook(&dir, uid).as_deref(), path.to_str());
    assert!(private_hook(&dir, uid ^ 1).is_none());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(private_hook(&dir, uid).is_none());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(&path, dir.join("other")).unwrap();
    symlink("other", &path).unwrap();
    assert!(private_hook(&dir, uid).is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dhcp_needs_an_unambiguous_interface_and_a_usable_new_address() {
    assert!(wlan(b"udhcpc\0-i\0wlan0\0"));
    assert!(wlan(b"udhcpc\0-iwlan0\0"));
    assert!(!wlan(b"udhcpc\0-i\0wlan01\0"));
    assert!(!wlan(b"udhcpc\0-i\0eth0\0-x\0wlan0\0"));
    assert!(!has_ip("ip_address=255.255.255.255\n"));
    assert!(!has_ip("ip_address=224.0.0.1\n"));
    assert!(!has_ip("ip_address=0.0.0.0\n"));
    assert!(!has_ip("ip_address=169.254.1.1\n"));
    assert!(has_ip("ip_address=192.0.2.1\n"));
    assert!(connected("id=2\nwpa_state=ASSOCIATING").is_none());
}

#[test]
fn fake_dhcp_requires_the_old_address_to_clear_and_a_matching_profile() {
    let dir = scratch("dhcp");
    let path = dir.join("test");
    let server = UnixDatagram::bind(&path).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let worker = thread::spawn(move || {
        let old = "id=2\nwpa_state=COMPLETED\nip_address=192.0.2.1\n";
        let empty = "id=2\nwpa_state=COMPLETED\n";
        let new = "id=2\nwpa_state=COMPLETED\nip_address=192.0.2.2\n";
        for status in [old, old, empty, new, old, empty, new, new] {
            let mut buf = [0; 64];
            let (n, sender) = server.recv_from(&mut buf).unwrap();
            assert!(&buf[..n] == b"STATUS");
            server
                .send_to(status.as_bytes(), sender.as_pathname().unwrap())
                .unwrap();
        }
    });
    let ctrl = Control::at(&path).ok().unwrap();
    let mut actions = Vec::new();
    let mut record = |a| {
        actions.push(a);
        Ok(())
    };
    assert!(lease_with(&ctrl, 2, Some(12), None, &mut record).is_ok());
    assert!(matches!(
        lease_with(&ctrl, 2, None, None, &mut record),
        Err(Failure::Unavailable)
    ));
    assert!(lease_with(&ctrl, 2, None, None, &mut record).is_ok());
    assert!(matches!(
        lease_with(&ctrl, 3, Some(12), None, &mut record),
        Err(Failure::Connection)
    ));
    assert!(actions == [Dhcp::Release(12), Dhcp::Renew(12), Dhcp::Start]);
    worker.join().unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_the_owned_id_is_removable_on_a_fake_control_socket() {
    let dir = scratch("control");
    let path = dir.join("test");
    let server = UnixDatagram::bind(&path).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let worker = thread::spawn(move || {
        for (command, response) in [
            (
                "LIST_NETWORKS",
                "network id / ssid / bssid / flags\n1\tIEEE\tany\t[CURRENT]\n2\tIEEE\tany\t\n",
            ),
            ("GET_NETWORK 1 id_str", "FAIL\n"),
            ("GET_NETWORK 2 id_str", TAG),
            ("GET_NETWORK 1 id_str", "FAIL\n"),
            ("GET_NETWORK 2 id_str", TAG),
            ("REMOVE_NETWORK 2", "OK\n"),
        ] {
            let mut buf = [0; 512];
            let (n, sender) = server.recv_from(&mut buf).unwrap();
            assert!(&buf[..n] == command.as_bytes());
            server
                .send_to(response.as_bytes(), sender.as_pathname().unwrap())
                .unwrap();
        }
    });
    let ctrl = Control::at(&path).ok().unwrap();
    let matches = ctrl.owned().ok().unwrap();
    assert!(matches.len() == 1 && matches[0].0 == 2);
    assert!(matches!(ctrl.remove(1), Err(Failure::Forget)));
    assert!(ctrl.remove(2).is_ok());
    worker.join().unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cancellation_and_bad_key_restore_the_previous_profile_without_saving() {
    for cancel in [false, true] {
        let dir = scratch("rollback");
        let path = dir.join("test");
        let marker = dir.join("active");
        let server = UnixDatagram::bind(&path).unwrap();
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let profile = sample();
        let worker = WifiDriver::new();
        let active = marker.clone();
        assert!(worker.spawn(move |cancelled| {
            let mut ctrl = Control::at(&path).ok().unwrap();
            ctrl.cancelled = cancelled;
            let outcome = activate(&mut ctrl, &profile, &active, || panic!("must not persist"));
            Some(Event::Error(outcome.err().unwrap()))
        }));
        let mut monitor = None;
        let mut restored = false;
        let mut removed = false;
        loop {
            let mut buf = [0; 512];
            let (n, sender) = server.recv_from(&mut buf).unwrap();
            let request = std::str::from_utf8(&buf[..n]).unwrap();
            assert!(!request.contains("password") && !request.contains("IEEE"));
            let response = match request {
                "LIST_NETWORKS" => {
                    "network id / ssid / bssid / flags\n1\texample\tany\t[CURRENT]\n"
                }
                "GET_NETWORK 1 id_str" => "FAIL\n",
                "STATUS" => "wpa_state=COMPLETED\nid=1\n",
                "ATTACH" => {
                    monitor = Some(sender.as_pathname().unwrap().to_path_buf());
                    "OK\n"
                }
                "ADD_NETWORK" => "2\n",
                "ENABLE_NETWORK 2" => "OK\n",
                "REASSOCIATE" if removed => {
                    restored = true;
                    "OK\n"
                }
                "REASSOCIATE" if cancel => {
                    worker.cancel();
                    "OK\n"
                }
                "REASSOCIATE" => {
                    server
                        .send_to(
                            b"<3>CTRL-EVENT-SSID-TEMP-DISABLED id=2 reason=WRONG_KEY",
                            monitor.as_ref().unwrap(),
                        )
                        .unwrap();
                    "OK\n"
                }
                "GET_NETWORK 2 id_str" => TAG,
                "REMOVE_NETWORK 2" => {
                    removed = true;
                    "OK\n"
                }
                "DETACH" => break,
                _ if request.starts_with("SET_NETWORK 2 ") => "OK\n",
                _ => panic!("unexpected command"),
            };
            server
                .send_to(response.as_bytes(), sender.as_pathname().unwrap())
                .unwrap();
        }
        assert!(removed && restored && !marker.exists());
        let start = Instant::now();
        let result = loop {
            if let Some(event) = worker.poll() {
                break event;
            }
            assert!(start.elapsed() < Duration::from_secs(2));
            thread::sleep(Duration::from_millis(5));
        };
        assert!(matches!(
            (cancel, result),
            (true, Event::Error(Failure::Unavailable)) | (false, Event::Error(Failure::Password))
        ));
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn fake_scan_waits_for_the_monitor_and_keeps_ui_responsive() {
    let dir = scratch("scan");
    let path = dir.join("test");
    let server = UnixDatagram::bind(&path).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let worker = WifiDriver::new();
    assert!(worker.spawn(move |_| Some(
        Control::at(&path)
            .and_then(|mut ctrl| ctrl.scan(&[]))
            .unwrap_or_else(Event::Error)
    )));
    assert!(worker.busy());
    assert_eq!(worker.send(Command::Scan), Err(Refusal::Busy));
    let mut buf = [0; 256];
    let (n, monitor) = server.recv_from(&mut buf).unwrap();
    assert!(&buf[..n] == b"ATTACH");
    assert!(worker.poll().is_none());
    server
        .send_to(b"OK\n", monitor.as_pathname().unwrap())
        .unwrap();
    for (command, response) in [
        ("SCAN", "OK\n"),
        (
            "SCAN_RESULTS",
            "bssid / frequency / signal level / flags / ssid\n0\t2412\t-51\t[ESS]\ttest\n",
        ),
        ("STATUS", "wpa_state=DISCONNECTED\n"),
    ] {
        let (n, sender) = server.recv_from(&mut buf).unwrap();
        assert!(&buf[..n] == command.as_bytes());
        if command == "SCAN" {
            server
                .send_to(
                    b"<3>CTRL-EVENT-SCAN-RESULTS",
                    monitor.as_pathname().unwrap(),
                )
                .unwrap();
        }
        server
            .send_to(response.as_bytes(), sender.as_pathname().unwrap())
            .unwrap();
    }
    let (n, _) = server.recv_from(&mut buf).unwrap();
    assert!(&buf[..n] == b"DETACH");
    let start = Instant::now();
    let event = loop {
        if let Some(event) = worker.poll() {
            break event;
        }
        assert!(start.elapsed() < Duration::from_secs(2));
        thread::sleep(Duration::from_millis(5));
    };
    assert!(matches!(event,Event::Networks(v) if v.len()==1));
    assert!(!worker.busy() && worker.poll().is_none());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn preview_list_marks_listed_networks_saved_or_away() {
    let scan = "bssid / frequency / signal level / flags / ssid\n\
            1\t2447\t-51\t[WPA2-PSK-CCMP][ESS]\tConnect\n\
            2\t2412\t-70\t[ESS]\tCafe\n";
    let status = "id=0\nssid=Connect\nwpa_state=COMPLETED\nip_address=192.168.1.2\n";
    let listed = "network id / ssid / bssid / flags\n\
            0\tConnect\tany\t[CURRENT]\n\
            1\tSobaka 2\tany\t\n";
    let n = observed(scan, status, listed);
    let row = |i: usize| (n[i].ssid.as_str(), n[i].connected, n[i].saved, n[i].away);
    assert_eq!(n.len(), 3);
    assert_eq!(row(0), ("Connect", true, true, false));
    assert_eq!(row(1), ("Cafe", false, false, false));
    assert_eq!(row(2), ("Sobaka 2", false, true, true));
}

/// Wait for the terminal event of the only running job.
fn terminal(driver: &WifiDriver) -> Option<Event> {
    let start = Instant::now();
    while !driver.job.borrow().as_ref()?.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(5));
    }
    driver.poll()
}

#[test]
fn a_session_states_which_operations_it_supports() {
    let supported = |driver: &WifiDriver| changes().map(|o| driver.supports(&o));
    let development = WifiDriver::new();
    assert_eq!(supported(&development), [true, true, true, false]);
    assert_eq!(
        development.send(Operation::Reconnect),
        Err(Refusal::Unsupported)
    );

    let dir = scratch("supports");
    let uid = fs::metadata(&dir).unwrap().uid();
    let lock = dir.join("wifi.lock");
    fs::write(&lock, "").unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
    let session = WifiDriver::with(Station::detect(&dir, uid), false);
    assert_eq!(supported(&session), [true; 4]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_running_operation_refuses_others_and_ends_once() {
    let driver = WifiDriver::new();
    assert!(driver.spawn(|cancelled| {
        while !cancelled.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(1));
        }
        Some(Event::Error(Failure::Unavailable))
    }));
    for operation in changes().into_iter().take(3) {
        assert_eq!(driver.send(operation), Err(Refusal::Busy));
    }
    assert!(driver.poll().is_none());
    driver.cancel();
    assert!(matches!(
        terminal(&driver),
        Some(Event::Error(Failure::Unavailable))
    ));
    assert!(driver.poll().is_none() && !driver.busy());

    assert!(driver.spawn(|_| panic!("a failed worker still reports a result")));
    assert!(matches!(
        terminal(&driver),
        Some(Event::Error(Failure::Unavailable))
    ));
    assert!(driver.poll().is_none() && !driver.busy());
}

#[test]
fn a_lost_client_cancels_its_operation() {
    let (sent, seen) = std::sync::mpsc::channel();
    let driver = WifiDriver::new();
    assert!(driver.spawn(move |cancelled| {
        let start = Instant::now();
        while !cancelled.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(1));
        }
        sent.send(cancelled.load(Ordering::Acquire)).unwrap();
        None
    }));
    drop(driver);
    assert!(seen.recv_timeout(Duration::from_secs(6)).unwrap());
}

#[test]
fn malformed_input_ends_before_any_radio_command() {
    let dir = scratch("malformed");
    let uid = fs::metadata(&dir).unwrap().uid();
    let conf = dir.join("wpa_supplicant.conf");
    let run = |command| {
        let mut ctrl = Control::at(Path::new("/nonexistent")).ok().unwrap();
        let result = dispatch(command, &mut ctrl, &conf, uid, None, |_, _| panic!("lease"));
        assert!(ctrl.command.borrow().is_none() && ctrl.events.is_none());
        result.err().unwrap()
    };
    let connect = |ssid: &str, password: &str, security| Command::Connect {
        ssid: ssid.into(),
        password: password.into(),
        security,
        hidden: false,
    };
    for (command, expected) in [
        (connect("", "", Security::Open), Failure::Unsupported),
        (
            connect(&"a".repeat(33), "", Security::Open),
            Failure::Unsupported,
        ),
        (connect("a\nb", "", Security::Open), Failure::Unsupported),
        (
            connect("test", "password", Security::Wpa3),
            Failure::Unsupported,
        ),
        (
            connect("test", &"x".repeat(65), Security::Wpa2),
            Failure::Password,
        ),
        (
            Command::Saved {
                ssid: "x".repeat(4096),
            },
            Failure::Unavailable,
        ),
        (Command::Forget { ssid: "\0".into() }, Failure::Forget),
    ] {
        assert_eq!(run(command), expected);
    }
    assert!(!conf.exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_dropped_scan_is_requested_again() {
    let path = PathBuf::from(format!("/tmp/air-wifi-rescan-{}", std::process::id()));
    let _ = fs::remove_file(&path);
    let server = UnixDatagram::bind(&path).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    let client = path.clone();
    let worker = thread::spawn(move || Control::at(&client)?.scan(&[]));
    let mut monitor = None;
    let mut scans = 0;
    loop {
        let mut buf = [0; 64];
        let (n, sender) = server.recv_from(&mut buf).unwrap();
        let sender = sender.as_pathname().unwrap();
        let reply = match &buf[..n] {
            b"ATTACH" => {
                monitor = Some(sender.to_path_buf());
                "OK\n"
            }
            b"SCAN" => {
                scans += 1;
                "OK\n"
            }
            b"SCAN_RESULTS" => "bssid / frequency / signal level / flags / ssid\n",
            b"STATUS" => "wpa_state=COMPLETED\n",
            _ => panic!("unexpected command"),
        };
        server.send_to(reply.as_bytes(), sender).unwrap();
        // The first request is accepted, but its scan never runs.
        if &buf[..n] == b"SCAN" && scans == 2 {
            let event = b"<3>CTRL-EVENT-SCAN-RESULTS";
            server.send_to(event, monitor.as_ref().unwrap()).unwrap();
        }
        if &buf[..n] == b"STATUS" {
            break;
        }
    }
    assert!(matches!(worker.join().unwrap(), Ok(Event::Networks(_))));
    assert_eq!(scans, 2);
    fs::remove_file(path).unwrap();
}
