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
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    mod retry;

    const RESUME_WAIT: Duration = Duration::from_secs(2);

    fn fixture(name: &str, run: impl FnOnce(&Station)) {
        let dir = PathBuf::from(format!(
            "/tmp/air-station-test-{}-{name}",
            std::process::id()
        ));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let uid = fs::metadata(&dir).unwrap().uid();
        assert!(Station::detect(&dir, uid).is_none());
        let lock = dir.join("wifi.lock");
        fs::write(&lock, []).unwrap();
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        run(&Station::detect(&dir, uid).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Temporary siblings of `path` written by `crate::app::profile::temporary`.
    fn staged(path: &Path) -> Vec<PathBuf> {
        let prefix = format!("{}.tmp-", path.file_stem().unwrap().to_str().unwrap());
        fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with(&prefix)
            })
            .collect()
    }

    fn profile() -> Profile {
        Profile::new("test".into(), String::new(), Security::Open, false)
            .ok()
            .unwrap()
    }

    #[test]
    fn only_a_private_session_can_change_networks() {
        fixture("guard", |s| {
            let cancelled = AtomicBool::new(false);
            let held = s.lock(&cancelled).ok().unwrap();
            assert!(s.file().ok().unwrap().try_lock().is_err());
            drop(held);
            assert!(s.lock(&cancelled).is_ok());
            fs::write(s.dir.join("panel.stop"), []).unwrap();
            assert!(s.lock(&cancelled).is_err());
            fs::set_permissions(s.dir.join("wifi.lock"), fs::Permissions::from_mode(0o644))
                .unwrap();
            assert!(Station::detect(&s.dir, s.uid).is_none());
        });
    }

    // One untagged network, an optional app profile with the same SSID,
    // and one newly added candidate. Reject all unexpected commands.
    fn radio(
        s: &Station,
        old: Option<&'static str>,
        use_radio: impl FnOnce(&mut Control),
    ) -> Vec<String> {
        radio_with(s, old, || Some("192.0.2.1"), None, use_radio)
    }

    fn radio_with(
        s: &Station,
        mut old: Option<&'static str>,
        address: impl Fn() -> Option<&'static str> + Send + 'static,
        mut reject_once: Option<&'static str>,
        use_radio: impl FnOnce(&mut Control),
    ) -> Vec<String> {
        let path = s.dir.join("wpa");
        let socket = UnixDatagram::bind(&path).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let worker = thread::spawn(move || {
            let mut trace = Vec::new();
            let mut current = if old.is_some() { 2 } else { 1 };
            loop {
                let mut buf = [0; 512];
                let (len, peer) = socket.recv_from(&mut buf).unwrap();
                let cmd = std::str::from_utf8(&buf[..len]).unwrap();
                let answer = match cmd {
                    "end" => return trace,
                    "DETACH" => continue,
                    cmd if Some(cmd) == reject_once => {
                        reject_once = None;
                        "FAIL\n".into()
                    }
                    "PING" => "PONG\n".into(),
                    "LIST_NETWORKS" => format!(
                        "network id / ssid / bssid / flags\n1\ttest\tany\t\n{}",
                        old.map(|name| format!("2\t{name}\tany\t\n"))
                            .unwrap_or_default()
                    ),
                    "GET_NETWORK 1 id_str" => "FAIL".into(),
                    "GET_NETWORK 2 id_str" | "GET_NETWORK 3 id_str" => TAG.into(),
                    "GET_NETWORK 2 disabled" => "0".into(),
                    "STATUS" => match address() {
                        None => "wpa_state=SCANNING\n".into(),
                        Some(ipv4) => {
                            format!("wpa_state=COMPLETED\nid={current}\nip_address={ipv4}\n")
                        }
                    },
                    "ADD_NETWORK" => "3".into(),
                    "ENABLE_NETWORK 3" => {
                        current = 3;
                        "OK".into()
                    }
                    "REMOVE_NETWORK 2" => {
                        old = None;
                        if current == 2 {
                            current = 1;
                        }
                        "OK".into()
                    }
                    "REMOVE_NETWORK 3" => {
                        current = if old.is_some() { 2 } else { 1 };
                        "OK".into()
                    }
                    "ATTACH" | "REASSOCIATE" => "OK\n".into(),
                    cmd if cmd.starts_with("SET_NETWORK 3 ") => "OK".into(),
                    _ => panic!("unexpected radio command"),
                };
                trace.push(cmd.into());
                socket
                    .send_to(answer.as_bytes(), peer.as_pathname().unwrap())
                    .unwrap();
            }
        });
        let mut ctrl = Control::at(&path).ok().unwrap();
        use_radio(&mut ctrl);
        UnixDatagram::unbound()
            .unwrap()
            .send_to(b"end", &path)
            .unwrap();
        let trace = worker.join().unwrap();
        drop(ctrl);
        fs::remove_file(path).unwrap();
        trace
    }

    #[test]
    fn saved_startup_network_remains_enabled_until_its_access_point_returns() {
        fixture("access-point-returns", |s| {
            let path = s.dir.join("wifi.json");
            assert!(save(&path, &[profile()]).is_ok());
            let online = Arc::new(AtomicBool::new(false));
            let observed = online.clone();
            let trace = radio_with(
                s,
                None,
                move || observed.load(Ordering::Acquire).then_some(""),
                None,
                |ctrl| {
                    assert!(s
                        .resume_with(&path, Arc::default(), RESUME_WAIT, || Control::at(
                            &ctrl.server
                        ))
                        .is_ok());
                    assert!(!s.interrupted().ok().unwrap());
                    assert_eq!(
                        fs::read_to_string(s.dir.join("wifi.dhcp")).unwrap(),
                        "renew"
                    );
                    assert_eq!(connected(&ctrl.request("STATUS").ok().unwrap()), None);

                    online.store(true, Ordering::Release);
                    let state = ctrl.request("STATUS").ok().unwrap();
                    assert_eq!(connected(&state), Some(3));
                    assert!(!has_ip(&state));
                },
            );
            assert!(trace.iter().any(|cmd| cmd == "ENABLE_NETWORK 3"));
            assert!(!trace.iter().any(|cmd| cmd.starts_with("REMOVE_NETWORK")));
        });
    }

    #[test]
    fn startup_retries_radio_errors_without_blocking_the_supervisor() {
        for returns in [true, false] {
            fixture(if returns { "retry" } else { "unavailable" }, |s| {
                let path = s.dir.join("wifi.json");
                assert!(save(&path, &[profile()]).is_ok());
                let trace = radio_with(
                    s,
                    None,
                    || Some(""),
                    Some("REASSOCIATE"),
                    |ctrl| {
                        let mut opens = 0;
                        let result = s.resume_with(&path, Arc::default(), RESUME_WAIT, || {
                            opens += 1;
                            assert!(!s.interrupted()?);
                            assert!(!s.attempted().exists());
                            if opens == 1 || (returns && opens >= 3) {
                                Control::at(&ctrl.server)
                            } else {
                                Err(Failure::Unavailable)
                            }
                        });
                        assert_eq!(result.is_ok(), returns);
                        assert!(opens >= 3);
                        assert!(!s.interrupted().ok().unwrap());
                        assert_eq!(s.attempted().exists(), returns);
                    },
                );
                assert_eq!(
                    trace
                        .iter()
                        .filter(|cmd| *cmd == "REMOVE_NETWORK 3")
                        .count(),
                    1
                );
                assert_eq!(
                    trace
                        .iter()
                        .filter(|cmd| *cmd == "ENABLE_NETWORK 3")
                        .count(),
                    1 + usize::from(returns)
                );
                assert!(!trace.iter().any(|cmd| cmd == "REMOVE_NETWORK 1"));
            });
        }
    }

    #[test]
    fn cold_start_prefers_local_profile_and_reloads_leave_wlan_alone() {
        fixture("cold", |s| {
            let path = s.dir.join("wifi.json");
            assert!(save(&path, &[profile()]).is_ok());
            let trace = radio(s, None, |ctrl| {
                assert!(s
                    .resume_with(&path, Arc::default(), RESUME_WAIT, || Control::at(
                        &ctrl.server
                    ))
                    .is_ok());
            });
            assert!(trace.iter().any(|c| c == "ENABLE_NETWORK 3"));
            assert_eq!(
                fs::read_to_string(s.dir.join("wifi.dhcp")).unwrap(),
                "renew"
            );
            assert!(!s.interrupted().ok().unwrap());
            assert!(s
                .resume_with(&path, Arc::default(), RESUME_WAIT, || panic!(
                    "reload opened radio"
                ))
                .is_ok());
            let driver = WifiDriver {
                station: Some(s.clone()),
                ..Default::default()
            };
            assert!(driver.stop());
            assert!(s.dir.join(ACTIVE).is_file());
        });
    }

    #[test]
    fn lost_radio_reloads_only_the_committed_profile_once() {
        fixture("restart", |s| {
            let path = s.dir.join("wifi.json");
            assert!(save(&path, &[profile()]).is_ok());
            let saved = fs::read(&path).unwrap();
            for attempt in 0..2 {
                if attempt == 1 {
                    // Supervisor invalidates this receipt after restarting wpa_supplicant.
                    fs::remove_file(s.attempted()).unwrap();
                    fs::remove_file(s.dir.join("wifi.dhcp")).unwrap();
                }
                assert!(s.needs_resume());
                let trace = radio(s, None, |ctrl| {
                    assert!(s
                        .resume_with(&path, Arc::default(), RESUME_WAIT, || Control::at(
                            &ctrl.server
                        ))
                        .is_ok());
                });
                assert_eq!(trace.iter().filter(|c| *c == "ENABLE_NETWORK 3").count(), 1);
                assert!(!trace.iter().any(|c| c.starts_with("REMOVE_NETWORK")));
                assert_eq!(fs::read(s.attempted()).unwrap(), b"local");
                assert_eq!(fs::read(s.dir.join("wifi.dhcp")).unwrap(), b"renew");
                assert_eq!(fs::read(&path).unwrap(), saved);
                assert!(!s.needs_resume());
                assert!(s
                    .resume_with(&path, Arc::default(), RESUME_WAIT, || panic!(
                        "duplicate restore"
                    ))
                    .is_ok());
            }
        });
    }

    #[test]
    fn waiting_for_dhcp_does_not_replace_a_saved_network() {
        fixture("lease-hold", |s| {
            let path = s.dir.join("wifi.json");
            fs::write(s.dir.join(ACTIVE), []).unwrap();
            assert!(save(&path, &[profile()]).is_ok());
            let saved = fs::read(&path).unwrap();
            let marker = s.dir.join("clock.lease");
            let check = |ready| {
                let mut sample = Observation {
                    link: Link::Online(Some(3)),
                    association: Association::Connected("test".into()),
                };
                sample.check_lease(s);
                assert_eq!(
                    sample.link,
                    if ready {
                        Link::Online(Some(3))
                    } else {
                        Link::NoAddress
                    }
                );
                let trace = radio(s, Some("test"), |ctrl| {
                    let result = dispatch(
                        Command::Saved {
                            ssid: "test".into(),
                        },
                        ctrl,
                        &path,
                        s.uid,
                        Some(s),
                        |_, _| panic!("duplicate DHCP"),
                    );
                    if ready {
                        assert!(matches!(result, Ok(Event::Connected)));
                    } else {
                        assert!(matches!(result, Err(Failure::Unavailable)));
                    }
                });
                assert!(trace.iter().all(|c| c == "STATUS"
                    || c == "LIST_NETWORKS"
                    || c.starts_with("GET_NETWORK ")));
                assert_eq!(fs::read(&path).unwrap(), saved);
            };
            check(true);
            fs::write(&marker, []).unwrap();
            fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).unwrap();
            check(false);
            fs::write(&marker, "confirmed\n").unwrap();
            check(true);
        });
    }

    #[test]
    fn switch_and_return_commit_only_after_matching_lease() {
        fixture("switch", |s| {
            let path = s.dir.join("wifi.json");
            let active = s.dir.join(ACTIVE);
            fs::write(active, []).unwrap();
            assert!(save(&path, &[profile()]).is_ok());
            let other = "lab";
            for (cmd, before, after, old_ip, new_ip) in [
                (
                    Command::Connect {
                        ssid: other.into(),
                        password: String::new(),
                        security: Security::Open,
                        hidden: true,
                    },
                    "test",
                    other,
                    "192.0.2.10",
                    "198.51.100.10",
                ),
                (
                    Command::Saved {
                        ssid: "test".into(),
                    },
                    other,
                    "test",
                    "198.51.100.10",
                    "192.0.2.10",
                ),
            ] {
                let address = Arc::new(std::sync::Mutex::new(old_ip));
                let observed = address.clone();
                let lease = s.dir.join("clock.lease");
                fs::write(&lease, []).unwrap();
                fs::set_permissions(&lease, fs::Permissions::from_mode(0o600)).unwrap();
                let stored = path.clone();
                let uid = s.uid;
                let seen = std::cell::Cell::new(false);
                let trace = radio_with(
                    s,
                    Some(before),
                    move || {
                        let ip = *observed.lock().unwrap();
                        // The kernel has the next IP before the DHCP script
                        // finishes DNS. The previous profile must still own the file.
                        if ip == new_ip && seen.replace(true) {
                            assert_eq!(
                                profiles(&stored, uid).ok().unwrap().last().unwrap().ssid,
                                before
                            );
                            fs::write(&lease, "updated\n").unwrap();
                        }
                        Some(ip)
                    },
                    None,
                    |ctrl| {
                        let mut actions = Vec::new();
                        let result = dispatch(cmd, ctrl, &path, s.uid, Some(s), |c, id| {
                            lease_with(c, id, Some(99), Some(s), |action| {
                                assert_eq!(profiles(&path, s.uid)?.last().unwrap().ssid, before);
                                assert!(s.file()?.try_lock().is_err());
                                actions.push(action);
                                *address.lock().unwrap() = match action {
                                    Dhcp::Release(99) => "",
                                    Dhcp::Renew(99) => new_ip,
                                    _ => panic!("unexpected DHCP action"),
                                };
                                Ok(())
                            })
                        });
                        assert!(matches!(result, Ok(Event::Connected)));
                        assert!(actions == [Dhcp::Release(99), Dhcp::Renew(99)]);
                        assert_eq!(*address.lock().unwrap(), new_ip);
                    },
                );
                assert!(s.lease_ready());
                assert!(trace.iter().any(|c| c == "ENABLE_NETWORK 3"));
                let entries = profiles(&path, s.uid).ok().unwrap();
                assert_eq!(entries.len(), 2);
                assert_eq!(entries.last().unwrap().ssid, after);
                assert!(entries.iter().any(|p| p.ssid == other && p.hidden));
                assert_eq!(fs::read_to_string(s.dir.join("wifi.dhcp")).unwrap(), "3");
                assert_eq!(fs::read(s.attempted()).unwrap(), b"local");
                assert!(s.lock(&AtomicBool::new(false)).is_ok());
                assert!(!s.interrupted().ok().unwrap());
            }
        });
    }

    #[test]
    fn failed_lease_cancel_or_failed_save_preserves_previous_profile() {
        for reason in ["lease", "cancel", "save", "cancel_at_commit"] {
            fixture(reason, |s| {
                let path = s.dir.join("wifi.json");
                assert!(save(&path, &[profile()]).is_ok());
                let original = fs::read(&path).unwrap();
                let active = s.dir.join(ACTIVE);
                fs::write(&active, []).unwrap();
                let trace = radio(s, Some("test"), |ctrl| {
                    let result = activate_with(
                        ctrl,
                        &profile(),
                        &active,
                        Some(s),
                        |c, _| {
                            if reason == "lease" {
                                return Err(Failure::Timeout);
                            }
                            if reason == "cancel" {
                                c.cancelled.store(true, Ordering::Release);
                            }
                            Ok(())
                        },
                        |c| {
                            if reason == "cancel_at_commit" {
                                return save_if_active(&path, &[], || {
                                    let temp = staged(&path);
                                    assert_eq!(temp.len(), 1);
                                    assert_eq!(fs::read(&temp[0]).unwrap(), b"[]");
                                    assert_eq!(fs::read(&path).unwrap(), original);
                                    c.cancelled.store(true, Ordering::Release);
                                    c.running()
                                });
                            }
                            assert_eq!(reason, "save");
                            Err(Failure::Unavailable)
                        },
                    );
                    assert!(result.is_err());
                });
                assert!(trace.ends_with(&["REMOVE_NETWORK 3".into(), "REASSOCIATE".into()]));
                assert!(!trace.iter().any(|c| c == "REMOVE_NETWORK 2"));
                assert!(staged(&path).is_empty());
                assert_eq!(fs::read(path).unwrap(), original);
                assert!(active.is_file());
                assert_eq!(
                    fs::read_to_string(s.dir.join("wifi.dhcp")).unwrap(),
                    "renew"
                );
                assert!(!s.interrupted().ok().unwrap());
            });
        }
    }

    #[test]
    fn association_lost_during_dhcp_restores_the_previous_profile() {
        fixture("lost-association", |s| {
            let path = s.dir.join("wifi.json");
            assert!(save(&path, &[profile()]).is_ok());
            let original = fs::read(&path).unwrap();
            fs::write(s.dir.join(ACTIVE), []).unwrap();
            let address = Arc::new(std::sync::Mutex::new(Some("192.0.2.10")));
            let observed = address.clone();
            let trace = radio_with(
                s,
                Some("test"),
                move || *observed.lock().unwrap(),
                None,
                |ctrl| {
                    let result = dispatch(
                        Command::Connect {
                            ssid: "lab".into(),
                            password: String::new(),
                            security: Security::Open,
                            hidden: false,
                        },
                        ctrl,
                        &path,
                        s.uid,
                        Some(s),
                        |c, id| {
                            lease_with(c, id, Some(99), Some(s), |action| {
                                assert!(action == Dhcp::Release(99));
                                *address.lock().unwrap() = None;
                                Ok(())
                            })
                        },
                    );
                    assert!(matches!(result, Err(Failure::Connection)));
                    *address.lock().unwrap() = Some("");
                    let state = ctrl.request("STATUS").ok().unwrap();
                    assert_eq!(connected(&state), Some(2));
                    assert!(!has_ip(&state));
                },
            );
            assert!(trace.ends_with(&[
                "REMOVE_NETWORK 3".into(),
                "REASSOCIATE".into(),
                "STATUS".into()
            ]));
            assert_eq!(fs::read(path).unwrap(), original);
            assert_eq!(
                fs::read_to_string(s.dir.join("wifi.dhcp")).unwrap(),
                "renew"
            );
            assert!(!s.interrupted().ok().unwrap());
        });
    }

    #[test]
    fn interrupted_candidate_is_discarded_even_for_same_ssid_or_empty_store() {
        for saved in [true, false] {
            fixture("recover", |s| {
                let path = s.dir.join("wifi.json");
                if saved {
                    assert!(save(&path, &[profile()]).is_ok());
                }
                fs::write(s.dir.join(ACTIVE), []).unwrap();
                assert!(s.begin("first").is_ok());
                let trace = radio(s, Some("test"), |ctrl| {
                    assert!(s
                        .resume_with(&path, Arc::default(), RESUME_WAIT, || Control::at(
                            &ctrl.server
                        ))
                        .is_ok());
                });
                assert!(trace.iter().any(|c| c == "REMOVE_NETWORK 2"));
                assert_eq!(trace.iter().any(|c| c == "ENABLE_NETWORK 3"), saved);
                assert_eq!(s.dir.join(ACTIVE).exists(), saved);
                assert!(!s.interrupted().ok().unwrap());
            });
        }
    }

    #[test]
    fn interrupted_forget_obeys_the_durable_commit() {
        for committed in [false, true] {
            fixture("forget-interrupted", |s| {
                let path = s.dir.join("wifi.json");
                let kept = Profile::new("lab".into(), String::new(), Security::Open, false)
                    .ok()
                    .unwrap();
                let entries = [kept, profile()];
                assert!(save(&path, &entries).is_ok());
                fs::write(s.dir.join(ACTIVE), []).unwrap();
                fs::write(s.attempted(), b"local").unwrap();
                assert!(s.begin("forget 1").is_ok());
                if committed {
                    assert!(save(&path, &entries[..1]).is_ok());
                }
                let trace = radio(s, Some("test"), |ctrl| {
                    assert!(s
                        .resume_with(&path, Arc::default(), RESUME_WAIT, || Control::at(
                            &ctrl.server
                        ))
                        .is_ok());
                });
                assert!(trace.iter().any(|c| c == "REMOVE_NETWORK 2"));
                assert!(!trace.iter().any(|c| c == "REMOVE_NETWORK 1"));
                assert_eq!(trace.iter().any(|c| c == "ENABLE_NETWORK 3"), !committed);
                assert!(!s.needs_resume());
                assert_eq!(fs::read(s.attempted()).unwrap().is_empty(), committed);
            });
        }
    }

    #[test]
    fn forget_keeps_foreign_namesake_and_never_joins_another_on_panel_reload() {
        fixture("forget", |s| {
            let path = s.dir.join("wifi.json");
            // A leftover with the old fixed name neither blocks nor survives a save.
            let temp = path.with_extension(format!("tmp-{}-0", std::process::id()));
            fs::write(&temp, "orphan").unwrap();
            let kept = Profile::new("lab".into(), String::new(), Security::Open, false)
                .ok()
                .unwrap();
            assert!(save(&path, &[kept, profile()]).is_ok());
            assert!(!temp.exists());
            assert!(staged(&path).is_empty());
            let trace = radio(s, Some("test"), |ctrl| {
                let entries = profiles(&path, s.uid).ok().unwrap();
                assert!(s.forget(ctrl, &path, &entries[..1], "test").is_ok());
            });
            assert!(trace.ends_with(&["REMOVE_NETWORK 2".into(), "REASSOCIATE".into()]));
            assert!(profiles(&path, s.uid).is_ok_and(|v| v.len() == 1 && v[0].ssid == "lab"));
            assert_eq!(fs::read(s.attempted()).unwrap(), b"");
            assert!(s
                .resume_with(&path, Arc::default(), RESUME_WAIT, || panic!(
                    "reload opened radio"
                ))
                .is_ok());
        });
    }
}
