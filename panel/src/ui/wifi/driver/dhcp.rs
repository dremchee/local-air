//! Supplicant process checks, DHCP client control, lease and profile activation.
use super::*;

pub(super) fn running() -> Result<()> {
    if Path::new("panel.stop").exists() || Path::new("dev.stop").exists() {
        Err(Failure::Unavailable)
    } else {
        Ok(())
    }
}

pub(super) fn wlan(args: &[u8]) -> bool {
    let args: Vec<_> = args.split(|b| *b == 0).collect();
    args.contains(&b"-iwlan0".as_slice())
        || args
            .windows(2)
            .any(|p| matches!(p[0], b"-i" | b"--interface") && p[1] == b"wlan0")
}

pub(super) fn dhcp_client() -> Result<Option<u32>> {
    let mut found = None;
    for entry in fs::read_dir("/proc").map_err(failure)? {
        let entry = entry.map_err(failure)?;
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if pid <= 1
            || !fs::read_to_string(entry.path().join("comm")).is_ok_and(|s| s.trim() == "udhcpc")
        {
            continue;
        }
        if wlan(&fs::read(entry.path().join("cmdline")).map_err(failure)?)
            && found.replace(pid).is_some()
        {
            return Err(Failure::Unavailable);
        }
    }
    Ok(found)
}

pub(super) fn run(name: &str, args: &[&str], timeout: Duration) -> Result<()> {
    let mut process = Process::new(name)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failure)?;
    let start = Instant::now();
    loop {
        if let Some(status) = process.try_wait().map_err(failure)? {
            return if status.success() {
                Ok(())
            } else {
                Err(Failure::Connection)
            };
        }
        if start.elapsed() >= timeout || running().is_err() && name != "/bin/kill" {
            let _ = process.kill();
            let _ = process.wait();
            return Err(Failure::Timeout);
        }
        thread::sleep(Duration::from_millis(40));
    }
}

pub(super) fn signal(pid: u32, action: &str) -> Result<()> {
    if dhcp_client()? != Some(pid) {
        return Err(Failure::Unavailable);
    }
    run(
        "/bin/kill",
        &[action, &pid.to_string()],
        Duration::from_millis(500),
    )
}

