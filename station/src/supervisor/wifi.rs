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

#[derive(Default, Serialize)]
struct Network {
    up: bool,
    supplicant: bool,
    associated: bool,
    ipv4: bool,
    dhcp: bool,
    #[serde(skip)]
    disconnected: bool,
    #[serde(skip)]
    profile: Option<u32>,
    #[serde(skip)]
    client: Option<u32>,
    #[serde(skip)]
    hooked: bool,
    #[serde(skip)]
    vendor: bool,
}
// A short-lived process can exit between listing /proc and reading its files.
fn process_gone(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound
        || e.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error())
}

fn wlan(args: &[u8]) -> bool {
    let argv: Vec<_> = args.split(|&b| b == 0).collect();
    argv.contains(&b"-iwlan0".as_slice())
        || argv.contains(&b"--interface=wlan0".as_slice())
        || argv
            .windows(2)
            .any(|p| matches!(p[0], b"-i" | b"--interface") && p[1] == b"wlan0")
}
fn usable_ipv4(addresses: &str) -> bool {
    addresses.lines().any(|line| {
        let mut fields = line.split_whitespace();
        fields.next() == Some("inet")
            && fields
                .next()
                .and_then(|cidr| cidr.split('/').next()?.parse::<std::net::Ipv4Addr>().ok())
                .is_some_and(|ip| !ip.is_unspecified() && !ip.is_loopback() && !ip.is_link_local())
    })
}
fn output(program: &str, args: &[&str]) -> io::Result<String> {
    let result = Command::new(program).args(args).output()?;
    if !result.status.success() {
        return Err(io::Error::other("network command failed"));
    }
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}
impl Network {
    fn parse(&mut self, text: &str) {
        for line in text.lines() {
            match line {
                "wpa_state=COMPLETED" => self.associated = true,
                "wpa_state=DISCONNECTED" | "wpa_state=INACTIVE" => self.disconnected = true,
                _ if line.starts_with("id=") => self.profile = line[3..].parse().ok(),
                _ => (),
            }
        }
    }
    fn processes(dir: Option<&Path>) -> io::Result<Self> {
        Self::processes_at(Path::new("/proc"), dir)
    }

    fn processes_at(proc: &Path, dir: Option<&Path>) -> io::Result<Self> {
        let mut net = Self::default();
        let station = dir.is_some();
        for entry in fs::read_dir(proc)? {
            let e = entry?;
            let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            let name = match fs::read_to_string(e.path().join("comm")) {
                Err(e) if process_gone(&e) => continue,
                v => v?,
            };
            match name.trim() {
                name if vendor_process(name.as_bytes(), station) => net.vendor = true,
                "wpa_supplicant" => net.supplicant = true,
                name @ ("sh" | "ash" | "busybox" | "udhcpc") => {
                    // pidof only sees the interpreter for scripts started via /bin/sh.
                    let args = match fs::read(e.path().join("cmdline")) {
                        Err(e) if process_gone(&e) => continue,
                        v => v?,
                    };
                    if name != "udhcpc" {
                        net.vendor |= vendor_command(&args, station);
                        continue;
                    }
                    if !wlan(&args) {
                        continue;
                    }
                    net.hooked = !net.dhcp && dir.is_some_and(|dir| uses_hook(&args, dir));
                    net.client = if net.dhcp { None } else { Some(pid) };
                    net.dhcp = true;
                }
                _ => (),
            }
        }
        Ok(net)
    }

    fn permits(&self, action: Action) -> bool {
        !self.vendor
            && match action {
                Action::Up => true,
                Action::Supplicant => !self.supplicant,
                Action::Reconnect => self.supplicant,
                Action::Lease => self.supplicant && !self.dhcp,
                Action::Release(pid) | Action::Renew(pid) | Action::RetryRenew(pid) => {
                    self.supplicant
                        && pid > 1
                        && self.client == Some(pid)
                        && (!matches!(action, Action::RetryRenew(_)) || self.hooked)
                }
            }
    }

    fn read(dir: Option<&Path>) -> io::Result<Self> {
        let flags = fs::read_to_string("/sys/class/net/wlan0/flags")?;
        let mut net = Self::processes(dir)?;
        net.up = u32::from_str_radix(flags.trim().trim_start_matches("0x"), 16)
            .map_err(io::Error::other)?
            & 1
            != 0;
        if net.up {
            net.ipv4 = usable_ipv4(&output(
                "/sbin/ip",
                &["-4", "addr", "show", "dev", "wlan0"],
            )?);
            if net.supplicant {
                net.parse(&output("/usr/sbin/wpa_cli", &["-i", "wlan0", "status"])?);
            }
        }
        Ok(net)
    }
}

