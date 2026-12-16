//! Coordination with local-air. All files here live in the supervisor's private
//! per-boot directory. The credential store is the sole durable source of truth.
use super::*;
mod reconnect;

#[derive(Clone)]
pub(super) struct Station {
    pub(super) dir: PathBuf,
    uid: u32,
}

impl Station {
    pub(super) fn detect(dir: &Path, uid: u32) -> Option<Self> {
        let session = Self {
            dir: dir.into(),
            uid,
        };
        session.file().ok()?;
        Some(session)
    }

    fn file(&self) -> Result<File> {
        let path = self.dir.join("wifi.lock");
        let m = fs::symlink_metadata(&path).map_err(failure)?;
        if !m.is_file() || m.uid() != self.uid || m.mode() & 0o7777 != 0o600 || m.nlink() != 1 {
            return Err(Failure::Unavailable);
        }
        let file = File::open(path).map_err(failure)?;
        let opened = file.metadata().map_err(failure)?;
        if (opened.dev(), opened.ino()) != (m.dev(), m.ino()) {
            return Err(Failure::Unavailable);
        }
        Ok(file)
    }

    pub(super) fn lock(&self, cancelled: &AtomicBool) -> Result<File> {
        let file = self.file()?;
        for _ in 0..40 {
            self.check(cancelled)?;
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(std::fs::TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(50)),
                Err(_) => return Err(Failure::Unavailable),
            }
        }
        Err(Failure::Timeout)
    }

    fn check(&self, cancelled: &AtomicBool) -> Result<()> {
        if cancelled.load(Ordering::Acquire)
            || [
                "panel.stop",
                "station.stop",
                "return.request",
                "shutdown.request",
            ]
            .iter()
            .any(|name| self.dir.join(name).try_exists().unwrap_or(true))
        {
            return Err(Failure::Unavailable);
        }
        Ok(())
    }

    // The station's DHCP hook leaves this marker empty during deconfig,
    // a network change, or a failed configuration script. The old address
    // can still be present in STATUS. Static and legacy sessions have no marker.
    pub(super) fn lease_ready(&self) -> bool {
        match fs::symlink_metadata(self.dir.join("clock.lease")) {
            Err(e) => e.kind() == io::ErrorKind::NotFound,
            Ok(m) => {
                m.is_file()
                    && m.nlink() == 1
                    && m.mode() & 0o7777 == 0o600
                    && m.uid() == self.uid
                    && m.len() > 0
            }
        }
    }

    fn pending(&self) -> PathBuf {
        self.dir.join("wifi.pending")
    }

    pub(super) fn begin(&self, intent: &str) -> Result<()> {
        use std::io::Write;
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(self.pending())
            .and_then(|mut file| file.write_all(intent.as_bytes()))
            .map_err(failure)
    }

    // Only the active, committed local profile may be re-enabled after
    // wpa_supplicant loses its in-memory networks. A failed trial must
    // leave the previous receipt (or an outstanding restore) untouched.
    pub(super) fn mark_local(&self) -> Result<()> {
        fs::write(self.attempted(), b"local").map_err(failure)
    }

    pub(super) fn needs_resume(&self) -> bool {
        self.interrupted().unwrap_or(false) || self.attempted().try_exists().is_ok_and(|done| !done)
    }

    pub(super) fn finish(&self) -> Result<()> {
        fs::remove_file(self.pending()).map_err(failure)
    }

    pub(super) fn receipt(&self, text: &str) -> Result<()> {
        let temp = self.dir.join("wifi.dhcp.next");
        fs::write(&temp, text).map_err(failure)?;
        fs::rename(temp, self.dir.join("wifi.dhcp")).map_err(failure)
    }

    // A crash may leave an enabled but uncommitted entry, even with the
    // same SSID as the previous network. Rebuild only our tagged entries.
    pub(super) fn recover(&self, ctrl: &Control, path: &Path) -> Result<()> {
        if !self.pending().try_exists().map_err(failure)? {
            return Ok(());
        }
        let intent = fs::read_to_string(self.pending()).map_err(failure)?;
        // Forget deletes exactly one entry by atomic rename. Under wifi.lock
        // the size distinguishes a committed deletion from an interrupted
        // write, without putting a network name or key into the journal.
        let forgotten = if let Some(count) = intent.strip_prefix("forget ") {
            let count = count.parse::<usize>().map_err(|_| Failure::Unavailable)?;
            profiles(path, self.uid)?.len() == count
        } else {
            false
        };
        if forgotten {
            fs::write(self.attempted(), []).map_err(failure)?;
        } else if self.attempted().try_exists().map_err(failure)? {
            fs::remove_file(self.attempted()).map_err(failure)?;
        }
        self.receipt("renew")?;
        for (id, _) in ctrl.owned()? {
            ctrl.remove(id)?;
        }
        ctrl.ok("REASSOCIATE")?;
        if intent == "first" && profiles(path, self.uid)?.is_empty() {
            // The first trial did not commit. Leave OEM recovery eligible.
            let marker = self.dir.join(ACTIVE);
            if marker.try_exists().map_err(failure)? {
                fs::remove_file(marker).map_err(failure)?;
            }
        }
        self.finish()
    }

    pub(super) fn interrupted(&self) -> Result<bool> {
        self.pending().try_exists().map_err(failure)
    }

    fn attempted(&self) -> PathBuf {
        self.dir.join("wifi.attempted")
    }

    pub(super) fn resume(&self, path: &Path, cancelled: Arc<AtomicBool>) -> Result<()> {
        self.resume_with(path, cancelled, Duration::from_secs(60), Control::open)
    }

    fn resume_with(
        &self,
        path: &Path,
        cancelled: Arc<AtomicBool>,
        timeout: Duration,
        mut open: impl FnMut() -> Result<Control>,
    ) -> Result<()> {
        let start = Instant::now();
        let mut last_error = Failure::Timeout;
        while start.elapsed() < timeout {
            {
                let _guard = match self.lock(&cancelled) {
                    Err(Failure::Timeout) => continue,
                    result => result?,
                };
                // A replaced display leaves the connection alone. Read the
                // preferred profile while holding the same lock as its writers.
                let interrupted = self.interrupted()?;
                if !interrupted && self.attempted().try_exists().map_err(failure)? {
                    return Ok(());
                }
                let entries = profiles(path, self.uid);
                if !interrupted
                    && entries
                        .as_ref()
                        .map_err(|_| Failure::Unavailable)?
                        .is_empty()
                {
                    return fs::write(self.attempted(), []).map_err(failure);
                }
                if let Ok(mut ctrl) = open() {
                    ctrl.cancelled = cancelled.clone();
                    if ctrl.request("PING").is_ok_and(|v| v.trim() == "PONG") {
                        self.check(&cancelled)?;
                        if !interrupted || self.recover(&ctrl, path).is_ok() {
                            if interrupted && self.attempted().try_exists().map_err(failure)? {
                                return Ok(());
                            }
                            match self.restore_profile(&ctrl, entries?.last()) {
                                Ok(()) => return Ok(()),
                                Err(e) => last_error = e,
                            }
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(250));
        }
        Err(last_error)
    }

    fn restore_profile(&self, ctrl: &Control, profile: Option<&Profile>) -> Result<()> {
        let Some(profile) = profile else {
            return fs::write(self.attempted(), []).map_err(failure);
        };
        let marker = self.dir.join(ACTIVE);
        let owned = ctrl.owned()?;
        let mut enabled = None;
        if marker.try_exists().map_err(failure)? {
            for (id, ssid) in &owned {
                if ssid == &profile.ssid
                    && ctrl.request(&format!("GET_NETWORK {id} disabled"))?.trim() == "0"
                {
                    enabled = Some(*id);
                    break;
                }
            }
        } else {
            if !owned.is_empty() {
                return Err(Failure::Unavailable);
            }
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(marker)
                .map_err(failure)?;
        }

        // The saved profile already passed a connection test. Enable it even
        // when its AP is offline and let the supervisor obtain a fresh lease.
        // There is no uncommitted profile to protect with wifi.pending.
        let active = match enabled {
            Some(id) => id,
            None => self.enable_saved(ctrl, profile)?,
        };
        for (old, _) in owned {
            if old != active {
                ctrl.remove(old)?;
            }
        }
        self.mark_local()
    }

    fn enable_saved(&self, ctrl: &Control, profile: &Profile) -> Result<u32> {
        self.check(&ctrl.cancelled)?;
        let id = ctrl
            .request("ADD_NETWORK")?
            .trim()
            .parse::<u32>()
            .map_err(|_| Failure::Connection)?;
        let result = (|| {
            ctrl.ok(&format!("SET_NETWORK {id} id_str {TAG}"))?;
            ctrl.configure(id, profile)?;
            self.check(&ctrl.cancelled)?;
            self.receipt("renew")?;
            ctrl.ok(&format!("ENABLE_NETWORK {id}"))?;
            ctrl.ok("REASSOCIATE")
        })();
        if let Err(e) = result {
            // A lost reply can also mean the supplicant restarted. Verify
            // ownership before removing an id from a new connection.
            let _ = ctrl.remove(id);
            return Err(e);
        }
        Ok(id)
    }

    pub(super) fn forget(
        &self,
        ctrl: &Control,
        path: &Path,
        entries: &[Profile],
        ssid: &str,
    ) -> Result<()> {
        let owned = ctrl.owned()?;
        if !owned.iter().any(|(_, name)| name == ssid) {
            return save_if_active(path, entries, || ctrl.running());
        }
        self.begin(&format!("forget {}", entries.len()))?;
        if let Err(e) = save_if_active(path, entries, || ctrl.running()) {
            self.finish()?;
            return Err(e);
        }
        // Do not select any of the remaining entries after Forget.
        fs::write(self.attempted(), []).map_err(failure)?;
        self.receipt("renew")?;
        for (id, name) in owned {
            if name == ssid {
                ctrl.remove(id)?;
            }
        }
        ctrl.ok("REASSOCIATE")?;
        self.finish()
    }
}

#[cfg(test)]
mod tests;
