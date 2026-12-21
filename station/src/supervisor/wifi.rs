//! Reuse the configured wlan0 profile. Do not expose SSIDs, IPs or credentials.
use device_paths::vendor::{vendor_command, vendor_process};
use serde::Serialize;
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

mod lease;
mod network;
use lease::*;
pub use network::status;
use network::*;

// The private, fresh station directory also negotiates support with the
// panel. Older supervisors never create the lock and only allow scans.
pub(super) fn check_appliance_start(proc: &Path, dir: &Path) -> io::Result<()> {
    if Network::processes_at(proc, Some(dir))?.vendor {
        return Err(io::Error::other("stock processes are active"));
    }
    Ok(())
}

pub(super) fn prepare(dir: &Path) -> io::Result<()> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.join("wifi.lock"))?;
    // Lack of option 42 support must never fail station or Wi-Fi startup.
    let _ = prepare_hook(dir);
    Ok(())
}

pub(super) fn exclusive(dir: &Path) -> io::Result<fs::File> {
    let file = fs::File::open(dir.join("wifi.lock"))?;
    file.try_lock().map_err(io::Error::from)?;
    Ok(file)
}

// Use the very same selector as the launcher. Only the autonomous session
// has a private working directory and holds wifi.lock during this call.
fn restore_script() -> String {
    concat!(
        include_str!("../../scripts/appliance/appliance-wifi.sh"),
        r#"
control=/tmp/air-appliance
work=.
config=/data/etc/wifi/wifi.conf
cli=/usr/sbin/wpa_cli
test -f "$config" && test -x "$cli" || exit 0
restore_wifi_locked
"#
    )
    .replace("@CGS_WIFI@", device_paths::WIFI)
}