pub fn status() -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", serde_json::to_string(&Network::read(None)?)?);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Up,
    Supplicant,
    Reconnect,
    Lease,
    Release(u32),
    Renew(u32),
    // A previous renewal never committed the network configuration. Do
    // not invalidate an acknowledgement that arrives while rechecking it.
    RetryRenew(u32),
}

const CLIENT: &str = "/sbin/udhcpc";
const DEFAULT_SCRIPT: &str = "/usr/share/udhcpc/default.script";
const HOOK: &str = "wifi.udhcpc";

fn uses_hook(args: &[u8], dir: &Path) -> bool {
    let script = dir.join(HOOK);
    let mut args = args.split(|&v| v == 0);
    args.any(|arg| arg == b"-s") && args.next() == Some(script.as_os_str().as_encoded_bytes())
}

// Only the hook can confirm that the OEM script has installed the new DNS.
// In particular, delivery of USR1 is not an acknowledgement.
fn pending_lease(dir: &Path) {
    let _ = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .mode(0o600)
        .open(dir.join("clock.lease"));
}

fn lease_pending(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join("clock.lease"))
        .is_ok_and(|m| m.is_file() && m.nlink() == 1 && m.mode() & 0o7777 == 0o600 && m.len() == 0)
}

// BusyBox may change directory when backgrounding. Only use the absolute
// script location for the receipt. Leave the OEM script's cwd, environment,
// arguments, umask and exit status intact. No network values enter shell code.
const LEASE_SCRIPT: &str = r#"#!/bin/sh
previous=$(
    cd "${0%/*}" || exit
    umask 077
    if [ "$1" = renew ] && [ -s clock.lease ]; then
        cat clock.lease
    fi
    : >clock.lease
) 2>/dev/null
/usr/share/udhcpc/default.script "$@"
result=$?
(
    cd "${0%/*}" || exit
    rm -f clock.dhcp || exit
    [ ! -e return.request ] || exit
    [ "$result" = 0 ] && [ "$interface" = wlan0 ] || exit
    case "$1" in bound|renew) ;; *) exit ;; esac
    record=$(awk '
        function private_ip(addr, j) {
            if (split(addr, octet, /[.]/) != 4) return 0
            for (j=1; j<=4; j++)
                if (octet[j] !~ /^(0|[1-9][0-9]?[0-9]?)$/ || octet[j]+0 > 255) return 0
            return addr ~ /^(10|192[.]168|172[.](1[6-9]|2[0-9]|3[01]))[.]/
        }
        BEGIN {
            ip = ENVIRON["ip"]
            if (!private_ip(ip)) exit
            n = split(ENVIRON["ntpsrv"], servers, " ")
            for (i=1; i<=n; i++) {
                server = servers[i]
                if (server != ip && private_ip(server) && !seen[server]++) {
                    record = record " " server
                    if (++count == 15) break
                }
            }
            if (count) print ip record
        }
    ' </dev/null) || exit
    umask 077
    if [ -n "$record" ]; then
        tmp=$(mktemp ./clock.dhcp.XXXXXX) || exit
        printf '%s\n' "$record" >"$tmp" && mv -f "$tmp" clock.dhcp || {
            rm -f "$tmp"
            exit
        }
    fi
    tmp=$(mktemp ./clock.lease.XXXXXX) || exit
    generation=${tmp##*.}
    # Preserve continuity only for an ordinary, unchanged renewal.
    if sum=$(printf '%s\n' "$ip" "$subnet" "$router" "$dns" "$ntpsrv" | cksum); then
        sum=${sum%% *}
        case "$previous" in
            *."$sum") generation=$previous ;;
            *) generation=$generation.$sum ;;
        esac
    fi
    printf '%s\n' "$generation" >"$tmp" && mv -f "$tmp" clock.lease || rm -f "$tmp"
) 2>/dev/null
exit "$result"
"#;

fn supports_hook(help: &str) -> bool {
    help.contains("-O OPT") && help.contains("-s PROG") && help.contains(DEFAULT_SCRIPT)
}

fn publish_hook(dir: &Path, script: &str) -> io::Result<()> {
    let tmp = dir.join("wifi.udhcpc.next");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&tmp)?
        .write_all(script.as_bytes())?;
    // On a noexec tmpfs, keep udhcpc's default script.
    rustix::fs::access(&tmp, rustix::fs::Access::EXEC_OK)?;
    fs::rename(tmp, dir.join(HOOK))
}

