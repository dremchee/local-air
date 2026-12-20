//! Process checks for the panel launched by the station supervisor.
// The session itself runs only on the CGS1; host tests cover the pure checks.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
use air_display::Result;
use device_paths::vendor::{vendor_command, vendor_process};
#[cfg(target_os = "linux")]
use std::fs;
use std::{
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

const APPLIANCE: &str = device_paths::BIN;

struct Stat<'a> {
    name: &'a str,
    state: &'a str,
    parent: u32,
    start: u64,
}

impl<'a> Stat<'a> {
    fn parse(text: &'a str) -> Result<Self> {
        // comm can contain spaces and parentheses. The rest of stat is positional.
        let (_, text) = text.split_once('(').ok_or("missing proc comm")?;
        let (name, rest) = text.rsplit_once(')').ok_or("unterminated proc comm")?;
        let mut fields = rest.split_whitespace();
        Ok(Self {
            name,
            state: fields.next().ok_or("missing proc state")?,
            parent: fields.next().ok_or("missing proc parent")?.parse()?,
            start: fields.nth(17).ok_or("missing proc start time")?.parse()?,
        })
    }

    fn dead(&self) -> bool {
        matches!(self.state, "Z" | "X" | "x")
    }
}

fn if_present<T>(result: io::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        #[cfg(target_os = "linux")]
        Err(e) if e.raw_os_error() == Some(libc::ESRCH) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

struct Process {
    pid: u32,
    start: u64,
    proc: PathBuf,
}

impl Process {
    fn new(pid: &str, start: &str) -> Result<Self> {
        let pid: u32 = pid.parse()?;
        let start = start.parse()?;
        if pid <= 1 || pid > i32::MAX as u32 || start == 0 {
            return Err("invalid panel process identity".into());
        }
        Ok(Self {
            pid,
            start,
            proc: Path::new("/proc").join(pid.to_string()),
        })
    }
}

pub struct Session {
    guard: Process,
    worker: Process,
    directory: PathBuf,
}

fn root_identity(status: &str) -> bool {
    status.lines().any(|line| {
        line.strip_prefix("Uid:")
            .is_some_and(|ids| ids.split_whitespace().eq(["0", "0", "0", "0"]))
    })
}

#[cfg(target_os = "linux")]
fn check_launch(exe: &Path, args: &[&[u8]], directory: &Path) -> Result<()> {
    if fs::read_link("/proc/self/exe")?.as_os_str() != exe.as_os_str()
        || !exact_command(&fs::read("/proc/self/cmdline")?, exe, args)
        || !private_station_directory(directory)?
        || !root_identity(&fs::read_to_string("/proc/self/status")?)
    {
        return Err("invalid station panel launch".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn check_supervisor(proc: &Path, directory: &Path) -> Result<()> {
    let exe = fs::read_link(proc.join("exe"))?;
    let cwd = fs::read_link(proc.join("cwd"))?;
    let cmdline = fs::read(proc.join("cmdline"))?;
    if exe != device_paths::Programs::running().service_path()
        || cwd != directory
        || !private_station_directory(directory)?
        || !exact_command(&cmdline, &exe, &[b"--appliance"])
    {
        return Err("unexpected panel supervisor command, executable or directory".into());
    }
    Ok(())
}

/// Before the worker exists only the base display may perform recovery.
#[cfg(target_os = "linux")]
pub(crate) fn check_recovery() -> Result<()> {
    rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))?;
    let directory = std::env::current_dir()?;
    check_launch(
        &station_panel_exe(None)?,
        &[b"--recover-settings"],
        &directory,
    )?;
    let parent = Stat::parse(&fs::read_to_string("/proc/self/stat")?)?.parent;
    if parent <= 1 || std::env::var_os("LOCAL_AIR_PANEL_SHA256").is_some() {
        return Err("invalid settings recovery launch".into());
    }
    let proc = Path::new("/proc").join(parent.to_string());
    check_supervisor(&proc, &directory)?;
    if !root_identity(&fs::read_to_string(proc.join("status"))?) {
        return Err("invalid recovery supervisor".into());
    }
    check_vendor_absent(true)
}

impl Session {
    #[cfg(target_os = "linux")]
    pub fn station(ids: &[String]) -> Result<Self> {
        let [supervisor, supervisor_start, worker, worker_start] = ids else {
            return Err("usage: air-display --station-panel SUPERVISOR_PID SUPERVISOR_START WORKER_PID WORKER_START".into());
        };
        let guard = Process::new(supervisor, supervisor_start)?;
        let worker = Process::new(worker, worker_start)?;
        let directory = std::env::current_dir()?;
        let exe = station_panel_exe(std::env::var_os("LOCAL_AIR_PANEL_SHA256").as_deref())?;
        let mut args = vec![b"--station-panel".as_slice()];
        args.extend(ids.iter().map(|s| s.as_bytes()));
        check_launch(&exe, &args, &directory)?;
        if guard.pid == worker.pid || worker.start < guard.start {
            return Err("invalid station panel launch".into());
        }
        let session = Self {
            guard,
            worker,
            directory,
        };
        // A stopped panel cannot poll its supervisor or release the DRM device.
        // Arm first so check_guard also catches a parent lost before this call.
        rustix::process::set_parent_process_death_signal(Some(rustix::process::Signal::KILL))?;
        session.check_guard()?;
        if let Some(text) = if_present(fs::read_to_string(session.worker.proc.join("stat")))? {
            if Stat::parse(&text)?.start != session.worker.start {
                return Err("invalid station worker start time".into());
            }
        }
        Ok(session)
    }

    #[cfg(target_os = "linux")]
    fn check_guard(&self) -> Result<()> {
        let proc = &self.guard.proc;
        let stat = fs::read_to_string(proc.join("stat"))?;
        let stat = Stat::parse(&stat)?;
        if stat.dead()
            || stat.start != self.guard.start
            || Stat::parse(&fs::read_to_string("/proc/self/stat")?)?.parent != self.guard.pid
        {
            return Err("panel supervisor identity changed".into());
        }
        check_supervisor(proc, &self.directory)
    }

    #[cfg(target_os = "linux")]
    pub fn stop_reason(&self) -> Result<Option<&'static str>> {
        if Path::new("panel.stop").try_exists()? {
            return Ok(Some("panel.stop"));
        }
        let proc = &self.worker.proc;
        let Some(stat) = if_present(fs::read_to_string(proc.join("stat")))? else {
            return Ok(Some("worker-exit"));
        };
        let stat = Stat::parse(&stat)?;
        if stat.dead() || stat.start != self.worker.start {
            return Ok(Some("worker-exit"));
        }
        if stat.parent != self.guard.pid {
            return Err("panel worker is not a child of the supervisor".into());
        }
        let Some(exe) = if_present(fs::read_link(proc.join("exe")))? else {
            return Ok(Some("worker-exit"));
        };
        let Some(cwd) = if_present(fs::read_link(proc.join("cwd")))? else {
            return Ok(Some("worker-exit"));
        };
        let Some(cmdline) = if_present(fs::read(proc.join("cmdline")))? else {
            return Ok(Some("worker-exit"));
        };
        // Linux exposes an empty command line for a worker that exited
        // between reading stat and reading its arguments.
        if cmdline.is_empty() {
            return Ok(Some("worker-exit"));
        }
        let valid = exe == device_paths::Programs::running().service_path()
            && cwd == self.directory
            && exact_command(&cmdline, &exe, &[b"--station", b"--port", b"18787"]);
        if !valid {
            return Err("panel worker identity changed".into());
        }
        self.check_guard()?;
        check_vendor_absent(true)?;
        Ok(None)
    }
}

fn exact_command(cmdline: &[u8], exe: &Path, args: &[&[u8]]) -> bool {
    cmdline.strip_suffix(&[0]).is_some_and(|cmdline| {
        cmdline
            .split(|b| *b == 0)
            .eq(std::iter::once(exe.as_os_str().as_bytes()).chain(args.iter().copied()))
    })
}

#[cfg(any(target_os = "linux", test))]
fn station_panel_exe(sha256: Option<&std::ffi::OsStr>) -> Result<PathBuf> {
    let appliance = Path::new(APPLIANCE);
    let Some(sha256) = sha256 else {
        return Ok(appliance.join(device_paths::Programs::running().display));
    };
    let sha256 = sha256
        .to_str()
        .filter(|value| {
            value.len() == 64
                && value
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
        .ok_or("invalid LOCAL_AIR_PANEL_SHA256")?;
    Ok(appliance
        .join("panels")
        .join(sha256)
        .join(device_paths::Programs::running().display))
}

fn panel_directory(path: &Path, prefix: &[u8]) -> bool {
    path.parent() == Some(Path::new("/tmp"))
        && path
            .file_name()
            .and_then(|name| name.as_bytes().strip_prefix(prefix))
            .is_some_and(|suffix| suffix.len() == 6 && suffix.iter().all(u8::is_ascii_alphanumeric))
}

#[cfg(target_os = "linux")]
fn private_station_directory(path: &Path) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;

    if !panel_directory(path, b"air-station.") {
        return Ok(false);
    }
    let m = fs::symlink_metadata(path)?;
    Ok(m.is_dir() && m.uid() == 0 && m.mode() & 0o7777 == 0o700)
}

#[cfg(target_os = "linux")]
fn check_vendor_absent(station: bool) -> Result<()> {
    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        if !entry.file_name().as_bytes().iter().all(u8::is_ascii_digit) {
            continue;
        }
        let path = entry.path();
        let Some(text) = if_present(fs::read_to_string(path.join("stat")))? else {
            continue;
        };
        let stat = Stat::parse(&text)?;
        if stat.dead() {
            continue;
        }
        if vendor_process(stat.name.as_bytes(), station) {
            return Err("stock processes are active".into());
        }
        // BusyBox can start a vendor script by invoking sh with the script as an argument.
        if matches!(stat.name, "sh" | "ash" | "busybox")
            && if_present(fs::read(path.join("cmdline")))?
                .is_some_and(|cmd| vendor_command(&cmd, station))
        {
            return Err("stock processes are active".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_requires_root_and_the_base_panel_command() {
        assert!(root_identity("Name: air-display\nUid:\t0\t0\t0\t0\n"));
        assert!(!root_identity("Uid: 0 0 1 0"));
        assert!(!root_identity("Uid: 0 0 0"));
        let exe = station_panel_exe(None).unwrap();
        let command = format!("{}\0--recover-settings\0", exe.display());
        let args: &[&[u8]] = &[b"--recover-settings"];
        assert!(exact_command(command.as_bytes(), &exe, args));
        let extra = format!("{command}extra\0");
        assert!(!exact_command(extra.as_bytes(), &exe, args));
    }

    #[test]
    fn stat_is_parsed_after_the_entire_comm() {
        let text = format!("42 (a ) b) S 19 {} 12345 0 0", "0 ".repeat(17));
        let stat = Stat::parse(&text).unwrap();
        assert_eq!((stat.name, stat.parent, stat.start), ("a ) b", 19, 12345));
        assert!(!stat.dead());
        assert!(Stat::parse(&text.replace(" S ", " Z ")).unwrap().dead());
        assert!(Stat::parse("42 (missing fields) S").is_err());
    }

    #[test]
    fn validates_launch_directory_and_pid() {
        assert!(panel_directory(
            Path::new("/tmp/air-station.A0B1C2"),
            b"air-station."
        ));
        for dir in [
            "/var/tmp/air-station.A0B1C2",
            "/tmp/air-station.A0B1C",
            "/tmp/air-station.A0-1C2",
        ] {
            assert!(!panel_directory(Path::new(dir), b"air-station."));
        }
        assert!(Process::new("../self", "999").is_err());
        assert!(Process::new("0", "999").is_err());
        assert!(Process::new("17", "0").is_err());
    }

    #[test]
    fn station_launch_requires_the_exact_command_and_session_directory() {
        let exe = Path::new(APPLIANCE).join("air-service");
        let args: &[&[u8]] = &[b"--station", b"--port", b"18787"];
        assert!(exact_command(
            format!("{APPLIANCE}/air-service\0--station\0--port\x0018787\0").as_bytes(),
            &exe,
            args
        ));
        for bad in [
            "air-service\0--station\0--port\x0018787\0".to_owned(),
            format!("{APPLIANCE}/air-service\0--station\0--port\x0018788\0"),
            format!("{APPLIANCE}/air-service\0--station\0--port\x0018787\0--extra\0"),
            format!("{APPLIANCE}/air-service\0--station\0--port\x0018787"),
        ] {
            assert!(!exact_command(bad.as_bytes(), &exe, args));
        }
        assert!(panel_directory(
            Path::new("/tmp/air-station.a1B2c3"),
            b"air-station."
        ));
        assert!(!panel_directory(
            Path::new("/tmp/air-boot.a1B2c3"),
            b"air-station."
        ));
    }

    #[test]
    fn station_panel_executable_uses_the_configured_sha256_slot() {
        let sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let base = device_paths::PANEL;
        let slot = format!("{APPLIANCE}/panels/{sha256}/air-display");
        let args: &[&[u8]] = &[b"--station-panel", b"42", b"100", b"43", b"101"];

        for (configured_hash, expected, other) in [
            (None, base, slot.as_str()),
            (Some(sha256.as_ref()), slot.as_str(), base),
        ] {
            let exe = station_panel_exe(configured_hash).unwrap();
            assert_eq!(exe.as_os_str(), std::ffi::OsStr::new(expected));
            let cmdline = format!("{expected}\0--station-panel\x0042\x00100\x0043\x00101\0");
            assert!(exact_command(cmdline.as_bytes(), &exe, args));
            for other in [
                other.to_owned(),
                expected.replace("/air-display", "/./air-display"),
                expected.replace("/air-display", "/air-display (deleted)"),
                format!("{APPLIANCE}/panels/{}/air-display", "f".repeat(64)),
            ] {
                assert!(!exact_command(
                    cmdline.replacen(expected, &other, 1).as_bytes(),
                    &exe,
                    args
                ));
            }
        }
    }

    #[test]
    fn station_panel_rejects_malformed_sha256_values() {
        use std::ffi::OsStr;

        let mut bytes = [b'0'; 65];
        for len in [0, 63, 65] {
            assert!(station_panel_exe(Some(OsStr::from_bytes(&bytes[..len]))).is_err());
        }
        for invalid in [b'A', b'g', b'/', b' ', 0xff] {
            bytes[63] = invalid;
            assert!(station_panel_exe(Some(OsStr::from_bytes(&bytes[..64]))).is_err());
        }
    }

    #[test]
    fn station_detects_miio_even_when_the_client_is_gone() {
        for name in [
            "miio_client",
            "miio_helper",
            "miio.sh",
            "miio_client_hel",
            "miio_client_helper_nomqtt.sh",
            "miio_recv_line",
            "miio_send_line",
        ] {
            assert!(vendor_process(name.as_bytes(), true));
            assert!(!vendor_process(name.as_bytes(), false));
        }
        let helper = b"/bin/sh\0/data/bin/miio/miio_client_helper_nomqtt.sh\0";
        assert!(vendor_command(helper, true));
        assert!(!vendor_command(helper, false));
        assert!(vendor_command(
            b"busybox\0ash\0/data/bin/miio/miio.sh\0helper_restart\0",
            true
        ));
        assert!(!vendor_command(b"sh\0status.sh\0miio_client\0", true));
        assert!(!vendor_command(b"sh\0check-miio.sh\0", true));
        assert!(!vendor_command(b"busybox\0cat\0miio.sh\0", true));
    }

    #[test]
    fn detects_watchdog_as_a_shell_script() {
        let watchdog_command = |cmd: &[u8]| vendor_command(cmd, false);
        assert!(watchdog_command(b"/bin/sh\0/data/bin/watchdog.sh\0"));
        assert!(watchdog_command(b"busybox\0ash\0/data/bin/watchdog.sh\0"));
        assert!(!watchdog_command(b"sh\0appliance-guard.sh\0"));
        assert!(!watchdog_command(b"sh\0cleanup-watchdog.sh\0"));
    }
}
