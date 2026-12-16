//! The parent owns only its child. Never reboot, signal a vendor process or
//! restart sensor acquisition just because the network is offline.
pub mod appliance;
pub(crate) mod shutdown;
mod wifi;
use crate::live;
use rustix::fs::{flock, FlockOperation};
use std::{
    env, fs,
    io::{self, BufRead, BufReader},
    os::unix::fs::OpenOptionsExt,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
pub use wifi::status;

fn watch(mut child: Child, startup: Duration, timeout: Duration) -> io::Result<()> {
    let result = (|| {
        let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("heartbeat".into())
            .spawn(move || {
                let mut last = 0;
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    let Some(n) = line
                        .strip_prefix("heartbeat ")
                        .and_then(|v| v.parse::<u64>().ok())
                    else {
                        continue;
                    };
                    if n > last {
                        if tx.send(Instant::now()).is_err() {
                            break;
                        }
                        last = n;
                    }
                }
            })?;
        let mut deadline = Instant::now() + startup;
        loop {
            if let Some(exit) = child.try_wait()? {
                return if exit.success() {
                    Ok(())
                } else {
                    Err(io::Error::other(exit.to_string()))
                };
            }
            let wait = deadline.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match rx.recv_timeout(wait.min(Duration::from_millis(100))) {
                Ok(at) => deadline = at + timeout,
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    thread::sleep(Duration::from_millis(20))
                }
            }
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        child.wait()?;
    }
    result
}

fn backoff(previous: u64, uptime: Duration) -> u64 {
    if uptime >= Duration::from_secs(120) {
        1
    } else {
        (previous * 2).clamp(1, 30)
    }
}

fn claim() -> Result<fs::File, Box<dyn std::error::Error>> {
    // udev can create ttyS0 after the data partition has been mounted.
    for _ in 0..30 {
        if std::path::Path::new("/dev/ttyS0").exists() {
            break;
        }
        if !std::path::Path::new(device_paths::HISTORY).is_file() {
            return Err("station not provisioned".into());
        }
        thread::sleep(Duration::from_secs(1));
    }
    live::standalone_ready()?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(device_paths::LOCK)?;
    flock(&lock, FlockOperation::NonBlockingLockExclusive)?;
    Ok(lock)
}

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let _lock = claim()?;
    let exe = env::current_exe()?;
    thread::Builder::new()
        .name("wlan0".into())
        .spawn(|| wifi::maintain(None))?;
    let mut delay = 0;
    loop {
        live::standalone_ready()?;
        let start = Instant::now();
        let session = shutdown::Session::configured(false)?;
        let mut command = Command::new(&exe);
        if let Some(s) = &session {
            s.configure_child(&mut command);
        }
        let result = command
            .arg("--station")
            .args(args)
            .env("LOCAL_AIR_SUPERVISED", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .and_then(|child| watch(child, Duration::from_secs(50), Duration::from_secs(10)));
        if let Some(s) = session {
            if s.finish_child(result.is_ok())? {
                return Ok(());
            }
        }
        delay = backoff(delay, start.elapsed());
        eprintln!("station exited ({result:?}), retry in {delay}s");
        thread::sleep(Duration::from_secs(delay));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check(script: &str) -> io::Result<()> {
        let child = Command::new("/bin/sh")
            .args(["-c", script])
            .stdout(Stdio::piped())
            .spawn()?;
        watch(child, Duration::from_secs(2), Duration::from_millis(250))
    }
    #[test]
    fn detects_stall_after_heartbeat_and_reaps_own_child() {
        let start = Instant::now();
        assert_eq!(
            check("echo 'heartbeat 1'; echo 'heartbeat 1'; exec sleep 5")
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert!(start.elapsed() < Duration::from_secs(2));
    }
    #[test]
    fn child_exit_and_retry_policy() {
        check("echo 'heartbeat 1'; exit 0").unwrap();
        assert!(check("exit 4").is_err());
        assert_eq!(backoff(0, Duration::ZERO), 1);
        assert_eq!(backoff(8, Duration::ZERO), 16);
        assert_eq!(backoff(16, Duration::ZERO), 30);
        assert_eq!(backoff(30, Duration::from_secs(120)), 1);
    }
}
