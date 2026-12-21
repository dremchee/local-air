use super::*;
use crate::supervisor::shutdown::fixture;

// Every shell command in these fixtures is a new process, which takes tens of
// milliseconds under QEMU. A healthy child must fit several of them between
// heartbeats. Only the tests for a silent child wait for the whole period.
pub(super) const LIMITS: Limits = Limits {
    worker: Duration::from_secs(10),
    panel: Duration::from_secs(10),
    silence: Duration::from_secs(3),
    grace: Duration::from_secs(2),
    poll: Duration::from_millis(10),
};
const WORKER: &str = r#"
        n=1
        while test ! -e station.stop && test "$n" -lt 600; do
            echo "$n" >cycle.next
            mv cycle.next cycle
            echo "heartbeat $n"
            n=$((n+1))
            sleep 0.05
        done
        echo checkpoint >saved
    "#;
const CONFIRM: &str = r#"
        test ! -e pair.health
        test ! -e panel.version
        while test ! -f panel.version; do
            read -r n <cycle
            echo "panel_heartbeat $n"
            sleep 0.02
        done
        cat pair.health >observed
    "#;
const DISPLAY: &str = r#"
        n=1
        while test ! -e panel.stop && test "$n" -lt 600; do
            echo "panel_heartbeat $n"
            n=$((n+1))
            sleep 0.05
        done
        echo closed >released
    "#;

pub(super) fn command(dir: &Path, script: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.current_dir(dir).args(["-ec", script]);
    cmd
}

#[test]
fn panel_snapshot_waits_for_the_matching_station_checkpoint() {
    fixture("pair-ahead", |session, dir| {
        let worker = command(
            dir,
            r#"
                echo 'heartbeat 19'
                while test ! -f snapshot; do sleep 0.01; done
                sleep 0.12
                if test -f panel.version || grep -qs 'displayed=20' pair.health; then
                    : >early
                fi
                echo 'heartbeat 20'
                while test ! -e station.stop; do sleep 0.01; done
                echo checkpoint >saved
            "#,
        );
        let panel = r#"
                echo 'panel_heartbeat 19'
                echo 'panel_heartbeat 20'
                : >snapshot
                while test ! -f panel.version; do sleep 0.01; done
                cat pair.health >observed
                : >return.request
                while test ! -e panel.stop; do sleep 0.01; done
            "#;
        let err = supervise(
            dir,
            session,
            worker,
            |_, _| Ok(command(dir, panel)),
            LIMITS,
            battery::Monitor::new(dir),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "return requested");
        assert!(!dir.join("early").exists());
        assert_eq!(
            fs::read_to_string(dir.join("observed")).unwrap(),
            "cycle=20 displayed=20\n"
        );
        assert!(dir.join("saved").is_file());
    });
}

#[test]
fn increasing_future_heartbeats_do_not_confirm_a_panel() {
    fixture("pair-future", |session, dir| {
        let mut attempts = 0;
        let worker = command(dir, WORKER);
        let err = supervise(
            dir,
            session,
            worker,
            |_, _| {
                attempts += 1;
                Ok(command(
                    dir,
                    r#"
                    n=900
                    while test "$n" -lt 940; do
                        echo "panel_heartbeat $n"
                        n=$((n+1))
                        sleep 0.02
                    done
                    : >kept_alive
                "#,
                ))
            },
            // Neither attempt may live long enough to finish its script.
            Limits {
                panel: Duration::from_millis(380),
                ..LIMITS
            },
            battery::Monitor::new(dir),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "repeated display failure");
        assert_eq!(attempts, 2);
        for name in [
            "kept_alive",
            "panel.version",
            "pair.health",
            "shutdown.ready",
        ] {
            assert!(!dir.join(name).exists(), "{name}");
        }
        assert!(dir.join("saved").is_file());
    });
}

