//! Run as PID 1 in an isolated Linux container. Only the LCD binary is real.
//! See station/docs/APPLIANCE.md for the launch command.
#[cfg(not(target_os = "linux"))]
fn main() {
    panic!("requires a Linux PID namespace");
}

#[cfg(target_os = "linux")]
fn main() -> std::io::Result<()> {
    use rustix::process::{kill_process, waitpid, Pid, Signal, WaitOptions};
    use std::{
        env, fs,
        io::ErrorKind,
        net::TcpListener,
        os::unix::{fs::DirBuilderExt, process::ExitStatusExt},
        path::Path,
        process::{self, Command},
        thread::sleep,
        time::{Duration, Instant},
    };

    fn stat(pid: u32, index: usize) -> String {
        let text = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        text.rsplit_once(')')
            .unwrap()
            .1
            .split_whitespace()
            .nth(index - 3)
            .unwrap()
            .to_owned()
    }

    let bin = Path::new(device_paths::BIN);
    let exe = bin.join("air-service");
    match env::args().nth(1).as_deref() {
        Some("--station") => {
            sleep(Duration::from_secs(30));
            return Ok(());
        }
        Some("--appliance") => {
            let worker = Command::new(exe)
                .args(["--station", "--port", "18787"])
                .spawn()?;
            let pid = process::id();
            let panel = Command::new(bin.join("air-display"))
                .arg("--station-panel")
                .args([
                    pid.to_string(),
                    stat(pid, 22),
                    worker.id().to_string(),
                    stat(worker.id(), 22),
                ])
                .spawn()?;
            fs::write("panel.next", panel.id().to_string())?;
            fs::rename("panel.next", "panel.pid")?;
            sleep(Duration::from_secs(30));
            return Ok(());
        }
        _ => assert_eq!(process::id(), 1, "run inside a fresh PID namespace"),
    }

    let dir = "/tmp/air-station.123456";
    fs::DirBuilder::new().mode(0o700).create(dir)?;
    env::set_current_dir(dir)?;
    let server = TcpListener::bind("127.0.0.1:18787")?;
    server.set_nonblocking(true)?;
    let mut guard = Command::new(exe).arg("--appliance").spawn()?;
    // The first HTTP request proves the production launch checks passed.
    // Leave it unanswered so the LCD never needs real sensors or DRM.
    let deadline = Instant::now() + Duration::from_secs(10);
    let _connection = loop {
        assert!(Instant::now() < deadline, "no panel request");
        assert!(guard.try_wait()?.is_none(), "supervisor exited early");
        match server.accept() {
            Ok(connection) => break connection,
            Err(e) if e.kind() == ErrorKind::WouldBlock => sleep(Duration::from_millis(10)),
            Err(e) => return Err(e),
        }
    };
    while !Path::new("panel.pid").try_exists()? {
        assert!(Instant::now() < deadline, "missing panel PID");
        sleep(Duration::from_millis(10));
    }
    let pid: u32 = fs::read_to_string("panel.pid")?.parse().unwrap();
    let panel = Pid::from_raw(pid.try_into().unwrap()).unwrap();
    kill_process(panel, Signal::STOP)?;
    while stat(pid, 3) != "T" {
        assert!(Instant::now() < deadline, "panel did not stop");
        sleep(Duration::from_millis(10));
    }
    guard.kill()?;
    assert_eq!(guard.wait()?.signal(), Some(Signal::KILL.as_raw()));
    // PID 1 adopts the panel and can distinguish SIGKILL from a normal exit.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some((_, status)) = waitpid(Some(panel), WaitOptions::NOHANG)? {
            assert_eq!(status.terminating_signal(), Some(Signal::KILL.as_raw()));
            println!("PASS stopped panel killed after supervisor loss");
            return Ok(());
        }
        assert!(
            Instant::now() < deadline,
            "stopped panel survived its supervisor"
        );
        sleep(Duration::from_millis(10));
    }
}
