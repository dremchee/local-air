//! An autonomous station has one sensor owner and a replaceable LCD process.
//! The launcher alone can start OEM services or power down the board.
mod battery;
mod panel;
mod reset;
mod restore;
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
    let exe = device_paths::Programs::running().service_path();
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
    reset::recover(root, Path::new(device_paths::CONFIG), &dir, 0, BOARD.panel)?;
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
    let service_dir = dir.clone();
    thread::Builder::new().name("wifi".into()).spawn(move || {
        // Without the service the panel changes networks on its own.
        if let Err(e) = air_wifi::serve(&service_dir) {
            air_journal::report!("Wi-Fi service: {e}");
        }
    })?;
    restore::prepare(&dir)?;
    let result = supervise(
        &dir,
        &session,
        worker,
        |id, version| {
            let mut cmd = panel::command(root, version)?;
            cmd.env("LOCAL_AIR_RESET_MARKER", device_paths::RESET_MARKER)
                .env("LOCAL_AIR_RESTORE_MARKER", device_paths::RESTORE_MARKER)
                .arg("--station-panel")
                .arg(pid.to_string())
                .arg(start.to_string())
                .arg(id.to_string())
                .arg(start_time(id)?.to_string());
            Ok(cmd)
        },
        BOARD,
        battery::Monitor::new(Path::new("/")),
    );
    // Both child handles have been reaped. SQLite and the panel cannot
    // recreate the profile after a confirmed manual return.
    restore::finish(&dir)?;
    result?;
    Ok(())
}

#[cfg(test)]
mod tests;
