//! Bring wlan0 up and renew its DHCP lease through the private udhcpc hook.
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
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

pub(super) const CLIENT: &str = "/sbin/udhcpc";
pub(super) const DEFAULT_SCRIPT: &str = "/usr/share/udhcpc/default.script";
pub(super) const HOOK: &str = "wifi.udhcpc";

pub(super) fn uses_hook(args: &[u8], dir: &Path) -> bool {
    let script = dir.join(HOOK);
    let mut args = args.split(|&v| v == 0);
    args.any(|arg| arg == b"-s") && args.next() == Some(script.as_os_str().as_encoded_bytes())
}

// Only the hook can confirm that the OEM script has installed the new DNS.
// In particular, delivery of USR1 is not an acknowledgement.
pub(super) fn pending_lease(dir: &Path) {
    let _ = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .mode(0o600)
        .open(dir.join("clock.lease"));
}

pub(super) fn lease_pending(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join("clock.lease"))
        .is_ok_and(|m| m.is_file() && m.nlink() == 1 && m.mode() & 0o7777 == 0o600 && m.len() == 0)
}

// BusyBox may change directory when backgrounding. Only use the absolute
// script location for the receipt. Leave the OEM script's cwd, environment,
// arguments, umask and exit status intact. No network values enter shell code.
pub(super) const LEASE_SCRIPT: &str = r#"#!/bin/sh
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

pub(super) fn supports_hook(help: &str) -> bool {
    help.contains("-O OPT") && help.contains("-s PROG") && help.contains(DEFAULT_SCRIPT)
}

pub(super) fn publish_hook(dir: &Path, script: &str) -> io::Result<()> {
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

pub(super) fn prepare_hook(dir: &Path) -> io::Result<()> {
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

pub(super) fn lease_command(dir: Option<&Path>) -> Command {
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

pub(super) fn apply(action: Action, dir: Option<&Path>, allow_hook: bool) -> io::Result<()> {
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
