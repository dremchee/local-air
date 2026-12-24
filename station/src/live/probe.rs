//! Exclusive access to an already powered, independently released sensor.
//! Never stops services, removes locks, changes power, or accesses ttyS2.
use super::{co2, text, Result};
use crate::sensors::{s8, uart};
use rustix::fs::{open, Mode, OFlags};
use std::{
    fs, io,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
};

const PORT: &str = "/dev/ttyS0";

// The original launcher remains the parent during the trial. It cannot
// reap the exited app until SIGCONT. Never remove Qt's lock file ourselves.
#[derive(Clone, Copy)]
pub(super) struct Handoff {
    pub(super) watchdog: u32,
    pub(super) watchdog_start: u64,
    pub(super) app: u32,
    pub(super) app_start: u64,
}

fn identity(root: &Path, pid: u32, start: u64, name: &str, state: &str, parent: u32) -> Result<()> {
    let stat = fs::read_to_string(root.join(pid.to_string()).join("stat"))?;
    let fields: Vec<_> = stat.split_whitespace().collect();
    if fields.len() < 22
        || fields[0].parse::<u32>()? != pid
        || fields[1] != name
        || fields[2] != state
        || fields[3].parse::<u32>()? != parent
        || fields[21].parse::<u64>()? != start
    {
        return Err(format!("handoff state changed for PID {pid}").into());
    }
    Ok(())
}

impl Handoff {
    pub(super) fn check(&self, root: &Path) -> Result<()> {
        identity(
            root,
            self.watchdog,
            self.watchdog_start,
            "(watchdog.sh)",
            "T",
            1,
        )?;
        identity(
            root,
            self.app,
            self.app_start,
            "(SnowApp)",
            "Z",
            self.watchdog,
        )?;
        Ok(())
    }

    fn check_lock(&self, path: &Path) -> Result<()> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file()
            || meta.len() > 128
            || fs::read_to_string(path)? != format!("{}\nSnowApp\nrockchip\n", self.app)
        {
            return Err("unexpected ttyS0 owner".into());
        }
        Ok(())
    }
}

pub(super) fn owner_check(proc_root: &Path, device: u64, handoff: Option<Handoff>) -> Result<()> {
    check_owners(proc_root, handoff, |meta| {
        meta.file_type().is_char_device() && meta.rdev() == device
    })
}

pub(super) fn attribute_available(
    proc_root: &Path,
    attr: &Path,
    handoff: Option<Handoff>,
) -> Result<()> {
    let target = fs::metadata(attr)?;
    check_owners(proc_root, handoff, |meta| {
        meta.dev() == target.dev() && meta.ino() == target.ino()
    })
}

/// A process may exit while it is being read: its files disappear, or procfs
/// answers ESRCH for one opened just before.
fn gone(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound
        || e.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error())
}

/// A command that this process starts holds copies of its descriptors until
/// it runs the program. None when the process has exited.
fn started_here(process: &Path) -> Result<Option<bool>> {
    let stat = match fs::read_to_string(process.join("stat")) {
        Err(e) if gone(&e) => return Ok(None),
        other => other?,
    };
    // The name in parentheses may hold spaces and parentheses of its own.
    let parent = stat
        .rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().nth(1))
        .ok_or("unexpected process state")?;
    Ok(Some(parent.parse::<u32>()? == std::process::id()))
}