#[test]
fn frozen_panel_is_replaced_without_restarting_station() {
    fixture("pair-display", |session, dir| {
        let mut ids = Vec::new();
        let recovered = format!("{CONFIRM}\n: >return.request\n{DISPLAY}");
        let err = supervise(
            dir,
            session,
            command(dir, WORKER),
            |id, _| {
                ids.push(id);
                Ok(command(
                    dir,
                    if ids.len() == 1 {
                        "echo 'panel_heartbeat 1'; echo 'panel_heartbeat 1'; kill -STOP $$"
                    } else {
                        &recovered
                    },
                ))
            },
            LIMITS,
            battery::Monitor::new(dir),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "return requested");
        assert_eq!(ids.len(), 2);
        assert_eq!(ids[0], ids[1]);
        assert!(dir.join("observed").is_file());
        assert!(!dir.join("pair.health").exists());
        assert!(!dir.join("panel.version").exists());
        assert!(dir.join("saved").exists());
        assert!(!dir.join("shutdown.ready").exists());
    });
}

#[test]
fn two_crashes_hand_back_after_checkpoint() {
    fixture("pair-retry", |session, dir| {
        let mut attempts = 0;
        let err = supervise(
            dir,
            session,
            command(dir, WORKER),
            |_, _| {
                attempts += 1;
                Ok(command(dir, "exit 42"))
            },
            LIMITS,
            battery::Monitor::new(dir),
        )
        .unwrap_err();
        assert_eq!(attempts, 2);
        assert_eq!(err.to_string(), "repeated display failure");
        assert!(dir.join("saved").exists());
        assert!(!dir.join("pair.health").exists());
    });
}

#[test]
fn killed_worker_releases_confirmed_display_without_authorizing_shutdown() {
    fixture("pair-killed", |session, dir| {
        session.arm().unwrap();
        let worker = command(
            dir,
            r#"
                echo 'heartbeat 1'
                echo 'heartbeat 2'
                while test ! -f panel.version; do sleep 0.01; done
                cat pair.health >observed
                mv shutdown.token shutdown.done
                kill -KILL "$$"
            "#,
        );
        let mut attempts = 0;
        let err = supervise(
            dir,
            session,
            worker,
            |_, _| {
                attempts += 1;
                Ok(command(dir, DISPLAY))
            },
            BOARD,
            battery::Monitor::new(dir),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "station failed");
        assert_eq!(attempts, 1);
        assert_eq!(
            fs::read_to_string(dir.join("observed")).unwrap(),
            "cycle=2 displayed=2\n"
        );
        assert!(dir.join("shutdown.done").is_file());
        assert!(dir.join("released").is_file());
        for name in ["pair.health", "panel.version", "shutdown.ready"] {
            assert!(!dir.join(name).exists(), "{name}");
        }
    });
}

#[test]
fn repeated_sensor_sequence_does_not_keep_stalled_worker_alive() {
    fixture("pair-worker", |session, dir| {
        let worker = command(dir, "echo 'heartbeat 1'; echo 'heartbeat 1'; exec sleep 60");
        let begin = Instant::now();
        let err = supervise(
            dir,
            session,
            worker,
            |_, _| Ok(command(dir, DISPLAY)),
            LIMITS,
            battery::Monitor::new(dir),
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "station stalled");
        assert!(begin.elapsed() < Duration::from_secs(30));
        assert!(dir.join("released").is_file());
        assert!(!dir.join("shutdown.ready").exists());
    });
}

#[test]
fn never_open_display_before_first_measurement() {
    fixture("pair-early", |session, dir| {
        let err = supervise(
            dir,
            session,
            command(dir, "echo 'heartbeat 0'; exit 0"),
            |_, _| panic!("unexpected panel"),
            LIMITS,
            battery::Monitor::new(dir),
        )
        .unwrap_err();
        assert!(err.to_string().contains("without confirmed shutdown"));
    });
}

#[test]
fn shutdown_requires_both_clean_exits_and_a_matching_checkpoint_ticket() {
    for (case, receipt, panel_exit, ok) in [
        ("pair-off", "mv shutdown.token shutdown.done", 0, true),
        ("pair-old", "echo stale >shutdown.done", 0, false),
        ("pair-dirty", "mv shutdown.token shutdown.done", 4, false),
    ] {
        fixture(case, |session, dir| {
            session.arm().unwrap();
            let worker = command(dir, &format!("echo 'heartbeat 1'; while test ! -f pair.health; do sleep 0.02; done; {receipt}"));
            let result = supervise(
                dir,
                session,
                worker,
                |_, _| Ok(command(dir, &format!("{DISPLAY}\nexit {panel_exit}"))),
                LIMITS,
                battery::Monitor::new(dir),
            );
            assert_eq!(result.is_ok(), ok);
            assert_eq!(dir.join("shutdown.ready").exists(), ok);
            assert!(dir.join("released").is_file());
        });
    }
}

