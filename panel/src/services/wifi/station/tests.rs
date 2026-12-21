use super::*;
use std::os::unix::fs::PermissionsExt;

mod retry;

const RESUME_WAIT: Duration = Duration::from_secs(2);

fn fixture(name: &str, run: impl FnOnce(&Station)) {
    let dir = PathBuf::from(format!(
        "/tmp/air-station-test-{}-{name}",
        std::process::id()
    ));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let uid = fs::metadata(&dir).unwrap().uid();
    assert!(Station::detect(&dir, uid).is_none());
    let lock = dir.join("wifi.lock");
    fs::write(&lock, []).unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
    run(&Station::detect(&dir, uid).unwrap());
    fs::remove_dir_all(dir).unwrap();
}

/// Temporary siblings of `path` written by `crate::app::profile::temporary`.
fn staged(path: &Path) -> Vec<PathBuf> {
    let prefix = format!("{}.tmp-", path.file_stem().unwrap().to_str().unwrap());
    fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(&prefix)
        })
        .collect()
}

fn profile() -> Profile {
    Profile::new("test".into(), String::new(), Security::Open, false)
        .ok()
        .unwrap()
}

#[test]
fn only_a_private_session_can_change_networks() {
    fixture("guard", |s| {
        let cancelled = AtomicBool::new(false);
        let held = s.lock(&cancelled).ok().unwrap();
        assert!(s.file().ok().unwrap().try_lock().is_err());
        drop(held);
        assert!(s.lock(&cancelled).is_ok());
        fs::write(s.dir.join("panel.stop"), []).unwrap();
        assert!(s.lock(&cancelled).is_err());
        fs::set_permissions(s.dir.join("wifi.lock"), fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Station::detect(&s.dir, s.uid).is_none());
    });
}

// One untagged network, an optional app profile with the same SSID,
// and one newly added candidate. Reject all unexpected commands.
fn radio(
    s: &Station,
    old: Option<&'static str>,
    use_radio: impl FnOnce(&mut Control),
) -> Vec<String> {
    radio_with(s, old, || Some("192.0.2.1"), None, use_radio)
}

fn radio_with(
    s: &Station,
    mut old: Option<&'static str>,
    address: impl Fn() -> Option<&'static str> + Send + 'static,
    mut reject_once: Option<&'static str>,
    use_radio: impl FnOnce(&mut Control),
) -> Vec<String> {
    let path = s.dir.join("wpa");
    let socket = UnixDatagram::bind(&path).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let worker = thread::spawn(move || {
        let mut trace = Vec::new();
        let mut current = if old.is_some() { 2 } else { 1 };
        let mut next = 3;
        loop {
            let mut buf = [0; 512];
            let (len, peer) = socket.recv_from(&mut buf).unwrap();
            let cmd = std::str::from_utf8(&buf[..len]).unwrap();
            let answer = match cmd {
                "end" => return trace,
                "DETACH" => continue,
                cmd if Some(cmd) == reject_once => {
                    reject_once = None;
                    "FAIL\n".into()
                }
                "PING" => "PONG\n".into(),
                "LIST_NETWORKS" => format!(
                    "network id / ssid / bssid / flags\n1\ttest\tany\t\n{}",
                    old.map(|name| format!("2\t{name}\tany\t\n"))
                        .unwrap_or_default()
                ),
                "GET_NETWORK 1 id_str" => "FAIL".into(),
                "GET_NETWORK 2 id_str" | "GET_NETWORK 3 id_str" => TAG.into(),
                "GET_NETWORK 2 disabled" => "0".into(),
                "STATUS" => match address() {
                    None => "wpa_state=SCANNING\n".into(),
                    Some(ipv4) => {
                        format!("wpa_state=COMPLETED\nid={current}\nip_address={ipv4}\n")
                    }
                },
                "ADD_NETWORK" => {
                    next += 1;
                    (next - 1).to_string()
                }
                "ENABLE_NETWORK 3" => {
                    current = 3;
                    "OK".into()
                }
                "REMOVE_NETWORK 2" => {
                    old = None;
                    if current == 2 {
                        current = 1;
                    }
                    "OK".into()
                }
                "REMOVE_NETWORK 1" => {
                    if current == 1 {
                        current = 0;
                    }
                    "OK".into()
                }
                "REMOVE_NETWORK 3" => {
                    current = if old.is_some() { 2 } else { 1 };
                    "OK".into()
                }
                "REMOVE_NETWORK all" | "ATTACH" | "REASSOCIATE" => "OK\n".into(),
                // The fallback copies of other saved networks.
                "ENABLE_NETWORK 1" | "ENABLE_NETWORK 4" => "OK".into(),
                cmd if ["SET_NETWORK 1 ", "SET_NETWORK 3 ", "SET_NETWORK 4 "]
                    .iter()
                    .any(|prefix| cmd.starts_with(prefix)) =>
                {
                    "OK".into()
                }
                _ => panic!("unexpected radio command"),
            };
            trace.push(cmd.into());
            socket
                .send_to(answer.as_bytes(), peer.as_pathname().unwrap())
                .unwrap();
        }
    });
    let mut ctrl = Control::at(&path).ok().unwrap();
    use_radio(&mut ctrl);
    UnixDatagram::unbound()
        .unwrap()
        .send_to(b"end", &path)
        .unwrap();
    let trace = worker.join().unwrap();
    drop(ctrl);
    fs::remove_file(path).unwrap();
    trace
}

