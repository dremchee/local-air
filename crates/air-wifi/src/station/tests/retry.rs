use super::*;

const UP: &str = "wpa_state=COMPLETED\nid=1\nip_address=192.0.2.1\n";
const DOWN: &str = "wpa_state=DISCONNECTED\n";
const LIST: &str = "network id / ssid / bssid / flags\n1\ttest\tany\t\n";

fn retry(s: &Station, steps: &[(&str, &str)], timeout: Duration) -> Event {
    let path = s.dir.join("retry");
    let server = UnixDatagram::bind(&path).unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let driver = WifiDriver::with(Some(s.clone()), false);
    let station = s.clone();
    let mut ctrl = Control::at(&path).ok().unwrap();
    assert!(driver.spawn(move |cancelled| {
        ctrl.cancelled = cancelled;
        Some(
            station
                .reconnect(&ctrl, &station.dir.join("wpa_supplicant.conf"), timeout)
                .unwrap_or_else(Event::Error),
        )
    }));
    assert_eq!(driver.send(Operation::Reconnect), Err(Refusal::Busy));
    for &(cmd, reply) in steps {
        let mut buf = [0; 128];
        let (n, peer) = server.recv_from(&mut buf).unwrap();
        assert_eq!(&buf[..n], cmd.as_bytes());
        if reply == "cancel" {
            driver.cancel();
        }
        if reply == "recovered" {
            assert!(s.file().ok().unwrap().try_lock().is_ok());
        }
        let answer = match reply {
            "lease" => {
                fs::write(s.dir.join("clock.lease"), "updated\n").unwrap();
                UP
            }
            "recovered" => UP,
            "cancel" => DOWN,
            other => other,
        };
        server
            .send_to(answer.as_bytes(), peer.as_pathname().unwrap())
            .unwrap();
    }
    let start = Instant::now();
    let event = loop {
        if let Some(e) = driver.poll() {
            break e;
        }
        assert!(start.elapsed() < Duration::from_secs(2));
        thread::sleep(Duration::from_millis(5));
    };
    server.set_nonblocking(true).unwrap();
    assert!(server.recv(&mut [0; 128]).is_err());
    fs::remove_file(path).unwrap();
    event
}

#[test]
fn retry_checks_session_and_never_acts_on_interrupted_or_forgotten_profiles() {
    for driver in [WifiDriver::new(), WifiDriver::scan_only()] {
        let refused = driver.send(Operation::Reconnect);
        assert_eq!(refused, Err(Refusal::Unsupported));
    }
    fixture("retry-guard", |s| {
        let blocked = |steps: &[(&str, &str)]| {
            assert!(matches!(
                retry(s, steps, RESUME_WAIT),
                Event::Error(Failure::Unavailable)
            ))
        };
        blocked(&[]);
        fs::write(s.attempted(), []).unwrap();
        s.begin("first").ok().unwrap();
        blocked(&[]);
        s.finish().ok().unwrap();
        fs::write(s.dir.join(ACTIVE), []).unwrap();
        blocked(&[("STATUS", DOWN)]);
        fs::write(s.dir.join("station.stop"), []).unwrap();
        blocked(&[]);
    });
}

#[test]
fn retry_waits_for_dhcp_without_mutations_and_supports_cancel_and_timeout() {
    fixture("retry-wait", |s| {
        fs::write(s.attempted(), []).unwrap();
        assert!(matches!(
            retry(s, &[("STATUS", UP)], RESUME_WAIT),
            Event::Connected
        ));
        assert!(matches!(
            retry(
                s,
                &[
                    ("STATUS", "wpa_state=ASSOCIATING\nip_address=192.0.2.1\n"),
                    ("STATUS", "wpa_state=COMPLETED\nip_address=169.254.1.1\n"),
                    ("STATUS", "recovered")
                ],
                RESUME_WAIT
            ),
            Event::Connected
        ));
        assert!(matches!(
            retry(s, &[("STATUS", "cancel")], RESUME_WAIT),
            Event::Error(Failure::Unavailable)
        ));
        assert!(matches!(
            retry(
                s,
                &[("STATUS", "wpa_state=COMPLETED\n")],
                Duration::from_millis(150)
            ),
            Event::Error(Failure::Timeout)
        ));
    });
}

