//! An autonomous station has one sensor owner and a replaceable LCD process.
//! The launcher alone can start OEM services or power down the board.
mod battery;
mod panel;
mod sha256;
use super::{claim, shutdown::Session, wifi};
use std::{
    collections::VecDeque,
    env, fs,
    io::{self, BufRead, BufReader},
    path::Path,
    process::{self, Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};

const ROOT: &str = device_paths::BIN;
const RETRY_WINDOW: Duration = Duration::from_secs(120);

#[derive(Clone, Copy)]
struct Limits {
    worker: Duration,
    panel: Duration,
    silence: Duration,
    grace: Duration,
    poll: Duration,
}

const BOARD: Limits = Limits {
    worker: Duration::from_secs(50),
    panel: Duration::from_secs(18),
    silence: Duration::from_secs(12),
    grace: Duration::from_secs(5),
    poll: Duration::from_millis(100),
};

struct Watched {
    child: Child,
    progress: Receiver<(u64, Instant)>,
    deadline: Instant,
    count: u64,
    first: Option<u64>,
    pending: Option<(u64, Instant)>,
    recent: VecDeque<(u64, Instant)>,
}

impl Watched {
    fn start(mut cmd: Command, prefix: &'static str, startup: Duration) -> io::Result<Self> {
        let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let output = child.stdout.take().expect("piped child");
        let (sender, progress) = mpsc::sync_channel(2);
        let watched = Self {
            child,
            progress,
            deadline: Instant::now() + startup,
            count: 0,
            first: None,
            pending: None,
            recent: VecDeque::new(),
        };
        thread::Builder::new()
            .name(prefix.trim().into())
            .spawn(move || {
                let mut last = 0;
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    if let Some(n) = line
                        .strip_prefix(prefix)
                        .and_then(|v| v.parse::<u64>().ok())
                    {
                        if n > last {
                            if sender.send((n, Instant::now())).is_err() {
                                break;
                            }
                            last = n;
                        }
                    }
                }
            })?;
        Ok(watched)
    }

    fn update(&mut self, timeout: Duration, station: Option<&Self>) -> io::Result<bool> {
        while let Some((n, at)) = self
            .pending
            .take()
            .or_else(|| self.progress.try_recv().ok())
        {
            if at > self.deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if let Some(worker) = station {
                // /v1/state is published before the SQLite work and its heartbeat.
                // Keep the original arrival time. A future count cannot extend
                // the watchdog deadline or make a trial panel look ready.
                if n > worker.count {
                    self.pending = Some((n, at));
                    break;
                }
                if !worker.recent.iter().any(|&(cycle, _)| cycle == n) {
                    continue;
                }
            } else {
                // Two-second station cadence, with room for scheduling jitter.
                if self.recent.len() == 8 {
                    self.recent.pop_front();
                }
                self.recent.push_back((n, at));
            }
            self.first.get_or_insert(n);
            self.count = n;
            self.deadline = at + timeout;
        }
        while self
            .recent
            .front()
            .is_some_and(|(_, at)| at.elapsed() >= timeout)
        {
            self.recent.pop_front();
        }
        Ok(self.child.try_wait()?.is_none() && Instant::now() < self.deadline)
    }

    fn stop(&mut self, marker: &Path, limits: Limits) -> io::Result<bool> {
        if let Some(status) = self.child.try_wait()? {
            return Ok(status.success());
        }
        fs::write(marker, [])?;
        let end = Instant::now() + limits.grace;
        while Instant::now() < end {
            if let Some(status) = self.child.try_wait()? {
                return Ok(status.success());
            }
            thread::sleep(limits.poll);
        }
        Ok(false) // Drop reaps an unresponsive child before the launcher resumes.
    }
}

fn clear_pair(dir: &Path) -> io::Result<()> {
    for name in ["panel.version", "pair.health"] {
        match fs::remove_file(dir.join(name)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            result => result?,
        }
    }
    Ok(())
}

