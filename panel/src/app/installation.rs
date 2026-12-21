//! The LCD is the sole confirmation surface for a signed USB first boot.
use crate::services::{
    diagnostics,
    ota::{Slot, BUSY},
    package,
};
use crate::{
    app::App,
    nav::{Contact, Page},
    screen::Mode,
    system::{self, Power},
    touch::Pointer,
    Result,
};
use egui::{pos2, Rect};
use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

const SCRIPT: &str = "/tmp/air-appliance/install.sh";
const READY: &str = "/tmp/air-appliance/ready";
const HIDE_FOR: Duration = Duration::from_secs(8);
pub(crate) const OVERLAY_TOP: f32 = 562.;
pub(crate) const ENTRY: Rect = Rect::from_min_max(pos2(30., 600.), pos2(690., 690.));
pub(crate) const PRIMARY: Rect = Rect::from_min_max(pos2(30., 494.), pos2(690., 584.));
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Phase {
    #[default]
    Hidden,
    Offer,
    Confirm,
    Restore,
    Installing,
    Returning,
    Restoring,
    Failed,
    RestoreFailed,
    Power,
    Done,
    RestartRequested,
    Restarting,
    RestartPower,
    RestartFailed,
    Offline,
}

#[derive(Default)]
pub struct Installation {
    pub phase: Phase,
    pub stock: bool,
    pub(crate) pulse: u8,
    pub(crate) press: Option<Contact>,
    pub(crate) drag: f32,
    hidden: Option<(Page, Duration)>,
    job: Option<thread::JoinHandle<Phase>>,
    restart: Option<(Duration, Slot<'static>)>,
}

impl Installation {
    pub fn detect(&mut self) {
        use std::os::unix::fs::MetadataExt;
        // The boot launcher creates this private directory before the guard.
        let private = fs::symlink_metadata("/tmp/air-appliance")
            .is_ok_and(|m| m.is_dir() && m.uid() == 0 && m.mode() & 0o077 == 0);
        if !private
            || !fs::symlink_metadata(SCRIPT)
                .is_ok_and(|m| m.is_file() && m.uid() == 0 && m.mode() & 0o077 == 0)
            || fs::read_to_string("/tmp/air-appliance/session")
                .ok()
                .is_none_or(|s| {
                    std::env::current_dir().ok().as_deref() != Some(Path::new(s.trim()))
                })
        {
            return;
        }
        let Ok(profile) = fs::read_to_string("/tmp/air-appliance/install.profile") else {
            return;
        };
        self.stock = match profile.trim() {
            "stock" => true,
            "custom" => false,
            _ => return,
        };
        // A display process can restart within the same USB boot. Never
        // offer installation again once it has been confirmed.
        self.phase = if !Path::new(device_paths::BIN).join("keep").exists() {
            Phase::Offer
        } else if dispatcher_installed() {
            Phase::Done
        } else {
            Phase::Hidden
        };
    }
}

impl App {
    // Called after the display preferences have been flushed. The existing
    // USB guard, not the LCD, stops the pair and verifies history before reboot.
    pub fn commit_install_restart(&mut self, saved: bool, now: Duration) -> bool {
        let dir = Path::new(".");
        if self.maintenance.installation.phase == Phase::RestartRequested {
            let ready = saved
                && self.can_shutdown
                && self.power == Power::Closed
                && self.navigation.page == Page::Installation
                && self.screen.mode == Mode::Active
                && dispatcher_installed()
                && Path::new(READY).is_file();
            self.maintenance.installation.phase = if !ready {
                Phase::RestartFailed
            } else if !diagnostics::powered() {
                Phase::RestartPower
            } else if let Some(slot) =
                Slot::claim(&BUSY).filter(|_| system::request_usb_restart(dir).is_ok())
            {
                self.maintenance.installation.restart = Some((now + Duration::from_secs(10), slot));
                self.power = Power::Waiting;
                Phase::Restarting
            } else {
                Phase::RestartFailed
            };
            return true;
        }

        // The guard polls every two seconds. Withdraw an unclaimed request
        // if the cable was unplugged, so reconnecting cannot trigger it later.
        if self
            .maintenance
            .installation
            .restart
            .as_ref()
            .is_some_and(|(deadline, _)| now >= *deadline)
        {
            self.maintenance.installation.restart = None;
            if system::usb_restart_timed_out(dir) {
                self.power = Power::Closed;
                self.maintenance.installation.phase = Phase::RestartFailed;
                return true;
            }
        }
        false
    }