#[test]
fn trial_and_rollback_keep_the_same_station_and_exclusive_display() {
    for mode in [
        "success",
        "crash",
        "freeze",
        "exec-error",
        "rejected",
        "late-crash",
    ] {
        fixture(&format!("reload-{mode}"), |session, dir| {
            wifi::prepare(dir).unwrap();
            session.arm().unwrap();
            let held = (mode == "success").then(|| {
                let lock = wifi::exclusive(dir).unwrap();
                let work = dir.to_owned();
                thread::spawn(move || {
                    let until = Instant::now() + LIMITS.panel;
                    while !work.join("panel.request").exists() {
                        assert!(Instant::now() < until);
                        thread::sleep(Duration::from_millis(5));
                    }
                    thread::sleep(Duration::from_millis(80));
                    assert!(work.join("panel.request").is_file());
                    assert!(!work.join("panel.stop").exists());
                    drop(lock);
                })
            });
            let id = "a".repeat(64);
            let mut ids = Vec::new();
            let mut releases = Vec::new();
            let initial = format!(
                r#"
                    umask 077
                    {CONFIRM}
                    echo {id} >panel.tmp
                    mv panel.tmp panel.request
                    {DISPLAY}
                "#
            );
            let trial = format!(
                r#"
                    test -f released
                    rm released
                    {CONFIRM}
                    test "$(cat panel.version)" != base
                    umask 077
                    echo base >panel.tmp
                    mv panel.tmp panel.request
                    while test ! -e panel.stop; do sleep 0.02; done
                    echo closed >released
                "#
            );
            let finish = format!(
                r#"
                    test ! -e panel.stop
                    {CONFIRM}
                    test "$(cat panel.version)" = base
                    cp observed recovered
                    : >return.request
                    while test ! -e panel.stop; do sleep 0.02; done
                "#
            );
            let late = format!("{CONFIRM}\nexit 1");
            let result = supervise(
                dir,
                session,
                command(dir, WORKER),
                |pid, version| {
                    ids.push(pid);
                    releases.push(version.to_owned());
                    if releases.len() == 1 {
                        return Ok(command(dir, &initial));
                    }
                    if version == "base" {
                        return Ok(command(dir, &finish));
                    }
                    assert_eq!(version, id);
                    let script = match mode {
                        "success" => &trial,
                        "crash" => "exit 1",
                        "freeze" => "read -r n <cycle; echo panel_heartbeat $n; exec sleep 60",
                        "late-crash" => &late,
                        "exec-error" => return Ok(Command::new(dir.join("absent"))),
                        "rejected" => {
                            fs::write(dir.join("return.request"), []).unwrap();
                            return Err(io::Error::other("bad checksum"));
                        }
                        _ => unreachable!(),
                    };
                    Ok(command(dir, script))
                },
                LIMITS,
                battery::Monitor::new(dir),
            );
            if let Some(thread) = held {
                thread.join().unwrap();
            }
            assert_eq!(
                result.unwrap_err().to_string(),
                "return requested",
                "{mode}"
            );
            assert!(ids.iter().all(|i| *i == ids[0]));
            assert_eq!(&releases[..2], &["base", &id]);
            if mode == "rejected" {
                assert_eq!(releases.len(), 2);
            } else {
                assert_eq!(&releases[2..], &["base"]);
                assert!(fs::read_to_string(dir.join("recovered"))
                    .unwrap()
                    .contains(" displayed="));
            }
            assert!(!dir.join("pair.health").exists());
            assert!(!dir.join("panel.version").exists());
            assert!(dir.join("saved").is_file());
            assert!(!dir.join("shutdown.ready").exists());
        });
    }
}