fn restore_oem(dir: &Path) -> bool {
    Command::new("/bin/sh")
        .current_dir(dir)
        .args(["-c", &restore_script()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[derive(Clone, Copy, PartialEq)]
enum Candidate {
    Command(Action, Option<u32>),
    Static(u32),
}

#[derive(Default)]
struct Monitor {
    oem_attempts: u8,
    previous: Option<u32>,
    reconnect: bool,
    released: Option<u32>,
    pending: Option<Candidate>,
    dhcp_address: bool,
}

impl Monitor {
    fn plan(&self, net: &Network, rollback: bool) -> Option<Action> {
        if net.vendor {
            return None;
        }
        if !net.up {
            return Some(Action::Up);
        }
        if !net.supplicant {
            return Some(Action::Supplicant);
        }
        if net.disconnected {
            return Some(Action::Reconnect);
        }
        if !net.associated {
            return None;
        }
        if !net.dhcp {
            // Never replace a static address.
            return (!net.ipv4).then_some(Action::Lease);
        }
        let pid = net.client?;
        // Resume a released client even if the association changed again
        // or the deconfig script left an address behind.
        if !net.ipv4 || self.released == Some(pid) {
            return Some(Action::Renew(pid));
        }
        if rollback || matches!((self.previous, net.profile), (Some(a), Some(b)) if a != b) {
            return Some(Action::Release(pid));
        }
        self.reconnect.then_some(Action::Renew(pid))
    }

    fn observe(&mut self, net: &Network, dir: Option<&Path>) -> Option<Action> {
        // A successful panel transaction already verified a new lease.
        // On rollback, wait for association before asking udhcpc to renew.
        let mut rollback = false;
        if let Some(dir) = dir {
            // A DHCP client can exit without removing its address. Do not
            // infer a static configuration from the missing process alone.
            let marker = dir.join("clock.lease");
            let lease = if net.hooked {
                Ok(true)
            } else {
                marker.try_exists()
            };
            if net.up && !net.ipv4 {
                self.dhcp_address = false;
            } else if net.ipv4 && (net.dhcp || matches!(lease, Ok(true))) {
                self.dhcp_address = true;
            }
            if !net.hooked && matches!(lease, Ok(true)) {
                let _ = fs::remove_file(dir.join("clock.dhcp"));
                if net.dhcp && net.client.is_none() {
                    // Multiple clients cannot establish which lease owns
                    // this address. Keep the clock paused until resolved.
                    pending_lease(dir);
                } else {
                    let _ = fs::remove_file(marker);
                }
            }
            // An interrupted panel transaction needs reconciliation first.
            // Keep the control socket available for that recovery.
            if net.up && net.supplicant && dir.join("wifi.pending").try_exists().unwrap_or(true) {
                let _ = fs::remove_file(dir.join("clock.dhcp"));
                self.pending = None;
                return None;
            }
            let path = dir.join("wifi.dhcp");
            if let Ok(receipt) = fs::read_to_string(&path) {
                if let Ok(id) = receipt.parse::<u32>() {
                    *self = Self {
                        previous: Some(id),
                        dhcp_address: self.dhcp_address,
                        ..Self::default()
                    };
                    let _ = fs::remove_file(&path);
                } else if receipt == "renew" {
                    rollback = true;
                }
            }
            let switched = matches!((self.previous, net.profile), (Some(a), Some(b)) if a != b);
            if net.hooked && (!net.associated || rollback || switched) {
                // Even if the original profile returns before the second
                // observation, obtain a new acknowledgement.
                self.reconnect = true;
                pending_lease(dir);
            } else if net.hooked && !net.ipv4 {
                // A lost address can leave both the old resolver and the
                // carrier up. Wait for the hook before using either again.
                pending_lease(dir);
            }
            if !net.associated
                || !net.ipv4
                || net.client.is_none()
                || rollback
                || (self.previous.is_some() && self.previous != net.profile)
            {
                let _ = fs::remove_file(dir.join("clock.dhcp"));
            }
            // Restoring a saved network requests renewal even for static
            // IPv4. No udhcpc will acknowledge it, so unblock network time
            // after two observations under wifi.lock, without changing wlan0.
            if rollback
                && net.up
                && net.supplicant
                && net.associated
                && !net.disconnected
                && !net.vendor
                && net.ipv4
                && !net.dhcp
                && !self.dhcp_address
                && matches!(lease, Ok(false))
            {
                if let Some(profile) = net.profile {
                    let candidate = Candidate::Static(profile);
                    if self.pending.replace(candidate) == Some(candidate) {
                        let _ = fs::remove_file(path);
                        self.pending = None;
                        self.previous = Some(profile);
                    }
                    return None;
                }
            }
        }
        // The disconnected state can be shorter than our polling interval.
        // The station may already be scanning or associating at the next tick.
        if !net.associated {
            self.reconnect = true;
        }
        let action = self.plan(net, rollback).or_else(|| {
            // A successful USR1 can leave an old IPv4 behind even if the
            // OEM hook failed. Require two observations, just like link loss.
            let retry = Action::RetryRenew(net.client?);
            (net.up
                && net.associated
                && net.ipv4
                && net.permits(retry)
                && dir.is_some_and(lease_pending))
            .then_some(retry)
        });
        // Ambiguous or missing clients cannot confirm a profile change.
        if net.associated && self.previous.is_none() {
            self.previous = net.profile;
        }
        // The same client may span several associations.
        let candidate = action.map(|a| Candidate::Command(a, net.profile));
        let ready = action.filter(|_| candidate == self.pending);
        self.pending = if ready.is_some() { None } else { candidate };
        ready
    }

    fn restore(&mut self, net: &Network, dir: &Path, select: impl FnOnce(&Path) -> bool) {
        // A slow control socket or the panel holding wifi.lock must not
        // consume the retry budget. Count only probes of a running radio.
        if self.oem_attempts == 0 {
            return;
        }
        if net.vendor || net.associated {
            self.oem_attempts = 0;
        } else if net.up && net.supplicant && !dir.join("wifi.pending").try_exists().unwrap_or(true)
        {
            self.oem_attempts -= 1;
            if select(dir) {
                self.oem_attempts = 0;
            }
        }
    }

    fn applied(&mut self, net: &Network, dir: Option<&Path>, action: Action) {
        if let (Action::Supplicant, Some(dir)) = (action, dir) {
            // Profile numbers belong to the old process. Even a matching
            // number with a leftover IPv4 address needs a fresh lease.
            self.previous = None;
            self.reconnect = true;
            let _ = fs::remove_file(dir.join("clock.dhcp"));
            if net.dhcp || self.dhcp_address {
                let _ = fs::write(dir.join("wifi.dhcp"), "renew");
            } else {
                // In particular, never leave automatic time waiting for a
                // DHCP exchange on a statically configured interface.
                let _ = fs::remove_file(dir.join("wifi.dhcp"));
            }
            let marker = dir.join("wifi.attempted");
            if fs::read(&marker).is_ok_and(|v| v == b"local") {
                let _ = fs::remove_file(marker);
            }
            self.oem_attempts = 12;
        }
        if let Action::Release(pid) = action {
            self.released = Some(pid);
        }
        if matches!(action, Action::Lease | Action::Renew(_)) {
            self.previous = net.profile;
            self.reconnect = false;
            self.released = None;
            if let Some(dir) = dir {
                let _ = fs::remove_file(dir.join("wifi.dhcp"));
            }
        }
    }
}

const POLL: Duration = Duration::from_secs(5);
const BACKOFF: Duration = Duration::from_secs(20);
/// Polls without any vendor process before network commands resume.
const VENDOR_QUIET: u32 = 12;

/// Never fight the vendor stack, but outlive a short-lived vendor script.
/// Returns true while the maintenance loop must only observe.
fn vendor_hold(quiet: &mut u32, vendor: bool) -> bool {
    if vendor {
        *quiet = VENDOR_QUIET;
    } else {
        *quiet = quiet.saturating_sub(1);
    }
    vendor || *quiet > 0
}

#[derive(Default)]
struct Schedule {
    monitor: Monitor,
    pause: Option<(Action, Instant)>,
}

impl Schedule {
    fn attempted(&mut self, action: Action, now: Instant) {
        self.pause = match action {
            Action::Up | Action::Release(_) => None,
            _ => Some((action, now + BACKOFF + POLL)),
        };
    }

    fn poll(
        &mut self,
        net: &Network,
        dir: Option<&Path>,
        now: Instant,
        select: impl FnOnce(&Path) -> bool,
    ) -> Option<Action> {
        let waiting = self.pause.filter(|(_, until)| now < *until);
        if waiting.is_none() {
            if let Some(dir) = dir {
                self.monitor.restore(net, dir, select);
            }
        }
        // Keep invalidating old leases even while commands are throttled.
        // Once the radio is associated, DHCP is a new step, not a second
        // radio command. It still needs two matching observations.
        let next = self.monitor.observe(net, dir);
        if let Some((action, _)) = waiting {
            if !matches!(action, Action::Supplicant | Action::Reconnect)
                || !(net.up && net.supplicant && net.associated && !net.disconnected)
            {
                self.monitor.pending = None;
                return None;
            }
        }
        next
    }
}

pub(super) fn maintain(dir: Option<&Path>) {
    let mut schedule = Schedule::default();
    let mut allow_hook = true;
    let mut quiet = 0;
    let mut seen = String::new();
    loop {
        thread::sleep(POLL);
        let Ok(_guard) = dir.map(exclusive).transpose() else {
            schedule.monitor.pending = None;
            continue;
        };
        let net = Network::read(dir);
        if let Some(dir) = dir {
            publish(dir, net.as_ref().ok());
        }
        let Ok(net) = net else {
            schedule.monitor.pending = None;
            continue;
        };
        let state = format!(
            "wlan0 up={} supplicant={} associated={} ipv4={} profile={:?} vendor={}",
            net.up, net.supplicant, net.associated, net.ipv4, net.profile, net.vendor
        );
        if state != seen {
            air_journal::note!("{state}");
            seen = state;
        }
        if vendor_hold(&mut quiet, net.vendor) {
            if quiet == VENDOR_QUIET {
                air_journal::report!("wlan0 maintenance paused: vendor process running");
            }
            schedule.monitor.pending = None;
            continue;
        }
        if let Some(next) = schedule.poll(&net, dir, Instant::now(), restore_oem) {
            if let Some(dir) = dir {
                publish(dir, None);
            }
            match apply(next, dir, allow_hook) {
                Ok(()) => {
                    air_journal::note!("wlan0 {next:?}");
                    schedule.monitor.applied(&net, dir, next)
                }
                Err(e) => {
                    if next == Action::Lease {
                        // Retry only via the normal ownership/lease checks,
                        // with the original arguments for the rest of this boot.
                        allow_hook = false;
                    }
                    air_journal::report!("wlan0 {next:?}: {e}");
                }
            }
            schedule.attempted(next, Instant::now());
        }
    }
}

#[cfg(test)]
mod tests;