fn check_owners(
    proc_root: &Path,
    handoff: Option<Handoff>,
    matches: impl Fn(&fs::Metadata) -> bool,
) -> Result<()> {
    if let Some(h) = handoff {
        h.check(proc_root)?;
    }
    for entry in fs::read_dir(proc_root)? {
        let entry = entry?;
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if pid == std::process::id() || handoff.is_some_and(|h| pid == h.app) {
            continue;
        }
        let path = entry.path();
        let comm = match fs::read_to_string(path.join("comm")) {
            Err(e) if gone(&e) => continue,
            other => other?,
        };
        if comm.trim() == "SnowApp"
            || (comm.trim() == "watchdog.sh" && !handoff.is_some_and(|h| pid == h.watchdog))
        {
            return Err(
                format!("{} (PID {pid}) active, sensor access blocked", comm.trim()).into(),
            );
        }
        let fds = match fs::read_dir(path.join("fd")) {
            Err(e) if gone(&e) => continue,
            other => other?,
        };
        for fd in fds {
            let fd = match fd {
                Err(e) if gone(&e) => break,
                other => other?,
            };
            let meta = match fs::metadata(fd.path()) {
                Err(e) if gone(&e) => continue,
                other => other?,
            };
            if matches(&meta) {
                if started_here(&path)? != Some(false) {
                    break;
                }
                return Err(format!("sensor already open by PID {pid}").into());
            }
        }
    }
    Ok(())
}

fn free(device: u64, handoff: Option<Handoff>) -> Result<()> {
    for lock in ["/tmp/LCK..ttyS0", "/var/lock/LCK..ttyS0"] {
        match fs::symlink_metadata(lock) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
            Ok(_) => handoff
                .ok_or("ttyS0 lock present, S8 probe blocked")?
                .check_lock(Path::new(lock))?,
        }
    }
    let root = Path::new("/proc");
    owner_check(root, device, handoff)?;
    if let Some(h) = handoff {
        h.check(root)?;
    }
    Ok(())
}

pub fn probe_co2() -> Result<()> {
    probe(None)
}

pub fn probe_handoff(
    watchdog: &str,
    watchdog_start: &str,
    app: &str,
    app_start: &str,
) -> Result<()> {
    probe(Some(handoff(watchdog, watchdog_start, app, app_start)?))
}

pub(super) fn handoff(
    watchdog: &str,
    watchdog_start: &str,
    app: &str,
    app_start: &str,
) -> Result<Handoff> {
    Ok(Handoff {
        watchdog: watchdog.parse()?,
        watchdog_start: watchdog_start.parse()?,
        app: app.parse()?,
        app_start: app_start.parse()?,
    })
}