impl Drop for Watched {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn supervise(
    dir: &Path,
    session: &Session,
    worker: Command,
    mut display: impl FnMut(u32, &str) -> io::Result<Command>,
    limits: Limits,
    mut battery: battery::Monitor<'_>,
) -> io::Result<()> {
    let mut station = Watched::start(worker, "heartbeat ", limits.worker)?;
    let mut panel: Option<panel::Running> = None;
    let mut last_failure: Option<Instant> = None;
    let mut published = 0;
    let station_stop = dir.join("station.stop");
    let panel_stop = dir.join("panel.stop");
    let result = (|| {
        loop {
            if station_stop.try_exists()? || dir.join("return.request").try_exists()? {
                return Err(io::Error::other("return requested"));
            }
            if !station.update(limits.silence, None)? {
                if let Some(exit) = station.child.try_wait()? {
                    if exit.success() {
                        return Ok(());
                    }
                    return Err(io::Error::other("station failed"));
                }
                return Err(io::Error::other("station stalled"));
            }
            if station.count > 0 {
                if let Some(p) = panel.as_mut() {
                    if !p
                        .process
                        .update(limits.silence, Some(&station))
                        .unwrap_or(false)
                    {
                        // Only base failures consume the restart budget. A broken trial
                        // goes directly back to the pinned binary, even after readiness.
                        let base = p.is_base();
                        drop(panel.take());
                        clear_pair(dir)?;
                        if base {
                            if last_failure.is_some_and(|t| t.elapsed() < RETRY_WINDOW) {
                                return Err(io::Error::other("repeated display failure"));
                            }
                            last_failure = Some(Instant::now());
                        }
                        published = 0;
                    }
                }
                let worker_id = station.child.id();
                if panel.is_none() {
                    battery.reset_sample();
                    let cmd = display(worker_id, panel::BASE)?;
                    panel = Some(panel::Running::start(
                        cmd,
                        panel::BASE.to_owned(),
                        limits.panel,
                    )?);
                }
                let current = panel.as_mut().unwrap();
                let shown = current.process.count;
                // panel.version is a signal to the installer to read pair.health.
                // Publish the matched pair first, only on fresh display progress.
                if shown > published {
                    fs::write(
                        dir.join("pair.next"),
                        format!("cycle={} displayed={shown}\n", station.count),
                    )?;
                    fs::rename(dir.join("pair.next"), dir.join("pair.health"))?;
                    published = shown;
                    // Sample only with matching collector/LCD progress. A shutdown
                    // ticket must take precedence over a queued panel replacement.
                    battery.observe(dir, session, Instant::now());
                }
                let candidate = current.candidate(dir, |id| display(worker_id, id));
                if let Some((id, cmd, _network_guard)) = candidate {
                    // Reap the only DRM owner before opening another session.
                    battery.reset_sample();
                    clear_pair(dir)?;
                    let mut old = panel.take().unwrap();
                    let clean = old.process.stop(&panel_stop, limits)?;
                    drop(old);
                    // The process may have exited between the last heartbeat
                    // check and stop(), in which case no marker was created.
                    if let Err(e) = fs::remove_file(&panel_stop) {
                        if e.kind() != io::ErrorKind::NotFound {
                            return Err(e);
                        }
                    }
                    published = 0;
                    if clean && panel::can_switch(dir) {
                        // If exec fails the next iteration starts the base panel.
                        panel = panel::Running::start(cmd, id, limits.silence).ok();
                    }
                    continue;
                }
            }
            thread::sleep(limits.poll);
        }
    })();
    let cleared = clear_pair(dir);
    let panel_clean = match panel {
        Some(mut p) => p.process.stop(&panel_stop, limits),
        None => Ok(false),
    };
    let worker_clean = station.stop(&station_stop, limits);
    drop(station);
    result?;
    cleared?;
    if panel_clean? && worker_clean? && session.finish_child(true)? {
        return Ok(());
    }
    Err(io::Error::other(
        "station exited without confirmed shutdown",
    ))
}

fn start_time(pid: u32) -> io::Result<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    stat.rsplit_once(')')
        .and_then(|(_, s)| s.split_whitespace().nth(19))
        .and_then(|s| s.parse().ok())
        .filter(|n| *n != 0)
        .ok_or_else(|| io::Error::other("invalid process start time"))
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let dir = env::current_dir()?;
    let root = Path::new(ROOT);
    let exe = root.join("local-air");
    if env::current_exe()? != exe
        || env::var_os("LOCAL_AIR_SHUTDOWN_DIR").as_deref() != Some(dir.as_os_str())
    {
        return Err("expected appliance launcher".into());
    }
    let session = Session::configured(false)?.ok_or("missing appliance session")?;
    for entry in fs::read_dir(&dir)? {
        use std::os::unix::fs::MetadataExt;
        let entry = entry?;
        let m = fs::symlink_metadata(entry.path())?;
        if entry.file_name() != "pm25.armed"
            || !m.is_file()
            || m.uid() != 0
            || m.nlink() != 1
            || m.mode() & 0o7777 != 0o600
            || m.len() != 0
        {
            return Err("expected fresh appliance directory".into());
        }
    }
    let _lock = claim()?;
    wifi::check_appliance_start(Path::new("/proc"), &dir)?;
    let pid = process::id();
    let start = start_time(pid)?;
    let mut worker = Command::new(exe);
    worker
        .args(["--station", "--port", "18787"])
        .env("LOCAL_AIR_APPLIANCE", "1")
        .env("LOCAL_AIR_SUPERVISED", "1");
    session.configure_child(&mut worker);
    wifi::prepare(&dir)?;
    let network_dir = dir.clone();
    thread::Builder::new()
        .name("wlan0".into())
        .spawn(move || wifi::maintain(Some(&network_dir)))?;
    supervise(
        &dir,
        &session,
        worker,
        |id, version| {
            let mut cmd = panel::command(root, version)?;
            cmd.arg("--station-panel")
                .arg(pid.to_string())
                .arg(start.to_string())
                .arg(id.to_string())
                .arg(start_time(id)?.to_string());
            Ok(cmd)
        },
        BOARD,
        battery::Monitor::new(Path::new("/")),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::shutdown::fixture;

    pub(super) const LIMITS: Limits = Limits {
        worker: Duration::from_secs(2),
        panel: Duration::from_secs(2),
        silence: Duration::from_millis(380),
        grace: Duration::from_millis(340),
        poll: Duration::from_millis(10),
    };
    const WORKER: &str = r#"
        n=1
        while test ! -e station.stop && test "$n" -lt 100; do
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
        while test ! -e panel.stop && test "$n" -lt 100; do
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
                Limits {
                    panel: LIMITS.silence,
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
            let worker = command(dir, "echo 'heartbeat 1'; echo 'heartbeat 1'; exec sleep 5");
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
            assert!(begin.elapsed() < Duration::from_secs(3));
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
                        let until = Instant::now() + Duration::from_secs(2);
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
                            "freeze" => "read -r n <cycle; echo panel_heartbeat $n; exec sleep 4",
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
}