    pub fn installation_visible(&self) -> bool {
        self.maintenance.installation.phase == Phase::Offer
            && !self.screen.prefs.setup_pending
            // Leave approval buttons reachable. A pending editor also needs
            // its own page to receive the result of a scan or a save.
            && self.connectivity.web.pending.is_none()
            && !(matches!(self.navigation.page, Page::Wifi(_)) && self.connectivity.wifi.busy())
            && !(matches!(self.navigation.page, Page::Weather(_)) && self.editors.weather.busy())
            && self.navigation.page != Page::Installation
            && !self.maintenance.installation
                .hidden
                .is_some_and(|(page, _)| page == self.navigation.page)
            && self.power == Power::Closed
            && self.screen.mode == Mode::Active
    }

    // Capture the entire contact before any editor can handle a key underneath.
    pub(crate) fn installation_input(&mut self, event: Pointer, now: Duration) -> bool {
        if let Some((_, deadline)) = &mut self.maintenance.installation.hidden {
            *deadline = now + HIDE_FOR;
        }
        let visible = self.installation_visible();
        let offer = &mut self.maintenance.installation;
        match event {
            Pointer::Down(p) if visible && p.y >= OVERLAY_TOP => {
                offer.press = Some(Contact::new(p, 0., false));
            }
            Pointer::Down(_) => return false,
            Pointer::Cancel => {
                if offer.press.take().is_none() {
                    return false;
                }
                offer.drag = 0.;
            }
            Pointer::Move(p) | Pointer::Up(p) => {
                let Some(mut press) = offer.press.take() else {
                    return false;
                };
                press.track(p, true, 12.);
                let dy = (p.y - press.start.y).max(0.);
                if matches!(event, Pointer::Move(_)) {
                    offer.drag = if press.scrolling { dy } else { 0. };
                    offer.press = Some(press);
                } else {
                    offer.drag = 0.;
                    if visible && press.scrolling && (dy >= 40. || p.y >= 712.) {
                        offer.hidden = Some((self.navigation.page, now + HIDE_FOR));
                    } else if visible
                        && !press.dragged
                        && ENTRY.contains(press.start)
                        && ENTRY.contains(p)
                    {
                        offer.phase = Phase::Confirm;
                        self.go_to(Page::Installation);
                    }
                }
            }
        }
        true
    }

    pub fn poll_installation(&mut self, now: Duration, get: fn(&str) -> Result<Value>) -> bool {
        use Phase::*;
        let reveal = self
            .maintenance
            .installation
            .hidden
            .is_some_and(|(page, deadline)| {
                page != self.navigation.page || (now >= deadline && !self.touching())
            });
        if reveal {
            self.maintenance.installation.hidden = None;
        }
        let visible = self.installation_visible();
        let install = &mut self.maintenance.installation;
        if visible {
            let frame = ((now.as_millis() / 100) % 18) as u8;
            let changed = frame != install.pulse;
            install.pulse = frame;
            return reveal || changed;
        }
        if install.job.as_ref().is_some_and(|job| job.is_finished()) {
            install.phase = install.job.take().unwrap().join().unwrap_or(Failed);
            return true;
        }
        if install.job.is_none() && matches!(install.phase, Installing | Returning) {
            let restore = install.phase == Returning;
            match thread::Builder::new()
                .name("usb-confirm".into())
                .spawn(move || run(restore, get))
            {
                Ok(job) => install.job = Some(job),
                Err(_) => install.phase = Failed,
            }
            return true;
        }
        false
    }
}

fn dispatcher_installed() -> bool {
    use std::os::unix::fs::MetadataExt;
    let ota = Path::new(device_paths::ROOT).join("ota");
    let Ok(start) = fs::symlink_metadata("/data/etc/init.d/start.sh") else {
        return false;
    };
    ota.join("public.key").is_file()
        && fs::symlink_metadata(ota.join("dispatcher"))
            .is_ok_and(|d| d.is_file() && d.dev() == start.dev() && d.ino() == start.ino())
}

fn shell() -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.env_clear()
        .env("PATH", "/sbin:/bin:/usr/sbin:/usr/bin")
        .stdin(Stdio::null());
    cmd
}

