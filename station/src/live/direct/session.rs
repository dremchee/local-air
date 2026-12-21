//! Runtime ownership checks and the supervisor shutdown protocol.
use crate::{
    history::archive::Archive,
    live::{
        battery,
        clock::Boot,
        co2::{self, Co2},
        probe::Handoff,
        Result,
    },
    supervisor::shutdown::Session,
};
use std::{
    env, fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Instant,
};

pub(super) struct RunSession {
    owner: Option<Handoff>,
    dev: bool,
    boot_trial: bool,
    supervised: bool,
    pub appliance_child: bool,
    appliance: Option<Appliance>,
    session: Option<Session>,
    shutdown: bool,
    pub appliance_stopped: bool,
}

impl RunSession {
    pub fn new(owner: Option<Handoff>, dev: bool, duration: Option<u64>) -> Result<Self> {
        let supervised = env::var_os("LOCAL_AIR_SUPERVISED");
        let appliance_child = owner.is_none()
            && duration.is_none()
            && supervised.as_deref().is_some_and(|v| v == "1")
            && env::var_os("LOCAL_AIR_APPLIANCE").is_some_and(|v| v == "1");
        let supervised = supervised.is_some();
        let boot_trial = supervised && owner.is_none() && duration.is_some();
        let session = if owner.is_none() && duration.is_none() {
            Session::configured(supervised)?
        } else {
            None
        };
        let proc_root = Path::new("/proc");
        let appliance = if appliance_child {
            let cwd = env::current_dir()?;
            if session.is_none()
                || env::var_os("LOCAL_AIR_SHUTDOWN_DIR").as_deref() != Some(cwd.as_os_str())
            {
                return Err(
                    "appliance child requires its private shutdown working directory".into(),
                );
            }
            Some(Appliance::new(cwd, proc_root)?)
        } else {
            None
        };
        Ok(Self {
            owner,
            dev,
            boot_trial,
            supervised,
            appliance_child,
            appliance,
            session,
            shutdown: false,
            appliance_stopped: false,
        })
    }

    pub fn boot_mode(&self) -> Boot {
        if self.appliance_child {
            Boot::Appliance {
                rtc_failed: env::var_os("LOCAL_AIR_RTC_FAILED").is_some(),
            }
        } else {
            Boot::Strict
        }
    }

    pub fn stop_requested(&self) -> io::Result<bool> {
        match &self.appliance {
            Some(appliance) => appliance.stopped(Path::new("/proc")),
            None => Ok(false),
        }
    }

    pub fn log(&self, message: fmt::Arguments<'_>) -> io::Result<bool> {
        station_log(message, self.appliance_child)
    }

    /// Check stop requests before touching any sensor or acknowledging shutdown.
    pub fn should_stop(
        &mut self,
        until: Option<Instant>,
        start: Instant,
        count: u64,
        kind: Co2,
        trial: Option<&mut battery::Trial>,
    ) -> Result<bool> {
        if until.is_some_and(|end| Instant::now() >= end)
            || (self.dev && Path::new("dev.stop").exists())
            || (self.boot_trial && Path::new("station.stop").exists())
        {
            return Ok(true);
        }
        if self.stop_requested()? {
            self.appliance_stopped = true;
            return Ok(true);
        }
        if let Some(s) = &self.session {
            if count > 0 && s.requested()? {
                self.shutdown = true;
                return Ok(true);
            }
        }
        if let Some(h) = self.owner {
            h.check(Path::new("/proc"))?;
            if let Some(test) = trial {
                if test.poll(start.elapsed())? {
                    return Ok(true);
                }
            } else {
                battery::external_only()?;
            }
        } else if count % 15 == 0 {
            co2::available(kind, None)?;
        }
        Ok(false)
    }

    /// Arm shutdown after the first published cycle, then allow clock recovery.
    pub fn arm(&self) -> Result<bool> {
        if let Some(s) = &self.session {
            s.arm()?;
            return Ok(self.appliance_child);
        }
        Ok(false)
    }

    pub fn heartbeat(&mut self, count: u64, stalled: bool) -> Result<bool> {
        if self.supervised
            && !stalled
            && pipe_closed(
                writeln!(io::stdout().lock(), "heartbeat {count}"),
                self.appliance_child,
            )?
        {
            self.appliance_stopped = true;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn finish(&self, archive: Archive, acknowledge: bool) -> Result<()> {
        let session = self
            .session
            .as_ref()
            .filter(|_| acknowledge && self.shutdown);
        finish_station(archive, session, self.supervised)
    }

    pub fn check_coverage(&self) -> bool {
        !self.dev && !self.appliance_stopped && !self.shutdown
    }
}

fn parent_pid(proc_root: &Path) -> io::Result<u32> {
    fs::read_to_string(proc_root.join("self/status"))?
        .lines()
        .find_map(|line| line.strip_prefix("PPid:"))
        .and_then(|pid| pid.trim().parse().ok())
        .ok_or_else(|| io::Error::other("missing parent PID"))
}

pub(super) struct Appliance {
    cwd: PathBuf,
    parent: Option<u32>,
}

impl Appliance {
    pub(super) fn new(cwd: PathBuf, proc_root: &Path) -> io::Result<Self> {
        let pid = parent_pid(proc_root)?;
        let parent = proc_root.join(pid.to_string());
        let identity = fs::read_link(parent.join("exe"))
            .and_then(|exe| fs::read(parent.join("cmdline")).map(|cmdline| (exe, cmdline)));
        let parent = match identity {
            // The original parent can vanish between reading PPid and opening its files.
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
            Ok((exe, cmdline)) => {
                if cmdline.is_empty() || parent_pid(proc_root)? != pid {
                    None
                } else if exe == device_paths::Programs::running().service_path()
                    && cmdline.split(|&b| b == 0).nth(1) == Some(b"--appliance")
                {
                    Some(pid)
                } else if pid == 1 {
                    None
                } else {
                    return Err(io::Error::other("unexpected appliance parent"));
                }
            }
        };
        Ok(Self { cwd, parent })
    }

    pub(super) fn stopped(&self, proc_root: &Path) -> io::Result<bool> {
        if self.cwd.join("station.stop").try_exists()? {
            return Ok(true);
        }
        let Some(pid) = self.parent else {
            return Ok(true);
        };
        // A reused PID cannot restore the kernel's original parent relationship.
        Ok(parent_pid(proc_root)? != pid)
    }
}

pub(super) fn pipe_closed(written: io::Result<()>, appliance: bool) -> io::Result<bool> {
    match written {
        Ok(()) => Ok(false),
        Err(e) if appliance && e.kind() == io::ErrorKind::BrokenPipe => Ok(true),
        Err(e) => Err(e),
    }
}

fn station_log(message: fmt::Arguments<'_>, appliance: bool) -> io::Result<bool> {
    if appliance {
        pipe_closed(writeln!(io::stdout().lock(), "{message}"), true)
    } else {
        println!("{message}");
        Ok(false)
    }
}

pub(super) fn finish_station(
    mut archive: Archive,
    session: Option<&Session>,
    supervised: bool,
) -> Result<()> {
    archive.set_sampling(false)?;
    archive.checkpoint()?;
    if let Some(s) = session {
        let integrity: String =
            archive
                .connection()
                .query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        if integrity != "ok" {
            return Err("invalid history during shutdown".into());
        }
        drop(archive);
        s.saved(supervised)?;
    }
    Ok(())
}