#[test]
fn waiting_for_dhcp_does_not_replace_a_saved_network() {
    fixture("lease-hold", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        fs::write(s.dir.join(ACTIVE), []).unwrap();
        assert!(save(&path, &[profile()]).is_ok());
        let saved = fs::read(&path).unwrap();
        let marker = s.dir.join("clock.lease");
        let check = |ready| {
            let mut sample = Observation {
                link: Link::Online(Some(3)),
                association: Association::Connected("test".into()),
                ..Default::default()
            };
            sample.check_lease(s);
            assert_eq!(
                sample.link,
                if ready {
                    Link::Online(Some(3))
                } else {
                    Link::NoAddress
                }
            );
            let trace = radio(s, Some("test"), |ctrl| {
                let result = dispatch(
                    Command::Saved {
                        ssid: "test".into(),
                    },
                    ctrl,
                    &path,
                    s.uid,
                    Some(s),
                    |_, _| panic!("duplicate DHCP"),
                );
                if ready {
                    assert!(matches!(result, Ok(Event::Connected)));
                } else {
                    assert!(matches!(result, Err(Failure::Unavailable)));
                }
            });
            assert!(trace
                .iter()
                .all(|c| c == "STATUS" || c == "LIST_NETWORKS" || c.starts_with("GET_NETWORK ")));
            assert_eq!(fs::read(&path).unwrap(), saved);
        };
        check(true);
        fs::write(&marker, []).unwrap();
        fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
        check(false);
        fs::write(&marker, "confirmed\n").unwrap();
        check(true);
    });
}