pub(super) fn available(handoff: Option<Handoff>) -> Result<()> {
    if text("/sys/class/tty/ttyS0/dev")? != "4:64" {
        return Err("unexpected port".into());
    }
    let meta = fs::symlink_metadata(PORT)?;
    if !meta.file_type().is_char_device() || meta.rdev() != 0x440 {
        return Err("unexpected ttyS0 device".into());
    }
    free(meta.rdev(), handoff)
}
pub(super) fn acquire(handoff: Option<Handoff>) -> Result<uart::Co2> {
    available(handoff)?;
    let meta = fs::symlink_metadata(PORT)?;
    let port = fs::File::from(open(
        PORT,
        OFlags::RDWR | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    if port.metadata()?.rdev() != meta.rdev() {
        return Err("ttyS0 changed".into());
    }
    free(meta.rdev(), handoff)?;
    let sensor = uart::Co2::new(port, s8::Correction::default())?;
    free(meta.rdev(), handoff)?;
    Ok(sensor)
}

fn probe(handoff: Option<Handoff>) -> Result<()> {
    let kind = super::hardware::Board::device().configured()?;
    let mut sensor = co2::Sensor::acquire(kind, handoff)?;
    let reading = sensor
        .sample(std::time::Duration::from_secs(2))
        .map_err(|e| format!("{} sample failed: {e:?}", kind.name()))?;
    let source = if kind == co2::Co2::S8 {
        "ttyS0"
    } else {
        "scd30_co2"
    };
    drop(sensor);
    println!(
        "{}",
        serde_json::json!({"simulated":false,"source":source,"sensor":"co2",
        "raw":reading.raw_ppm,"value":reading.ppm,"unit":"ppm"})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_active_launcher_or_an_open_device_even_under_an_alias() {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("local-air-check-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let pid = dir.join("2147483646");
        fs::create_dir(&pid).unwrap();
        fs::create_dir(pid.join("fd")).unwrap();
        let dev = fs::metadata("/dev/null").unwrap().rdev();
        let parent = |id: u32| {
            fs::write(pid.join("stat"), format!("2147483646 (a) b) S {id} 1 1")).unwrap();
        };
        // In a container this test can be process 1 itself.
        let stranger = std::process::id() + 1;
        parent(stranger);
        for name in ["watchdog.sh", "SnowApp"] {
            fs::write(pid.join("comm"), name).unwrap();
            assert!(owner_check(&dir, dev, None).is_err());
        }
        fs::write(pid.join("comm"), "other").unwrap();
        assert!(owner_check(&dir, dev, None).is_ok());
        symlink("/dev/null", pid.join("fd/3")).unwrap();
        assert!(owner_check(&dir, dev, None).is_err());
        // Our own command, before it runs its program.
        parent(std::process::id());
        assert!(owner_check(&dir, dev, None).is_ok());
        parent(stranger);
        fs::remove_file(pid.join("fd/3")).unwrap();
        let attr = dir.join("scd30_co2");
        fs::write(&attr, "0x441d0000").unwrap();
        assert!(attribute_available(&dir, &attr, None).is_ok());
        symlink(&attr, pid.join("fd/4")).unwrap();
        assert!(attribute_available(&dir, &attr, None).is_err());
        fs::remove_file(pid.join("fd/4")).unwrap();
        fs::remove_file(attr).unwrap();
        fs::remove_file(pid.join("comm")).unwrap();
        fs::remove_file(pid.join("stat")).unwrap();
        fs::remove_dir(pid.join("fd")).unwrap();
        fs::remove_dir(pid).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn a_process_that_exits_during_the_scan_is_not_an_error() {
        use rustix::io::Errno;
        let error = |code: Errno| io::Error::from_raw_os_error(code.raw_os_error());
        assert!(gone(&error(Errno::SRCH)));
        assert!(gone(&error(Errno::NOENT)));
        assert!(!gone(&error(Errno::ACCESS)));
        assert!(!gone(&error(Errno::IO)));
    }

    #[test]
    fn handoff_requires_the_original_stopped_parent_and_its_exited_child() {
        let root = std::env::temp_dir().join(format!("handoff-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for pid in ["191", "254"] {
            fs::create_dir(root.join(pid)).unwrap();
        }
        let lease = Handoff {
            watchdog: 191,
            watchdog_start: 789,
            app: 254,
            app_start: 809,
        };
        let stat = |pid: u32, name: &str, state: &str, parent: u32, start: u64| {
            fs::write(
                root.join(format!("{pid}/stat")),
                format!(
                    "{pid} ({name}) {state} {parent} {}{start} 0",
                    "0 ".repeat(17)
                ),
            )
            .unwrap()
        };
        stat(191, "watchdog.sh", "T", 1, 789);
        stat(254, "SnowApp", "Z", 191, 809);
        assert!(lease.check(&root).is_ok());
        for (state, parent, start) in [
            ("S", 191, 809),
            ("T", 191, 809),
            ("Z", 1, 809),
            ("Z", 191, 900),
        ] {
            stat(254, "SnowApp", state, parent, start);
            assert!(lease.check(&root).is_err());
        }
        stat(254, "SnowApp", "Z", 191, 809);
        for (state, start) in [("S", 789), ("T", 890)] {
            stat(191, "watchdog.sh", state, 1, start);
            assert!(lease.check(&root).is_err());
        }
        let lock = root.join("LCK..ttyS0");
        fs::write(&lock, "254\nSnowApp\nrockchip\n").unwrap();
        assert!(lease.check_lock(&lock).is_ok());
        fs::write(&lock, "255\nSnowApp\nrockchip\n").unwrap();
        assert!(lease.check_lock(&lock).is_err());
        fs::remove_file(lock).unwrap();
        for pid in ["191", "254"] {
            fs::remove_file(root.join(pid).join("stat")).unwrap();
            fs::remove_dir(root.join(pid)).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
}
