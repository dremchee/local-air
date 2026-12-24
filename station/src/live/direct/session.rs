//! Runtime guards, trial accounting, heartbeat and the supervisor shutdown protocol.
use super::{publisher::Published, runner::RUNNERS_SILENCE};
use crate::{
    history::archive::{is_storage, Archive},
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
    timed: bool,
    appliance: Option<Appliance>,
    session: Option<Session>,
    shutdown: bool,
    appliance_stopped: bool,
    trial: Option<battery::Trial>,
    count: u64,
    valid: [u64; 4],
    runners_stalled: bool,
}

impl RunSession {
    pub fn new(
        owner: Option<Handoff>,
        dev: bool,
        duration: Option<u64>,
        trial: Option<battery::Trial>,
    ) -> Result<Self> {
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
            timed: duration.is_some(),
            appliance,
            session,
            shutdown: false,
            appliance_stopped: false,
            trial,
            count: 0,
            valid: [0; 4],
            runners_stalled: false,
        })
    }

    pub fn is_appliance(&self) -> bool {
        self.appliance.is_some()
    }

    pub fn boot_mode(&self) -> Boot {
        if self.is_appliance() {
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
        station_log(message, self.is_appliance())
    }

    pub fn wake(&self, next: Instant, start: Instant) -> Instant {
        self.trial
            .as_ref()
            .and_then(battery::Trial::deadline)
            .map_or(next, |deadline| next.min(start + deadline))
    }

    /// Check stop requests before publishing the next cycle or acknowledging shutdown.
    pub fn should_stop(
        &mut self,
        until: Option<Instant>,
        start: Instant,
        kind: Co2,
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
            if self.count > 0 && s.requested()? {
                self.shutdown = true;
                return Ok(true);
            }
        }
        if let Some(h) = self.owner {
            h.check(Path::new("/proc"))?;
            if let Some(test) = &mut self.trial {
                if test.poll(start.elapsed())? {
                    return Ok(true);
                }
            } else {
                battery::external_only()?;
            }
        } else if self.count % 15 == 0 {
            co2::available(kind, None)?;
        }
        Ok(false)
    }

    /// Count accepted cycles and request the existing one-shot checkpoints.
    pub fn accept_cycle(
        &mut self,
        kind: Co2,
        cycle: &Published,
        failures: [u8; 3],
    ) -> Result<bool> {
        self.count += 1;
        for (n, v) in self.valid.iter_mut().zip(cycle.values) {
            *n += u64::from(v.is_some());
        }
        // Do not let the other runners qualify a blind SCD30 trial.
        if kind == Co2::Scd30
            && (6..=20).contains(&self.count)
            && cycle.values[crate::live::feed::CO2].is_none()
        {
            return Err("SCD30 did not deliver fresh CO2 during startup".into());
        }
        let battery_save = match &mut self.trial {
            Some(test) => test.cycle(cycle.values, failures)?,
            None => false,
        };
        Ok((self.count == 20 && !cycle.boundary) || battery_save)
    }

    /// Arm shutdown after the first published cycle and its checkpoint check,
    /// then allow the appliance to start clock recovery.
    pub fn arm_after_first_cycle(&self) -> Result<bool> {
        if self.count == 1 {
            if let Some(s) = &self.session {
                s.arm()?;
                return Ok(self.is_appliance());
            }
        }
        Ok(false)
    }

    pub fn report_cycle(
        &mut self,
        cycle: &Published,
        last_probe: Instant,
        failures: [u8; 3],
    ) -> Result<bool> {
        let count = self.count;
        let stalled = cycle.observed.saturating_duration_since(last_probe) >= RUNNERS_SILENCE;
        if stalled != self.runners_stalled {
            self.runners_stalled = stalled;
            air_journal::report!("sensor runners stalled={stalled}");
        }
        if self.supervised
            && !stalled
            && pipe_closed(
                writeln!(io::stdout().lock(), "heartbeat {count}"),
                self.is_appliance(),
            )?
        {
            self.appliance_stopped = true;
            return Ok(true);
        }
        if self.dev {
            let mut health = format!("cycle={count} errors={failures:?}");
            if let Some(test) = &self.trial {
                health.push_str(" battery=");
                health.push_str(test.name());
            }
            health.push('\n');
            fs::write("worker.next", health)?;
            fs::rename("worker.next", "worker.health")?;
        } else if (self.timed || cycle.boundary)
            && self.log(format_args!(
                "cycle={count} at={} values={:?} errors={failures:?} clock_trusted={}",
                cycle.stamp.ms, cycle.values, cycle.stamp.trusted
            ))?
        {
            self.appliance_stopped = true;
            return Ok(true);
        }
        Ok(false)
    }

    pub fn finish(&self, archive: Archive, outcome: Result<()>, start: Instant) -> Result<()> {
        if outcome.is_err() {
            // Only previously accepted cycles may be checkpointed here. An error
            // must never acknowledge shutdown, even if a request is pending.
            if let Err(e) = finish_station(archive, None, self.supervised) {
                air_journal::report!("last checkpoint failed: {e}");
            }
            return outcome;
        }
        let session = self.session.as_ref().filter(|_| self.shutdown);
        finish_station(archive, session, self.supervised)?;
        if let Some(test) = &self.trial {
            println!(
                "battery end={} checkpoint=ok station_s={} result={outcome:?}",
                test.name(),
                start.elapsed().as_secs()
            );
        }
        let _ = self.log(format_args!("cycles={} valid={:?}", self.count, self.valid));
        if !self.dev && !self.appliance_stopped && !self.shutdown && self.valid[..3].contains(&0) {
            return Err("incomplete station coverage".into());
        }
        Ok(())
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
    let Some(s) = session else {
        archive.checkpoint()?;
        return Ok(());
    };
    // The owner or a low battery asked to power off. A full disk or a damaged
    // database must not keep the CGS1 on: what cannot be saved is lost.
    match save_for_shutdown(&mut archive) {
        Err(e) if is_storage(&*e) => {
            air_journal::report!("shutting down with unsaved history: {e}");
        }
        other => other?,
    }
    drop(archive);
    s.saved(supervised)?;
    Ok(())
}

fn save_for_shutdown(archive: &mut Archive) -> Result<()> {
    archive.checkpoint()?;
    let integrity: String =
        archive
            .connection()
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        air_journal::report!("history is damaged: {integrity}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::clock::Stamp;

    fn published(co2: Option<f32>, boundary: bool) -> Published {
        Published {
            stamp: Stamp::confirmed(1_797_336_000_000),
            observed: Instant::now(),
            values: [co2, Some(21.), Some(45.), Some(250.)],
            boundary,
        }
    }

    #[test]
    fn startup_checkpoint_is_requested_once_unless_a_quarter_was_written() {
        for boundary in [false, true] {
            let mut session = RunSession::new(None, false, Some(60), None).unwrap();
            for count in 1..=21 {
                let cycle = published(Some(700.), count == 20 && boundary);
                assert_eq!(
                    session.accept_cycle(Co2::Scd30, &cycle, [0; 3]).unwrap(),
                    count == 20 && !boundary
                );
            }
        }
    }

    #[test]
    fn scd30_startup_requires_fresh_co2_beginning_with_cycle_six() {
        let mut session = RunSession::new(None, false, Some(60), None).unwrap();
        let cycle = published(None, false);
        for _ in 1..=5 {
            assert!(!session.accept_cycle(Co2::Scd30, &cycle, [0; 3]).unwrap());
        }
        let error = session
            .accept_cycle(Co2::Scd30, &cycle, [0; 3])
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "SCD30 did not deliver fresh CO2 during startup"
        );
    }
}