pub(super) fn has_ip(status: &str) -> bool {
    field(status, "ip_address=")
        .and_then(|s| s.parse::<std::net::Ipv4Addr>().ok())
        .is_some_and(|ip| {
            (1..224).contains(&ip.octets()[0]) && !ip.is_loopback() && !ip.is_link_local()
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Dhcp {
    Release(u32),
    Renew(u32),
    Start,
}

// Only the appliance supervisor publishes this script, after checking support
// for option 42. A development panel or an older supervisor keeps the defaults.
pub(super) fn station_hook(station: &Station) -> Option<String> {
    let dir = std::env::current_dir().ok()?;
    let suffix = dir.to_str()?.strip_prefix("/tmp/air-station.")?;
    if suffix.len() != 6
        || !suffix.bytes().all(|c| c.is_ascii_alphanumeric())
        || std::env::var_os("LOCAL_AIR_SHUTDOWN_DIR").as_deref() != Some(dir.as_os_str())
        || station.dir.canonicalize().ok()? != dir
    {
        return None;
    }
    private_hook(&dir, 0)
}

pub(super) fn private_hook(dir: &Path, uid: u32) -> Option<String> {
    let parent = fs::symlink_metadata(dir).ok()?;
    let script = dir.join("wifi.udhcpc");
    let file = fs::symlink_metadata(&script).ok()?;
    if parent.is_dir()
        && parent.uid() == uid
        && parent.mode() & 0o7777 == 0o700
        && file.is_file()
        && file.uid() == uid
        && file.nlink() == 1
        && file.mode() & 0o7777 == 0o700
        && rustix::fs::access(&script, rustix::fs::Access::EXEC_OK).is_ok()
    {
        script.into_os_string().into_string().ok()
    } else {
        None
    }
}

pub(super) fn lease(ctrl: &Control, id: u32, station: Option<&Station>) -> Result<()> {
    lease_with(ctrl, id, dhcp_client()?, station, |action| match action {
        Dhcp::Release(pid) => signal(pid, "-USR2"),
        Dhcp::Renew(pid) => signal(pid, "-USR1"),
        Dhcp::Start => {
            let mut args = vec!["-i", "wlan0", "-R", "-b", "-t", "2", "-T", "2"];
            let hook = station.and_then(station_hook);
            if let Some(script) = &hook {
                args.extend(["-O", "42", "-s", script.as_str()]);
            }
            run("/sbin/udhcpc", &args, Duration::from_secs(6))
        }
    })
}

pub(super) fn lease_with(
    ctrl: &Control,
    id: u32,
    client: Option<u32>,
    station: Option<&Station>,
    mut act: impl FnMut(Dhcp) -> Result<()>,
) -> Result<()> {
    ctrl.running()?;
    let status = ctrl.request("STATUS")?;
    if connected(&status) != Some(id) {
        return Err(Failure::Connection);
    }
    if let Some(pid) = client {
        // Do not mistake an address still assigned by the previous AP for
        // a successful lease on the new association.
        if has_ip(&status) {
            act(Dhcp::Release(pid))?;
            let start = Instant::now();
            loop {
                ctrl.running()?;
                let state = ctrl.request("STATUS")?;
                if connected(&state) != Some(id) {
                    return Err(Failure::Connection);
                }
                if !has_ip(&state) {
                    break;
                }
                if start.elapsed() >= Duration::from_secs(3) {
                    return Err(Failure::Timeout);
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        ctrl.running()?;
        act(Dhcp::Renew(pid))?;
    } else {
        // An existing static address is not ours to replace.
        if has_ip(&status) {
            return Err(Failure::Unavailable);
        }
        ctrl.running()?;
        act(Dhcp::Start)?;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        ctrl.running()?;
        let status = ctrl.request("STATUS")?;
        if connected(&status) != Some(id) {
            return Err(Failure::Connection);
        }
        if has_ip(&status) && station.is_none_or(Station::lease_ready) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150));
    }
    Err(Failure::Timeout)
}

pub(super) fn reconnect(ctrl: &Control) -> Result<()> {
    ctrl.ok("REASSOCIATE")?;
    if let Some(pid) = dhcp_client()? {
        signal(pid, "-USR1")?;
    }
    Ok(())
}

pub(super) fn restore() -> Result<()> {
    let ctrl = Control::open()?;
    let owned = ctrl.owned()?;
    let current = connected(&ctrl.request("STATUS")?);
    let was_active = !owned.is_empty()
        && (current.is_none() || owned.iter().any(|(id, _)| Some(*id) == current));
    for (id, _) in owned {
        ctrl.remove(id)?;
    }
    if was_active {
        reconnect(&ctrl)?;
    }
    fs::remove_file(ACTIVE).map_err(failure)
}

pub(super) fn activate(
    ctrl: &mut Control,
    profile: &Profile,
    marker: &Path,
    persist: impl FnOnce() -> Result<()>,
) -> Result<()> {
    activate_with(
        ctrl,
        profile,
        marker,
        None,
        |ctrl, id| lease(ctrl, id, None),
        |_| persist(),
    )
}

pub(super) fn activate_with(
    ctrl: &mut Control,
    profile: &Profile,
    marker: &Path,
    station: Option<&Station>,
    acquire: impl FnOnce(&Control, u32) -> Result<()>,
    persist: impl FnOnce(&Control) -> Result<()>,
) -> Result<()> {
    let owned = ctrl.owned()?;
    let state = ctrl.request("STATUS")?;
    let previous = connected(&state);
    let old_marker = marker.exists();
    // Only the session's own marker permits changing existing runtime entries.
    if !old_marker && !owned.is_empty() {
        return Err(Failure::Unavailable);
    }
    ctrl.watch()?;
    ctrl.running()?;
    if let Some(s) = station {
        s.begin(if old_marker { "switch" } else { "first" })?;
    }
    if !old_marker {
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(marker)
            .map_err(failure)?;
    }
    let mut created = None;
    let mut switched = false;
    let mut renewing = false;
    let result = (|| {
        let id = ctrl
            .request("ADD_NETWORK")?
            .trim()
            .parse::<u32>()
            .map_err(|_| Failure::Connection)?;
        if let Err(e) = ctrl.ok(&format!("SET_NETWORK {id} id_str {TAG}")) {
            let _ = ctrl.ok(&format!("REMOVE_NETWORK {id}"));
            return Err(e);
        }
        created = Some(id);
        ctrl.configure(id, profile)?;
        ctrl.running()?;
        switched = true;
        ctrl.associate(id)?;
        renewing = true;
        if let Some(s) = station {
            s.receipt("renew")?;
            let _ = fs::remove_file(s.dir.join("clock.dhcp"));
        }
        acquire(ctrl, id)?;
        ctrl.running()?;
        persist(ctrl)
    })();
    if let Err(e) = result {
        if let Some(id) = created {
            ctrl.remove(id)?;
        }
        if renewing && station.is_none() {
            reconnect(ctrl)?;
        } else if renewing || (switched && previous.is_some()) {
            ctrl.ok("REASSOCIATE")?;
        }
        if !old_marker {
            let _ = fs::remove_file(marker);
        }
        if let Some(s) = station {
            s.finish()?;
        }
        return Err(e);
    }
    // The configuration keeps superseded networks. Never remove by SSID here.
    if let (Some(s), Some(id)) = (station, created) {
        // Post-commit errors must not report a rejected password or undo a
        // successful connection. Keep the pending marker for reconciliation.
        if s.mark_local().is_err()
            || s.receipt(&id.to_string()).is_err()
            || owned.iter().any(|(old, _)| ctrl.remove(*old).is_err())
            || s.finish().is_err()
        {
            air_journal::report!("wireless cleanup pending");
        }
    } else {
        for (old, _) in owned {
            ctrl.remove(old)?;
        }
    }
    Ok(())
}

pub(super) fn resume(
    path: &Path,
    uid: u32,
    open: impl FnOnce() -> Result<Control>,
    cancelled: Arc<AtomicBool>,
) -> Result<()> {
    let profiles = profiles(path, uid)?;
    let Some(profile) = profiles.last() else {
        return Ok(());
    };
    let mut ctrl = open()?;
    ctrl.cancelled = cancelled;
    ctrl.running()?;
    let status = ctrl.request("STATUS")?;
    if connected(&status).is_some() {
        return Ok(());
    }
    if Path::new(ACTIVE).exists() && ctrl.owned()?.iter().any(|(_, ssid)| ssid == &profile.ssid) {
        // exec preserves the running supplicant. Leave retries to that daemon.
        return Ok(());
    }
    activate(&mut ctrl, profile, Path::new(ACTIVE), || Ok(()))
}
