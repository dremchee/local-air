use super::*;
use crate::station::tests::{fixture, radio};
use std::sync::mpsc;

fn join() -> Operation {
    Operation::Edit(Command::Connect {
        ssid: "Дом \"1\"".into(),
        password: "pass \\ word".into(),
        security: Security::Wpa2,
        hidden: true,
    })
}

/// Answer `clients` connections with `run` while `client` works.
fn served<T>(
    s: &Station,
    clients: usize,
    run: impl Fn(Option<Operation>, Arc<AtomicBool>) -> Result<Option<Event>> + Send,
    client: impl FnOnce() -> T,
) -> T {
    let listener = listen(&s.dir).unwrap();
    let result = thread::scope(|scope| {
        scope.spawn(move || {
            for _ in 0..clients {
                let _ = answer(&listener.accept().unwrap().0, &run);
            }
        });
        client()
    });
    fs::remove_file(s.dir.join(SOCKET)).unwrap();
    result
}

fn wait(cancelled: &AtomicBool) {
    let start = Instant::now();
    while !cancelled.load(Ordering::Acquire) {
        assert!(start.elapsed() < Duration::from_secs(5), "not cancelled");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_request_and_each_result_cross_the_socket() {
    fixture("service", |s| {
        let quiet = AtomicBool::new(false);
        let run = |command, _| {
            assert!(
                matches!(command, Some(Operation::Edit(Command::Connect { ssid, password, security: Security::Wpa2, hidden: true }))
                if ssid == "Дом \"1\"" && password == "pass \\ word")
            );
            Ok(Some(Event::Connected))
        };
        let result = served(s, 1, run, || delegate(s, join(), &quiet));
        assert!(matches!(result, Ok(Ok(Event::Connected))));
        for failure in [
            Failure::Password,
            Failure::Timeout,
            Failure::Unavailable,
            Failure::Unsupported,
            Failure::Forget,
            Failure::Connection,
        ] {
            let result = served(
                s,
                1,
                move |_, _| Err(failure),
                || delegate(s, join(), &quiet),
            );
            assert!(matches!(result, Ok(Err(e)) if e == failure));
        }
    });
}

#[test]
fn every_change_of_network_reaches_the_supervisor() {
    fixture("each-request", |s| {
        let quiet = AtomicBool::new(false);
        let run = |operation, _| match operation {
            Some(Operation::Edit(Command::Saved { ssid })) if ssid == "a" => {
                Ok(Some(Event::Connected))
            }
            Some(Operation::Edit(Command::Forget { ssid })) if ssid == "b" => {
                Ok(Some(Event::Forgotten))
            }
            Some(Operation::Reconnect) => Err(Failure::Timeout),
            None => Ok(None),
            _ => panic!("another operation"),
        };
        served(s, 4, run, || {
            let ask = |operation| delegate(s, operation, &quiet);
            let saved = ask(Command::Saved { ssid: "a".into() }.into());
            assert!(matches!(saved, Ok(Ok(Event::Connected))));
            let forgotten = ask(Command::Forget { ssid: "b".into() }.into());
            assert!(matches!(forgotten, Ok(Ok(Event::Forgotten))));
            let retry = ask(Operation::Reconnect);
            assert!(matches!(retry, Ok(Err(Failure::Timeout))));
            assert!(recover(s, &quiet));
        });
    });
}

#[test]
fn a_session_without_the_service_leaves_the_command_to_the_panel() {
    fixture("no-service", |s| {
        let quiet = AtomicBool::new(false);
        let returned = |result| {
            matches!(
                result,
                Err(Operation::Edit(Command::Connect { hidden: true, .. }))
            )
        };
        assert!(returned(delegate(s, join(), &quiet)));
        // A socket that others could use, and one that nobody serves.
        let listener = listen(&s.dir).unwrap();
        let path = s.dir.join(SOCKET);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(returned(delegate(s, join(), &quiet)));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        drop(listener);
        assert!(returned(delegate(s, join(), &quiet)));
        fs::remove_file(path).unwrap();
        assert!(!recover(s, &quiet));
        // Other operations stay with the panel.
        let result = served(
            s,
            0,
            |_, _| panic!(),
            || delegate(s, Command::Scan.into(), &quiet),
        );
        assert!(matches!(result, Err(Operation::Edit(Command::Scan))));
    });
}

#[test]
fn an_unknown_request_is_refused_without_running() {
    fixture("unknown", |s| {
        let connect = r#"{"connect":{"ssid":"a","password":"","security":"Open","hidden":false}}"#;
        let extra = connect.replace("\"hidden\"", "\"priority\":1,\"hidden\"");
        for line in ["{\"scan\":{}}", "", "connect", &extra] {
            let reply = served(
                s,
                1,
                |_, _| panic!("ran an unknown request"),
                || {
                    let mut stream = s.service().unwrap();
                    stream.write_all(format!("{line}\n").as_bytes()).unwrap();
                    let mut reply = String::new();
                    stream.read_to_string(&mut reply).unwrap();
                    reply
                },
            );
            assert_eq!(reply, "\"refused\"\n", "{line}");
        }
    });
}

#[test]
fn a_cancelled_or_lost_panel_stops_the_operation() {
    fixture("cancel", |s| {
        let cancelled = AtomicBool::new(false);
        let (started, running) = mpsc::channel();
        let (undone, rollback) = mpsc::channel();
        let run = |_, stop: Arc<AtomicBool>| {
            started.send(()).unwrap();
            wait(&stop);
            // The return to the previous network takes time.
            thread::sleep(Duration::from_millis(300));
            undone.send(()).unwrap();
            Err(Failure::Unavailable)
        };
        served(s, 2, run, || {
            let result = thread::scope(|scope| {
                let client = scope.spawn(|| delegate(s, join(), &cancelled));
                running.recv().unwrap();
                cancelled.store(true, Ordering::Release);
                client.join().unwrap()
            });
            assert!(matches!(result, Ok(Err(Failure::Unavailable))));
            rollback.try_recv().expect("the panel did not wait");

            // A panel that dies closes the connection.
            let stream = s.service().unwrap();
            let request = Request::new(join()).ok().unwrap();
            send(&stream, &request).unwrap();
            running.recv().unwrap();
            drop(stream);
            rollback.recv().unwrap();
        });
    });
}

#[test]
fn the_supervisor_commits_or_restores_like_the_panel() {
    fixture("service-radio", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        fs::write(&path, "country=US\n").unwrap();
        let quiet = AtomicBool::new(false);
        let connect = || -> Operation {
            Command::Connect {
                ssid: "lab".into(),
                password: String::new(),
                security: Security::Open,
                hidden: false,
            }
            .into()
        };
        for leased in [false, true] {
            let trace = radio(s, None, |ctrl| {
                let ctrl = std::sync::Mutex::new(ctrl);
                let run = |operation, cancelled| {
                    let Some(Operation::Edit(command)) = operation else {
                        panic!("not a command");
                    };
                    let mut ctrl = ctrl.lock().unwrap();
                    ctrl.cancelled = cancelled;
                    dispatch(command, &mut ctrl, &path, s.uid, Some(s), |_, _| {
                        leased.then_some(()).ok_or(Failure::Timeout)
                    })
                    .map(Some)
                };
                let result = served(s, 1, run, || delegate(s, connect(), &quiet));
                match result {
                    Ok(Ok(Event::Connected)) => assert!(leased),
                    Ok(Err(e)) => assert!(!leased && e == Failure::Timeout),
                    _ => panic!("not served"),
                }
            });
            assert_eq!(trace.iter().any(|c| c == "REMOVE_NETWORK 3"), !leased);
            assert!(!s.interrupted().ok().unwrap());
            let saved = profiles(&path, s.uid).ok().unwrap();
            assert_eq!(saved.iter().any(|p| p.ssid == "lab"), leased);
        }
    });
}

#[test]
fn a_restarted_panel_finishes_a_reset_through_the_supervisor() {
    fixture("service-reset", |s| {
        let path = s.dir.join("wpa_supplicant.conf");
        let original = "country=US\nnetwork={\nssid=\"first\"\nkey_mgmt=NONE\n}\n";
        fs::write(&path, original).unwrap();
        fs::write(s.dir.join(ACTIVE), []).unwrap();
        let quiet = AtomicBool::new(false);
        let recovered = || {
            radio(s, Some("saved"), |ctrl| {
                let ctrl = std::sync::Mutex::new(ctrl);
                let run = |operation: Option<Operation>, cancelled: Arc<AtomicBool>| {
                    assert!(operation.is_none());
                    let mut ctrl = ctrl.lock().unwrap();
                    ctrl.cancelled = cancelled.clone();
                    let _guard = s.lock(&cancelled)?;
                    s.recover(&ctrl, &path).map(|()| None)
                };
                assert!(served(s, 1, run, || recover(s, &quiet)));
            })
        };
        let stopped = || Err(io::Error::other("panel stopped"));

        // Stopped before the disk commit: the networks stay.
        assert!(s.reset(stopped, |_| true).is_err());
        assert!(recovered().is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert!(!s.interrupted().ok().unwrap());

        // Stopped halfway. The new panel completes the files under the lock,
        // and only then the supervisor drops the loaded networks.
        assert!(s.reset(stopped, |_| true).is_err());
        s.recover_reset(|| fs::write(&path, without_networks(original).unwrap()))
            .unwrap();
        assert_eq!(recovered(), ["REMOVE_NETWORK all"]);
        assert!(!s.needs_resume());
    });
}
