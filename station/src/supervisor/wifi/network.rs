//! Read wlan0 state and the processes that own it.
use super::*;
use device_paths::session;

#[derive(Default, Serialize)]
pub(super) struct Network {
    pub(super) up: bool,
    pub(super) supplicant: bool,
    pub(super) associated: bool,
    pub(super) ipv4: bool,
    pub(super) dhcp: bool,
    #[serde(skip)]
    pub(super) disconnected: bool,
    #[serde(skip)]
    pub(super) profile: Option<u32>,
    #[serde(skip)]
    pub(super) client: Option<u32>,
    #[serde(skip)]
    pub(super) hooked: bool,
    #[serde(skip)]
    pub(super) vendor: bool,
    /// The reply of wpa_supplicant to STATUS. Holds the network name.
    #[serde(skip)]
    pub(super) status: Option<String>,
}
// A short-lived process can exit between listing /proc and reading its files.
pub(super) fn process_gone(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound
        || e.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error())
}

pub(super) fn wlan(args: &[u8]) -> bool {
    let argv: Vec<_> = args.split(|&b| b == 0).collect();
    argv.contains(&b"-iwlan0".as_slice())
        || argv.contains(&b"--interface=wlan0".as_slice())
        || argv
            .windows(2)
            .any(|p| matches!(p[0], b"-i" | b"--interface") && p[1] == b"wlan0")
}
pub(super) fn usable_ipv4(addresses: &str) -> bool {
    addresses.lines().any(|line| {
        let mut fields = line.split_whitespace();
        fields.next() == Some("inet")
            && fields
                .next()
                .and_then(|cidr| cidr.split('/').next()?.parse::<std::net::Ipv4Addr>().ok())
                .is_some_and(|ip| !ip.is_unspecified() && !ip.is_loopback() && !ip.is_link_local())
    })
}
pub(super) fn output(program: &str, args: &[&str]) -> io::Result<String> {
    let result = Command::new(program).args(args).output()?;
    if !result.status.success() {
        return Err(io::Error::other("network command failed"));
    }
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}
impl Network {
    pub(super) fn parse(&mut self, text: &str) {
        for line in text.lines() {
            match line {
                "wpa_state=COMPLETED" => self.associated = true,
                "wpa_state=DISCONNECTED" | "wpa_state=INACTIVE" => self.disconnected = true,
                _ if line.starts_with("id=") => self.profile = line[3..].parse().ok(),
                _ => (),
            }
        }
    }
    pub(super) fn processes(dir: Option<&Path>) -> io::Result<Self> {
        Self::processes_at(Path::new("/proc"), dir)
    }

    pub(super) fn processes_at(proc: &Path, dir: Option<&Path>) -> io::Result<Self> {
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

    pub(super) fn permits(&self, action: Action) -> bool {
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

    pub(super) fn read(dir: Option<&Path>) -> io::Result<Self> {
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
                let status = output("/usr/sbin/wpa_cli", &["-i", "wlan0", "status"])?;
                net.parse(&status);
                net.status = Some(status);
            }
        }
        Ok(net)
    }
}

fn monotonic_ms() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000
}

/// Tell the panel what was seen. Call with `wifi.lock` held, so a report never
/// outlives a change of network. Without a report the panel looks by itself.
pub(super) fn publish(dir: &Path, net: Option<&Network>) {
    let written = net
        .filter(|net| !net.vendor)
        .and_then(|net| net.status.as_deref())
        .is_some_and(|status| {
            let next = dir.join("wifi.status.next");
            let _ = fs::remove_file(&next);
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&next)
                .and_then(|mut file| {
                    file.write_all(session::wifi_report(status, monotonic_ms()).as_bytes())
                })
                .and_then(|()| fs::rename(next, dir.join(session::WIFI_STATUS)))
                .is_ok()
        });
    if !written {
        let _ = fs::remove_file(dir.join(session::WIFI_STATUS));
    }
}

pub fn status() -> Result<(), Box<dyn std::error::Error>> {
    println!("{}", serde_json::to_string(&Network::read(None)?)?);
    Ok(())
}
