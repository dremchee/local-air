//! Coordination with air-service. All files here live in the supervisor's private
//! per-boot directory. The credential store is the sole durable source of truth.
use super::*;
use device_paths::session::{read_wifi_report, WIFI_STATUS, WIFI_STATUS_MAX};
use std::io::Read;
mod reconnect;

#[derive(Clone)]
pub struct Station {
    pub(super) dir: PathBuf,
    pub(super) uid: u32,
}

impl Station {
    pub fn detect(dir: &Path, uid: u32) -> Option<Self> {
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
        // The supervisor holds the lock while it queries a busy supplicant.
        for _ in 0..200 {
            self.check(cancelled)?;
            match file.try_lock() {
                Ok(()) => {
                    // What the supervisor saw before may be about to change.
                    let _ = fs::remove_file(self.dir.join(WIFI_STATUS));
                    return Ok(file);
                }
                Err(std::fs::TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(50)),
                Err(_) => return Err(Failure::Unavailable),
            }
        }
        air_journal::note!("wifi.lock still held after 10 s");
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

    /// The supervisor's last look at the radio, in the format of STATUS.
    /// None in a session of an older supervisor, after a change and once stale.
    pub(super) fn status(&self) -> Option<String> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(self.dir.join(WIFI_STATUS))
            .ok()?;
        let m = file.metadata().ok()?;
        if !m.is_file() || m.uid() != self.uid || m.mode() & 0o7777 != 0o600 || m.nlink() != 1 {
            return None;
        }
        let mut text = String::new();
        file.take(WIFI_STATUS_MAX).read_to_string(&mut text).ok()?;
        let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
        let now = now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000;
        read_wifi_report(&text, now).map(str::to_owned)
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

    pub fn needs_resume(&self) -> bool {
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

    /// Run `clear`, which empties the store, while no one else can join or
    /// restore a network. The recovery worker disconnects after the web
    /// response. After an error `unfinished` tells whether a restart has to
    /// complete the reset, and then the intent stays.
    pub fn reset<E: From<io::Error>>(
        &self,
        clear: impl FnOnce() -> std::result::Result<(), E>,
        unfinished: impl FnOnce(&E) -> bool,
    ) -> std::result::Result<(), E> {
        let failed = |text| E::from(io::Error::other(text));
        let guard = self
            .file()
            .map_err(|_| failed("Wi-Fi session unavailable"))?;
        guard.try_lock().map_err(io::Error::from)?;
        self.check(&AtomicBool::new(false))
            .map_err(|_| failed("Wi-Fi stopping"))?;
        self.begin("reset")
            .map_err(|_| failed("Wi-Fi recovery pending"))?;
        clear().inspect_err(|e| {
            if !unfinished(e) && self.finish().is_err() {
                air_journal::report!("wireless reset not cancelled");
            }
        })
    }

    /// Run `recover` for a reset that a stopped panel left unfinished.
    pub fn recover_reset<E: From<io::Error>>(
        &self,
        recover: impl FnOnce() -> std::result::Result<(), E>,
    ) -> std::result::Result<(), E> {
        let _guard = self
            .lock(&AtomicBool::new(false))
            .map_err(|_| io::Error::other("Wi-Fi session unavailable"))?;
        // The volatile intent precedes publication and survives panel restarts.
        // Leave it for the radio worker after the disk state is consistent.
        if fs::read(self.pending())? != b"reset" {
            return Err(io::Error::other("conflicting Wi-Fi recovery").into());
        }
        recover()
    }

    // A crash may leave an enabled but uncommitted entry, even with the
    // same SSID as the previous network. Rebuild only our tagged entries.
    pub(super) fn recover(&self, ctrl: &Control, path: &Path) -> Result<()> {
        if !self.pending().try_exists().map_err(failure)? {
            return Ok(());
        }
        let intent = fs::read_to_string(self.pending()).map_err(failure)?;
        if intent == "reset" {
            // The marker can precede the disk commit if the panel was interrupted.
            if store::empty(path, self.uid)? {
                ctrl.ok("REMOVE_NETWORK all")?;
                self.clear_active()?;
                fs::write(self.attempted(), []).map_err(failure)?;
                self.receipt("renew")?;
            }
            return self.finish();
        }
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
            self.clear_active()?;
        }
        self.finish()
    }

    pub(super) fn interrupted(&self) -> Result<bool> {
        self.pending().try_exists().map_err(failure)
    }

    fn attempted(&self) -> PathBuf {
        self.dir.join("wifi.attempted")
    }

    /// Bring the session to a known state when a panel starts.
    pub(super) fn start(&self, cancelled: Arc<AtomicBool>) -> Result<()> {
        let legacy = Path::new(ROOT).join("wifi.json");
        if self.migrate(&legacy, Path::new(CONF), &cancelled).is_err() {
            air_journal::report!("wireless profiles not migrated");
        }
        self.resume(Path::new(CONF), cancelled)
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
                // A replaced display leaves the connection alone.
                let interrupted = self.interrupted()?;
                if !interrupted && self.attempted().try_exists().map_err(failure)? {
                    return Ok(());
                }
                // The supplicant loads saved networks from its configuration.
                // Without a session marker no entry of ours can be loaded.
                if !interrupted && !self.dir.join(ACTIVE).try_exists().map_err(failure)? {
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
                            match self.release(&ctrl) {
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

    fn clear_active(&self) -> Result<()> {
        let marker = self.dir.join(ACTIVE);
        if marker.try_exists().map_err(failure)? {
            fs::remove_file(marker).map_err(failure)?;
        }
        Ok(())
    }

    // An exec keeps the supplicant and our committed entry. A restarted
    // supplicant reloaded the configuration, which already holds it.
    fn release(&self, ctrl: &Control) -> Result<()> {
        if !ctrl.owned()?.is_empty() {
            return self.mark_local();
        }
        self.clear_active()?;
        fs::write(self.attempted(), []).map_err(failure)
    }

    pub(super) fn migrate(&self, legacy: &Path, path: &Path, cancelled: &AtomicBool) -> Result<()> {
        let _guard = self.lock(cancelled)?;
        if self.interrupted()? {
            return Err(Failure::Unavailable);
        }
        store::migrate(legacy, path, self.uid)
    }

    pub(super) fn forget(
        &self,
        ctrl: &Control,
        path: &Path,
        entries: &[Profile],
        ssid: &str,
    ) -> Result<()> {
        let current = connected(&ctrl.request("STATUS")?);
        let loaded: Vec<_> = ctrl
            .networks()?
            .into_iter()
            .filter(|(_, name, _)| name == ssid)
            .collect();
        if !loaded
            .iter()
            .any(|(id, _, tagged)| *tagged || Some(*id) == current)
        {
            save_if_active(path, entries, None, || ctrl.running())?;
            return ctrl.forget_loaded(ssid);
        }
        self.begin(&format!("forget {}", entries.len()))?;
        if let Err(e) = save_if_active(path, entries, None, || ctrl.running()) {
            self.finish()?;
            return Err(e);
        }
        // The panel retry selects none of the remaining entries after Forget.
        // The supplicant itself may join another enabled saved network.
        fs::write(self.attempted(), []).map_err(failure)?;
        self.receipt("renew")?;
        ctrl.forget_loaded(ssid)?;
        ctrl.ok("REASSOCIATE")?;
        self.finish()
    }
}

#[cfg(test)]
pub(super) mod tests;