#[test]
fn switch_and_return_commit_only_after_matching_lease() {
    fixture("switch", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        let active = s.dir.join(ACTIVE);
        fs::write(active, []).unwrap();
        assert!(save(&path, &[profile()]).is_ok());
        let other = "lab";
        for (cmd, before, after, old_ip, new_ip) in [
            (
                Command::Connect {
                    ssid: other.into(),
                    password: String::new(),
                    security: Security::Open,
                    hidden: true,
                },
                "test",
                other,
                "192.0.2.10",
                "198.51.100.10",
            ),
            (
                Command::Saved {
                    ssid: "test".into(),
                },
                other,
                "test",
                "198.51.100.10",
                "192.0.2.10",
            ),
        ] {
            let address = Arc::new(std::sync::Mutex::new(old_ip));
            let observed = address.clone();
            let lease = s.dir.join("clock.lease");
            fs::write(&lease, []).unwrap();
            fs::set_permissions(&lease, fs::Permissions::from_mode(0o600)).unwrap();
            let stored = path.clone();
            let uid = s.uid;
            let seen = std::cell::Cell::new(false);
            let trace = radio_with(
                s,
                Some(before),
                move || {
                    let ip = *observed.lock().unwrap();
                    // The kernel has the next IP before the DHCP script
                    // finishes DNS. The previous profile must still own the file.
                    if ip == new_ip && seen.replace(true) {
                        assert_eq!(
                            profiles(&stored, uid).ok().unwrap().last().unwrap().ssid,
                            before
                        );
                        fs::write(&lease, "updated\n").unwrap();
                    }
                    Some(ip)
                },
                None,
                |ctrl| {
                    let mut actions = Vec::new();
                    let result = dispatch(cmd, ctrl, &path, s.uid, Some(s), |c, id| {
                        lease_with(c, id, Some(99), Some(s), |action| {
                            assert_eq!(profiles(&path, s.uid)?.last().unwrap().ssid, before);
                            assert!(s.file()?.try_lock().is_err());
                            actions.push(action);
                            *address.lock().unwrap() = match action {
                                Dhcp::Release(99) => "",
                                Dhcp::Renew(99) => new_ip,
                                _ => panic!("unexpected DHCP action"),
                            };
                            Ok(())
                        })
                    });
                    assert!(matches!(result, Ok(Event::Connected)));
                    assert!(actions == [Dhcp::Release(99), Dhcp::Renew(99)]);
                    assert_eq!(*address.lock().unwrap(), new_ip);
                },
            );
            assert!(s.lease_ready());
            assert!(trace.iter().any(|c| c == "ENABLE_NETWORK 3"));
            // The previous network stays a fallback: the loaded copy of
            // "test", or a new entry for "lab", which has none.
            let fallback = if after == other { 1 } else { 4 };
            let id = fallback.to_string();
            let tail: Vec<_> = trace
                .iter()
                .skip_while(|c| *c != "ENABLE_NETWORK 3")
                .filter(|c| c.split(' ').nth(1) == Some(&id))
                .collect();
            assert!(tail.contains(&&format!("SET_NETWORK {id} priority 0")));
            assert_eq!(tail.last().unwrap(), &&format!("ENABLE_NETWORK {id}"));
            let text = fs::read_to_string(&path).unwrap();
            assert!(!text.contains("disabled"));
            assert_eq!(text.matches("priority=1").count(), 1);
            let entries = profiles(&path, s.uid).ok().unwrap();
            assert_eq!(entries.len(), 2);
            assert_eq!(entries.last().unwrap().ssid, after);
            assert!(entries.iter().any(|p| p.ssid == other && p.hidden));
            assert_eq!(fs::read_to_string(s.dir.join("wifi.dhcp")).unwrap(), "3");
            assert_eq!(fs::read(s.attempted()).unwrap(), b"local");
            assert!(s.lock(&AtomicBool::new(false)).is_ok());
            assert!(!s.interrupted().ok().unwrap());
        }
    });
}

#[test]
fn failed_lease_cancel_or_failed_save_preserves_previous_profile() {
    for reason in ["lease", "cancel", "save", "cancel_at_commit"] {
        fixture(reason, |s| {
            let path = s.dir.join("wpa_supplicant.conf");
            assert!(save(&path, &[profile()]).is_ok());
            let original = fs::read(&path).unwrap();
            let active = s.dir.join(ACTIVE);
            fs::write(&active, []).unwrap();
            let trace = radio(s, Some("test"), |ctrl| {
                let result = activate_with(
                    ctrl,
                    &profile(),
                    &active,
                    Some(s),
                    |c, _| {
                        if reason == "lease" {
                            return Err(Failure::Timeout);
                        }
                        if reason == "cancel" {
                            c.cancelled.store(true, Ordering::Release);
                        }
                        Ok(())
                    },
                    |c| {
                        if reason == "cancel_at_commit" {
                            return save_if_active(&path, &[], None, || {
                                let temp = staged(&path);
                                assert_eq!(temp.len(), 1);
                                let staged = fs::read_to_string(&temp[0]).unwrap();
                                assert!(!staged.contains("network={"));
                                assert_eq!(fs::read(&path).unwrap(), original);
                                c.cancelled.store(true, Ordering::Release);
                                c.running()
                            });
                        }
                        assert_eq!(reason, "save");
                        Err(Failure::Unavailable)
                    },
                );
                assert!(result.is_err());
            });
            assert!(trace.ends_with(&["REMOVE_NETWORK 3".into(), "REASSOCIATE".into()]));
            assert!(!trace.iter().any(|c| c == "REMOVE_NETWORK 2"));
            assert!(staged(&path).is_empty());
            assert_eq!(fs::read(path).unwrap(), original);
            assert!(active.is_file());
            assert_eq!(
                fs::read_to_string(s.dir.join("wifi.dhcp")).unwrap(),
                "renew"
            );
            assert!(!s.interrupted().ok().unwrap());
        });
    }
}