#[test]
fn retry_only_once_for_enabled_oem_or_committed_local_network() {
    fixture("retry-offline", |s| {
        fs::write(s.attempted(), []).unwrap();
        save(&s.dir.join("wpa_supplicant.conf"), &[profile()])
            .ok()
            .unwrap();
        for tag in ["FAIL", TAG] {
            if tag == TAG {
                fs::write(s.dir.join(ACTIVE), []).unwrap();
                s.mark_local().ok().unwrap();
            }
            assert!(matches!(
                retry(
                    s,
                    &[
                        ("STATUS", DOWN),
                        ("LIST_NETWORKS", LIST),
                        ("GET_NETWORK 1 id_str", tag),
                        ("GET_NETWORK 1 disabled", "0"),
                        ("STATUS", "wpa_state=INACTIVE\n"),
                        ("RECONNECT", "OK"),
                        ("STATUS", DOWN),
                        ("STATUS", "recovered"),
                    ],
                    RESUME_WAIT
                ),
                Event::Connected
            ));
        }
    });
}

#[test]
fn retry_rechecks_state_and_rejects_disabled_or_uncommitted_entries() {
    fixture("retry-state", |s| {
        fs::write(s.attempted(), []).unwrap();
        save(&s.dir.join("wpa_supplicant.conf"), &[profile()])
            .ok()
            .unwrap();
        let mut steps = vec![
            ("STATUS", DOWN),
            ("LIST_NETWORKS", LIST),
            ("GET_NETWORK 1 id_str", TAG),
        ];
        assert!(matches!(
            retry(s, &steps, RESUME_WAIT),
            Event::Error(Failure::Unavailable)
        ));
        steps[2].1 = "FAIL";
        steps.push(("GET_NETWORK 1 disabled", "1"));
        assert!(matches!(
            retry(s, &steps, RESUME_WAIT),
            Event::Error(Failure::Unavailable)
        ));
        steps[3].1 = "0";
        steps.push(("STATUS", UP));
        assert!(matches!(retry(s, &steps, RESUME_WAIT), Event::Connected));
    });
}

#[test]
fn retry_lets_the_supplicant_choose_only_between_saved_networks() {
    fixture("retry-multiple", |s| {
        fs::write(s.attempted(), []).unwrap();
        let path = s.dir.join("wpa_supplicant.conf");
        save(&path, &[profile()]).ok().unwrap();
        let list = format!("{LIST}2\tother\tany\t\n");
        let mut steps = vec![
            ("STATUS", DOWN),
            ("LIST_NETWORKS", list.as_str()),
            ("GET_NETWORK 1 id_str", "FAIL"),
            ("GET_NETWORK 1 disabled", "0"),
            ("GET_NETWORK 2 id_str", "FAIL"),
            ("GET_NETWORK 2 disabled", "0"),
        ];
        // An enabled network that is not saved could be selected instead.
        assert!(matches!(
            retry(s, &steps, RESUME_WAIT),
            Event::Error(Failure::Unavailable)
        ));
        steps[5].1 = "1";
        steps.push(("STATUS", UP));
        assert!(matches!(retry(s, &steps, RESUME_WAIT), Event::Connected));

        let other = Profile::new("other".into(), String::new(), Security::Open, false)
            .ok()
            .unwrap();
        save(&path, &[profile(), other]).ok().unwrap();
        steps[5].1 = "0";
        assert!(matches!(retry(s, &steps, RESUME_WAIT), Event::Connected));
    });
}

#[test]
fn retry_does_not_confirm_a_leftover_address_before_dhcp_finishes() {
    fixture("retry-lease", |s| {
        fs::write(s.attempted(), []).unwrap();
        let marker = s.dir.join("clock.lease");
        fs::write(&marker, []).unwrap();
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(
            retry(s, &[("STATUS", UP)], Duration::from_millis(150)),
            Event::Error(Failure::Timeout)
        ));
        assert_eq!(fs::read(&marker).unwrap(), b"");
        assert!(matches!(
            retry(s, &[("STATUS", UP), ("STATUS", "lease")], RESUME_WAIT),
            Event::Connected
        ));
    });
}