fn prepare_hook(dir: &Path) -> io::Result<()> {
    // appliance::run and Session already validated the fresh root-owned
    // 0700 /tmp/air-station.XXXXXX directory and launcher.
    if std::env::current_dir()? != dir || !Path::new(DEFAULT_SCRIPT).is_file() {
        return Ok(());
    }
    rustix::fs::access(DEFAULT_SCRIPT, rustix::fs::Access::EXEC_OK)?;
    // BusyBox can write usage to stderr and exit nonzero.
    let help = Command::new(CLIENT).arg("--help").output()?;
    if [help.stdout, help.stderr]
        .iter()
        .any(|out| supports_hook(&String::from_utf8_lossy(out)))
    {
        publish_hook(dir, LEASE_SCRIPT)?;
    }
    Ok(())
}

fn lease_command(dir: Option<&Path>) -> Command {
    let mut cmd = Command::new(CLIENT);
    cmd.args([
        "-i",
        "wlan0",
        "-x",
        "hostname:Qingping-Air-Monitor",
        "-R",
        "-b",
    ]);
    if let Some(script) = dir.map(|dir| dir.join(HOOK)) {
        if fs::symlink_metadata(&script).is_ok_and(|m| {
            m.is_file() && m.uid() == 0 && m.nlink() == 1 && m.mode() & 0o7777 == 0o700
        }) {
            cmd.args(["-O", "42", "-s"]).arg(script);
        }
    }
    cmd
}

fn apply(action: Action, dir: Option<&Path>, allow_hook: bool) -> io::Result<()> {
    // ip and wpa_cli can take time. Recheck ownership and uniqueness after
    // both queries, including before starting a new DHCP client.
    let net = Network::processes(dir)?;
    if !net.permits(action) {
        return Err(io::Error::other("wlan0 ownership changed"));
    }
    let mut cmd = match action {
        Action::Up => {
            let mut cmd = Command::new("/sbin/ip");
            cmd.args(["link", "set", "wlan0", "up"]);
            cmd
        }
        Action::Supplicant => {
            if !Path::new("/data/etc/wifi/wpa_supplicant.conf").is_file() {
                return Err(io::ErrorKind::NotFound.into());
            }
            let mut cmd = Command::new("/usr/sbin/wpa_supplicant");
            cmd.args([
                "-B",
                "-Dnl80211",
                "-iwlan0",
                "-c/data/etc/wifi/wpa_supplicant.conf",
            ]);
            cmd
        }
        Action::Reconnect => {
            let mut cmd = Command::new("/usr/sbin/wpa_cli");
            cmd.args(["-i", "wlan0", "reconnect"]);
            cmd
        }
        Action::Lease => lease_command(dir.filter(|_| allow_hook)),
        Action::Release(pid) | Action::Renew(pid) | Action::RetryRenew(pid) => {
            let dir = Path::new("/proc").join(pid.to_string());
            if pid <= 1
                || fs::read_to_string(dir.join("comm"))?.trim() != "udhcpc"
                || !wlan(&fs::read(dir.join("cmdline"))?)
            {
                return Err(io::Error::other("DHCP client changed"));
            }
            let mut cmd = Command::new("/bin/kill");
            cmd.arg(if matches!(action, Action::Release(_)) {
                "-USR2"
            } else {
                "-USR1"
            })
            .arg(pid.to_string());
            cmd
        }
    };
    if let Some(dir) = dir {
        match action {
            Action::Lease if cmd.get_args().any(|arg| arg == "-s") => pending_lease(dir),
            Action::Release(_) | Action::Renew(_) if net.hooked => pending_lease(dir),
            Action::RetryRenew(_) if !lease_pending(dir) => return Ok(()),
            _ => (),
        }
    }
    if !cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success()
    {
        return Err(io::Error::other("wlan0 action failed"));
    }
    Ok(())
}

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
    loop {
        thread::sleep(POLL);
        let Ok(_guard) = dir.map(exclusive).transpose() else {
            schedule.monitor.pending = None;
            continue;
        };
        let Ok(net) = Network::read(dir) else {
            schedule.monitor.pending = None;
            continue;
        };
        if vendor_hold(&mut quiet, net.vendor) {
            if quiet == VENDOR_QUIET {
                eprintln!("wlan0 maintenance paused: vendor process running");
            }
            schedule.monitor.pending = None;
            continue;
        }
        if let Some(next) = schedule.poll(&net, dir, Instant::now(), restore_oem) {
            match apply(next, dir, allow_hook) {
                Ok(()) => schedule.monitor.applied(&net, dir, next),
                Err(e) => {
                    if next == Action::Lease {
                        // Retry only via the normal ownership/lease checks,
                        // with the original arguments for the rest of this boot.
                        allow_hook = false;
                    }
                    eprintln!("wlan0 {next:?}: {e}");
                }
            }
            schedule.attempted(next, Instant::now());
        }
    }
}

#[cfg(test)]
mod tests;