#[test]
fn association_lost_during_dhcp_restores_the_previous_profile() {
    fixture("lost-association", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        assert!(save(&path, &[profile()]).is_ok());
        let original = fs::read(&path).unwrap();
        fs::write(s.dir.join(ACTIVE), []).unwrap();
        let address = Arc::new(std::sync::Mutex::new(Some("192.0.2.10")));
        let observed = address.clone();
        let trace = radio_with(
            s,
            Some("test"),
            move || *observed.lock().unwrap(),
            None,
            |ctrl| {
                let result = dispatch(
                    Command::Connect {
                        ssid: "lab".into(),
                        password: String::new(),
                        security: Security::Open,
                        hidden: false,
                    },
                    ctrl,
                    &path,
                    s.uid,
                    Some(s),
                    |c, id| {
                        lease_with(c, id, Some(99), Some(s), |action| {
                            assert!(action == Dhcp::Release(99));
                            *address.lock().unwrap() = None;
                            Ok(())
                        })
                    },
                );
                assert!(matches!(result, Err(Failure::Connection)));
                *address.lock().unwrap() = Some("");
                let state = ctrl.request("STATUS").ok().unwrap();
                assert_eq!(connected(&state), Some(2));
                assert!(!has_ip(&state));
            },
        );
        assert!(trace.ends_with(&[
            "REMOVE_NETWORK 3".into(),
            "REASSOCIATE".into(),
            "STATUS".into()
        ]));
        assert_eq!(fs::read(path).unwrap(), original);
        assert_eq!(
            fs::read_to_string(s.dir.join("wifi.dhcp")).unwrap(),
            "renew"
        );
        assert!(!s.interrupted().ok().unwrap());
    });
}

#[test]
fn cold_start_leaves_the_loaded_configuration_alone() {
    fixture("cold", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        assert!(save(&path, &[profile()]).is_ok());
        for _ in 0..2 {
            assert!(s
                .resume_with(&path, Arc::default(), RESUME_WAIT, || panic!(
                    "startup opened radio"
                ))
                .is_ok());
            assert_eq!(fs::read(s.attempted()).unwrap(), b"");
            assert!(!s.dir.join("wifi.dhcp").exists());
            assert!(!s.dir.join(ACTIVE).exists());
            assert!(!s.needs_resume());
        }
        let driver = WifiDriver::with(Some(s.clone()), false);
        assert!(driver.stop());
    });
}

#[test]
fn restarted_supplicant_releases_the_session_and_exec_keeps_it() {
    for (restarted, returns) in [(true, true), (true, false), (false, true)] {
        fixture("restart", |s| {
            let path = s.dir.join("wpa_supplicant.conf");
            assert!(save(&path, &[profile()]).is_ok());
            let saved = fs::read(&path).unwrap();
            fs::write(s.dir.join(ACTIVE), []).unwrap();
            let trace = radio(s, (!restarted).then_some("test"), |ctrl| {
                let mut opens = 0;
                let result = s.resume_with(&path, Arc::default(), RESUME_WAIT, || {
                    opens += 1;
                    if returns && opens >= 3 {
                        Control::at(&ctrl.server)
                    } else {
                        Err(Failure::Unavailable)
                    }
                });
                assert_eq!(result.is_ok(), returns);
                assert!(opens >= 3);
            });
            assert!(!trace
                .iter()
                .any(|c| c.starts_with("REMOVE_NETWORK") || c.starts_with("ENABLE_NETWORK")));
            assert_eq!(fs::read(&path).unwrap(), saved);
            if !returns {
                assert!(s.needs_resume());
                return;
            }
            assert!(!s.needs_resume());
            let receipt: &[u8] = if restarted { b"" } else { b"local" };
            assert_eq!(fs::read(s.attempted()).unwrap(), receipt);
            assert_eq!(s.dir.join(ACTIVE).exists(), !restarted);
        });
    }
}