fn run(restore: bool, get: fn(&str) -> Result<Value>) -> Phase {
    let Some(_slot) = Slot::claim(&BUSY) else {
        return Phase::Failed;
    };
    for _ in 0..100 {
        if Path::new(READY).is_file() {
            break;
        }
        if Path::new("return.request").exists() || Path::new("shutdown.request").exists() {
            return Phase::Failed;
        }
        thread::sleep(Duration::from_secs(1));
    }
    if !diagnostics::powered() {
        return Phase::Power;
    }
    if !Path::new(READY).is_file() {
        return Phase::Failed;
    }
    if restore {
        let script = device_paths::render(include_str!(
            "../../../station/scripts/appliance/restore-stock.sh"
        ));
        if shell()
            .args(["-ec", &script, "restore-stock", "--end-trial"])
            .status()
            .is_ok_and(|s| s.success())
        {
            // The supervisor now owns the hand-off. Do not schedule another job.
            return Phase::Restoring;
        }
        return Phase::RestoreFailed;
    }
    // Execute the same verified bytes for both samples and activation. No
    // path lookup after verification, including during the observation delay.
    let Ok(script) = fs::read_to_string(SCRIPT) else {
        return Phase::Failed;
    };
    if !fs::read_to_string("/tmp/air-appliance/install.sha256")
        .is_ok_and(|hash| hash.trim() == package::sha(script.as_bytes()))
        || verify(get, &script).is_err()
    {
        return Phase::Failed;
    }
    let ok = shell()
        .args(["-ec", &script, "install.sh", "install"])
        .status()
        .is_ok_and(|s| s.success());
    if !Path::new(device_paths::BIN).join("keep").is_file() {
        Phase::Failed
    } else if ok && dispatcher_installed() {
        Phase::Done
    } else {
        Phase::Offline
    }
}

fn sample(script: &str) -> Result<(String, u64, u64)> {
    let out = shell()
        .args(["-ec", script, "install.sh", "sample"])
        .output()?;
    if !out.status.success() {
        return Err("invalid session".into());
    }
    parse(std::str::from_utf8(&out.stdout)?)
}

fn parse(s: &str) -> Result<(String, u64, u64)> {
    let (pids, pair) = s.trim().split_once('\n').ok_or("missing heartbeat")?;
    let (cycle, displayed) = pair
        .strip_prefix("cycle=")
        .and_then(|v| v.split_once(" displayed="))
        .ok_or("invalid heartbeat")?;
    if pids.split(' ').count() != 3
        || !pids
            .split(' ')
            .all(|pid| pid.parse::<u32>().is_ok_and(|n| n > 0))
    {
        return Err("invalid processes".into());
    }
    Ok((pids.to_owned(), cycle.parse()?, displayed.parse()?))
}

fn verify(get: fn(&str) -> Result<Value>, script: &str) -> Result<()> {
    let (pids, cycle, shown) = sample(script)?;
    thread::sleep(Duration::from_secs(7));
    let (last, n, d) = sample(script)?;
    if pids != last || cycle == 0 || shown == 0 || n <= cycle || d <= shown || d < 20 {
        return Err("stalled session".into());
    }
    reports(get, n)?;
    let history = Command::new(device_paths::Programs::CURRENT.service_path())
        .arg("--device-history")
        .output()?;
    if !history.status.success()
        || serde_json::from_slice::<Value>(&history.stdout)?["integrity"] != "ok"
    {
        return Err("history integrity".into());
    }
    Ok(())
}

fn reports(get: impl Fn(&str) -> Result<Value>, cycle: u64) -> Result<()> {
    let health = get("health")?;
    let packet = get("v1/state")?;
    let state = air_sensors::state::StationState::decode(&packet)?;
    // Compare the history's exact channel keys with the collector's packet.
    let sensors = packet["sensors"].as_object().ok_or("no readings")?;
    let co2 = state.sensors.co2;
    if health["simulated"] != false
        || !state.direct()
        || state.clock_available == Some(false)
        || !health["polls"]
            .as_u64()
            .is_some_and(|p| p >= cycle && p - cycle <= 4)
        || co2.status != Some(air_sensors::state::Status::Collecting)
        || co2.value.is_none()
    {
        return Err("invalid readings".into());
    }
    for (window, count) in [("24h", 96), ("30d", 30)] {
        let data = get(&format!("v1/history/{window}"))?;
        if data["simulated"] != false
            || data["window"] != window
            || !sensors.keys().all(|k| {
                data["sensors"][k]
                    .as_array()
                    .is_some_and(|a| a.len() == count)
            })
        {
            return Err("invalid history".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
