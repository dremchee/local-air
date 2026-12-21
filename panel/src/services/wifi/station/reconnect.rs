//! An explicit retry leaves profile selection and DHCP to the existing daemons.
use super::*;

impl WifiDriver {
    pub(in crate::services::wifi) fn reconnect_saved(&self) -> bool {
        let Some(station) = self.station.clone() else {
            return false;
        };
        self.spawn(move |cancelled| {
            let result = Control::open().and_then(|mut ctrl| {
                ctrl.cancelled = cancelled;
                station.reconnect(&ctrl, Path::new(CONF), Duration::from_secs(16))
            });
            Some(result.unwrap_or_else(Event::Error))
        })
    }
}

impl Station {
    pub(super) fn reconnect(
        &self,
        ctrl: &Control,
        path: &Path,
        timeout: Duration,
    ) -> Result<Event> {
        let deadline = Instant::now() + timeout;
        let check = || {
            self.check(&ctrl.cancelled)?;
            if self.interrupted()? || !self.attempted().try_exists().map_err(failure)? {
                return Err(Failure::Unavailable);
            }
            if Instant::now() >= deadline {
                return Err(Failure::Timeout);
            }
            Ok(())
        };

        // Only the initial decision needs the supervisor lock. In particular
        // never hold it while waiting for an address or a new association.
        let guard = self.lock(&ctrl.cancelled)?;
        check()?;
        let mut status = ctrl.request("STATUS")?;
        check()?;
        if offline(&status) {
            self.check_configured(ctrl, path, check)?;
            check()?;
            // Association may already have started while inspecting the list.
            status = ctrl.request("STATUS")?;
            check()?;
            if offline(&status) {
                ctrl.ok("RECONNECT")?;
            }
        }
        drop(guard);
        loop {
            check()?;
            match field(&status, "wpa_state=") {
                Some("COMPLETED") if has_ip(&status) && self.lease_ready() => {
                    return Ok(Event::Connected)
                }
                Some(
                    "COMPLETED" | "ASSOCIATING" | "ASSOCIATED" | "AUTHENTICATING"
                    | "4WAY_HANDSHAKE" | "GROUP_HANDSHAKE" | "SCANNING" | "DISCONNECTED"
                    | "INACTIVE",
                ) => (),
                _ => return Err(Failure::Unavailable),
            }
            thread::sleep(
                Duration::from_millis(250).min(deadline.saturating_duration_since(Instant::now())),
            );
            check()?;
            status = ctrl.request("STATUS")?;
        }
    }

    fn check_configured(
        &self,
        ctrl: &Control,
        path: &Path,
        check: impl Fn() -> Result<()>,
    ) -> Result<()> {
        let saved = profiles(path, self.uid)?;
        let active = self.dir.join(ACTIVE).try_exists().map_err(failure)?;
        let receipt = fs::read(self.attempted()).map_err(failure)?;
        let preferred = match (receipt.as_slice(), active, saved.last()) {
            (b"local", true, Some(p)) => Some(&p.ssid),
            (b"", false, _) => None, // Loaded configuration, no local trials.
            _ => return Err(Failure::Unavailable), // Includes Forget.
        };
        let list = ctrl.request("LIST_NETWORKS")?;
        if !list.starts_with("network id") {
            return Err(Failure::Unavailable);
        }
        let mut ready = false;
        let mut owned = false;
        for row in list.lines().skip(1) {
            let mut fields = row.split('\t');
            let id = fields
                .next()
                .and_then(|v| v.parse::<u32>().ok())
                .ok_or(Failure::Unavailable)?;
            let name = fields.next().and_then(decode_ssid);
            let flags = fields.nth(1).ok_or(Failure::Unavailable)?;
            check()?;
            let tagged = ctrl.request(&format!("GET_NETWORK {id} id_str"))?.trim() == TAG;
            if tagged && (preferred.is_none() || preferred != name.as_ref() || owned) {
                return Err(Failure::Unavailable);
            }
            owned |= tagged;
            if flags.contains("[DISABLED]") {
                continue;
            }
            check()?;
            let saved = name
                .as_ref()
                .is_some_and(|name| saved.iter().any(|p| &p.ssid == name));
            // A loaded copy of the local selection can hold an older key.
            let stale = !tagged && preferred.is_some() && preferred == name.as_ref();
            match ctrl.request(&format!("GET_NETWORK {id} disabled"))?.trim() {
                // RECONNECT is global. Every network it could select must
                // be a saved one, and the state of each must be clear.
                "0" if saved && !stale => ready |= tagged == preferred.is_some(),
                "1" | "2" => (),
                _ => return Err(Failure::Unavailable),
            }
        }
        ready.then_some(()).ok_or(Failure::Unavailable)
    }
}

fn offline(status: &str) -> bool {
    matches!(
        field(status, "wpa_state="),
        Some("DISCONNECTED" | "INACTIVE")
    )
}