#[test]
fn interrupted_candidate_is_discarded_even_for_same_ssid_or_empty_store() {
    for saved in [true, false] {
        fixture("recover", |s| {
            let path = s.dir.join("wpa_supplicant.conf");
            if saved {
                assert!(save(&path, &[profile()]).is_ok());
            }
            fs::write(s.dir.join(ACTIVE), []).unwrap();
            assert!(s.begin("first").is_ok());
            let trace = radio(s, Some("test"), |ctrl| {
                assert!(s
                    .resume_with(&path, Arc::default(), RESUME_WAIT, || Control::at(
                        &ctrl.server
                    ))
                    .is_ok());
            });
            assert!(trace.iter().any(|c| c == "REMOVE_NETWORK 2"));
            assert!(!trace.iter().any(|c| c.starts_with("ENABLE_NETWORK")));
            assert!(!s.dir.join(ACTIVE).exists());
            assert_eq!(fs::read(s.attempted()).unwrap(), b"");
            assert!(!s.interrupted().ok().unwrap());
        });
    }
}

#[test]
fn interrupted_forget_obeys_the_durable_commit() {
    for committed in [false, true] {
        fixture("forget-interrupted", |s| {
            let path = s.dir.join("wpa_supplicant.conf");
            let kept = Profile::new("lab".into(), String::new(), Security::Open, false)
                .ok()
                .unwrap();
            let entries = [kept, profile()];
            assert!(save(&path, &entries).is_ok());
            fs::write(s.dir.join(ACTIVE), []).unwrap();
            fs::write(s.attempted(), b"local").unwrap();
            assert!(s.begin("forget 1").is_ok());
            if committed {
                assert!(save(&path, &entries[..1]).is_ok());
            }
            let trace = radio(s, Some("test"), |ctrl| {
                assert!(s
                    .resume_with(&path, Arc::default(), RESUME_WAIT, || Control::at(
                        &ctrl.server
                    ))
                    .is_ok());
            });
            assert!(trace.iter().any(|c| c == "REMOVE_NETWORK 2"));
            assert!(!trace.iter().any(|c| c == "REMOVE_NETWORK 1"));
            assert!(!trace.iter().any(|c| c.starts_with("ENABLE_NETWORK")));
            assert!(!s.needs_resume());
            assert_eq!(fs::read(s.attempted()).unwrap(), b"");
            assert_eq!(
                profiles(&path, s.uid).ok().unwrap().len(),
                2 - usize::from(committed)
            );
        });
    }
}

#[test]
fn forget_drops_every_loaded_namesake_and_never_joins_another_on_panel_reload() {
    fixture("forget", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        // A leftover with the old fixed name neither blocks nor survives a save.
        let temp = path.with_extension(format!("tmp-{}-0", std::process::id()));
        fs::write(&temp, "orphan").unwrap();
        let kept = Profile::new("lab".into(), String::new(), Security::Open, false)
            .ok()
            .unwrap();
        assert!(save(&path, &[kept, profile()]).is_ok());
        assert!(!temp.exists());
        assert!(staged(&path).is_empty());
        let trace = radio(s, Some("test"), |ctrl| {
            let entries = profiles(&path, s.uid).ok().unwrap();
            assert!(s.forget(ctrl, &path, &entries[..1], "test").is_ok());
        });
        assert!(trace.ends_with(&[
            "REMOVE_NETWORK 1".into(),
            "REMOVE_NETWORK 2".into(),
            "REASSOCIATE".into()
        ]));
        assert!(profiles(&path, s.uid).is_ok_and(|v| v.len() == 1 && v[0].ssid == "lab"));
        assert_eq!(fs::read(s.attempted()).unwrap(), b"");
        assert!(s
            .resume_with(&path, Arc::default(), RESUME_WAIT, || panic!(
                "reload opened radio"
            ))
            .is_ok());
    });
}

#[test]
fn forget_of_an_idle_stock_network_leaves_the_connection() {
    fixture("forget-stock", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        let current = Profile::new("lab".into(), String::new(), Security::Open, false)
            .ok()
            .unwrap();
        assert!(save(&path, &[profile(), current]).is_ok());
        // The supplicant is on the tagged "lab" entry; "test" came from the file.
        let trace = radio(s, Some("lab"), |ctrl| {
            let entries = profiles(&path, s.uid).ok().unwrap();
            assert!(s.forget(ctrl, &path, &entries[1..], "test").is_ok());
        });
        assert!(trace.contains(&"REMOVE_NETWORK 1".to_owned()));
        assert!(!trace
            .iter()
            .any(|c| c == "REMOVE_NETWORK 2" || c == "REASSOCIATE"));
        assert!(!s.interrupted().ok().unwrap());
        assert!(profiles(&path, s.uid).is_ok_and(|v| v.len() == 1 && v[0].ssid == "lab"));
    });
}

#[test]
fn reset_forgets_every_profile_and_disconnects_loaded_networks() {
    fixture("reset-all", |s| {
        let mut defaults = crate::app::preferences::Preferences::default();
        defaults.setup_pending = true;
        let path = s.dir.join("wpa_supplicant.conf");
        let selected = s.dir.join("wifi.conf");
        let original = "country=US\nnetwork={\nssid=\"first\"\nkey_mgmt=NONE\n}\nnetwork = {\nssid=\"hidden\"\nkey_mgmt=WPA-EAP\ndisabled=1\n}\n";
        fs::write(&path, original).unwrap();
        fs::write(s.dir.join(ACTIVE), []).unwrap();
        fs::write(&selected, "ssid=first\nother=keep\n").unwrap();
        let held = s.file().ok().unwrap();
        held.try_lock().unwrap();
        let error = s.reset(&path, &s.dir, &defaults, || Ok(())).unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        drop(held);
        assert!(s
            .reset(&path, &s.dir, &defaults, || Err("write failed".into()))
            .is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert_eq!(
            fs::read_to_string(&selected).unwrap(),
            "ssid=first\nother=keep\n"
        );
        assert!(!s.interrupted().ok().unwrap());
        s.reset(&path, &s.dir, &defaults, || defaults.save(&s.dir))
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "country=US\n");
        assert_eq!(fs::read_to_string(&selected).unwrap(), "other=keep\n");
        assert!(s.needs_resume());
        let trace = radio(s, Some("saved"), |ctrl| {
            s.recover(ctrl, &path).ok().unwrap()
        });
        assert_eq!(trace, ["REMOVE_NETWORK all"]);
        assert!(!s.dir.join(ACTIVE).exists());
        assert!(!s.needs_resume());
    });
}

#[test]
fn reset_refuses_unrecoverable_files_before_touching_the_selected_network() {
    fixture("invalid-reset", |s| {
        let defaults = crate::app::preferences::Preferences::default();
        let path = s.dir.join("wpa_supplicant.conf");
        let selected = s.dir.join("wifi.conf");
        fs::write(&selected, "ssid=first\n").unwrap();
        let original = fs::metadata(&selected).unwrap().ino();
        for malformed in [
            "network={\nssid=\"first\"\n".to_owned(),
            "network={\nnetwork={\n}\npsk=\"leftover\"\n}\n".to_owned(),
            "#".repeat(32_769),
        ] {
            fs::write(&path, &malformed).unwrap();
            assert!(s
                .reset(&path, &s.dir, &defaults, || panic!("unexpected save"))
                .is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), malformed);
            assert_eq!(fs::metadata(&selected).unwrap().ino(), original);
            assert!(!s.pending().exists());
        }
    });
}

#[test]
fn interrupted_reset_keeps_unsupported_networks_until_the_disk_commit() {
    fixture("interrupted-reset", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        fs::write(
            &path,
            "network = { # disabled\nkey_mgmt=WPA-EAP\ndisabled=1\n}\n",
        )
        .unwrap();
        fs::write(s.dir.join(ACTIVE), []).unwrap();
        s.mark_local().ok().unwrap();
        s.begin("reset").ok().unwrap();
        let trace = radio(s, Some("saved"), |ctrl| {
            assert!(s.recover(ctrl, &path).is_ok());
        });
        assert!(trace.is_empty());
        assert!(s.dir.join(ACTIVE).exists());
        assert_eq!(fs::read(s.attempted()).unwrap(), b"local");
        assert!(!s.pending().exists());
    });
}

#[test]
fn panel_restart_finishes_reset_before_radio_cleanup() {
    fixture("warm-reset", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        fs::write(&path, "country=US\nnetwork={\nssid=\"saved\"\n}\n").unwrap();
        let mut defaults = crate::app::preferences::Preferences::default();
        defaults.setup_pending = true;
        defaults.co2_calibration_run = 27;
        let interrupted = std::panic::catch_unwind(|| {
            let _ = s.reset(&path, &s.dir, &defaults, || panic!("panel stopped"));
        });
        assert!(interrupted.is_err());
        assert!(crate::app::reset::pending(&s.dir).unwrap());
        assert_eq!(fs::read(s.pending()).unwrap(), b"reset");
        fs::write(s.pending(), "forget 1").unwrap();
        assert!(s.recover_reset(&s.dir, &path).is_err());
        assert!(crate::app::reset::pending(&s.dir).unwrap());
        fs::write(s.pending(), "reset").unwrap();
        s.recover_reset(&s.dir, &path).unwrap();
        assert!(!crate::app::reset::pending(&s.dir).unwrap());
        assert_eq!(
            crate::app::preferences::Preferences::load_station(&s.dir, "").unwrap(),
            defaults
        );
        assert_eq!(fs::read(&path).unwrap(), b"country=US\n");
        assert!(s.needs_resume());
        let trace = radio(s, Some("saved"), |ctrl| {
            s.recover(ctrl, &path).ok().unwrap()
        });
        assert_eq!(trace, ["REMOVE_NETWORK all"]);
        assert!(!s.needs_resume());
    });
}

#[test]
fn reset_requires_compatible_supervisor_and_confirmed_installation() {
    fixture("reset-support", |s| {
        let version = Some(device_paths::RESET_MARKER.as_ref());
        for other in [None, Some(".reset-v0".as_ref())] {
            assert_eq!(
                check_reset_support(other, &s.dir).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        }
        for name in ["install", "trial"] {
            fs::write(s.dir.join(name), []).unwrap();
            assert_eq!(
                check_reset_support(version, &s.dir).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
            fs::remove_file(s.dir.join(name)).unwrap();
        }
        check_reset_support(version, &s.dir).unwrap();
    });
}

#[test]
fn only_a_current_report_of_a_working_connection_replaces_a_look() {
    use device_paths::session::{wifi_report, WIFI_STATUS};
    fixture("report", |s| {
        let path = s.dir.join(WIFI_STATUS);
        let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        let now = now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000;
        let online = "wpa_state=COMPLETED\nid=1\nssid=home\nip_address=192.0.2.1\n";
        let write = |status: &str, at| {
            let _ = fs::remove_file(&path);
            fs::write(&path, wifi_report(status, at)).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        };
        let seen = || Observation::reported(s, || Some(2));
        // An older supervisor leaves no report.
        assert!(seen().is_none());

        write(online, now);
        let sample = seen().unwrap();
        assert_eq!(sample.link, Link::Online(Some(2)));
        assert_eq!(sample.address, Some([192, 0, 2, 1].into()));
        assert!(matches!(sample.association, Association::Connected(ssid) if ssid == "home"));

        for changing in [
            "wpa_state=ASSOCIATING\n",
            "wpa_state=DISCONNECTED\n",
            "wpa_state=COMPLETED\nid=1\nssid=home\n",
            "",
        ] {
            write(changing, now);
            assert!(seen().is_none(), "{changing:?}");
        }
        write(online, now.saturating_sub(60_000));
        assert!(seen().is_none());
        write(online, now);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(seen().is_none());

        // A change of network starts with the lock.
        write(online, now);
        drop(s.lock(&AtomicBool::new(false)).ok().unwrap());
        assert!(seen().is_none() && !path.exists());
    });
}
