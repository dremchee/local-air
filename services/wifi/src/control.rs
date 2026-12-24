//! Private wpa_supplicant control socket client.
use super::*;

/// Longer than a scan of all channels, about 1.6 s on the CGS1.
const SCAN_RETRY: Duration = Duration::from_secs(4);

// Private client sockets. Keep unsolicited ATTACH notifications separate
// from command replies. Never pass an SSID or key to a program's argv.
pub(super) struct Control {
    pub(super) directory: PathBuf,
    pub(super) server: PathBuf,
    pub(super) events: Option<UnixDatagram>,
    pub(super) command: RefCell<Option<UnixDatagram>>,
    pub(super) serial: Cell<u32>,
    pub(super) cancelled: Arc<AtomicBool>,
    pub(super) scan_only: bool,
}

/// The command without values: an SSID or a key never reaches the journal.
fn verb(command: &str) -> String {
    let words: Vec<_> = command.split(' ').collect();
    let keep = match words[0] {
        "SET_NETWORK" | "GET_NETWORK" => 3,
        "ENABLE_NETWORK" | "DISABLE_NETWORK" | "REMOVE_NETWORK" | "SELECT_NETWORK" => 2,
        _ => 1,
    };
    words[..keep.min(words.len())].join(" ")
}

pub(super) fn failure(e: io::Error) -> Failure {
    match e.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Failure::Timeout,
        _ => Failure::Unavailable,
    }
}

impl Control {
    pub(super) fn open() -> Result<Self> {
        let meta = fs::symlink_metadata(CONTROL).map_err(failure)?;
        if !meta.file_type().is_socket() || meta.uid() != 0 || meta.mode() & 0o007 != 0 {
            return Err(Failure::Unavailable);
        }
        Self::at(Path::new(CONTROL))
    }

    pub(super) fn at(server: &Path) -> Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = PathBuf::from(format!("/tmp/air-wifi-{}-{id}", std::process::id()));
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .map_err(failure)?;
        Ok(Self {
            directory,
            server: server.into(),
            events: None,
            command: RefCell::new(None),
            serial: Cell::new(0),
            cancelled: Arc::default(),
            scan_only: false,
        })
    }

    pub(super) fn running(&self) -> Result<()> {
        if self.cancelled.load(Ordering::Acquire)
            || (self.scan_only && Path::new("panel.stop").exists())
        {
            return Err(Failure::Unavailable);
        }
        if self.scan_only {
            Ok(())
        } else {
            running()
        }
    }

    pub(super) fn socket(&self, name: &str) -> Result<UnixDatagram> {
        let sock = UnixDatagram::bind(self.directory.join(name)).map_err(failure)?;
        sock.connect(&self.server).map_err(failure)?;
        // The supplicant answers from its event loop, which a scan or an
        // association can stall for a while. wpa_cli waits up to 10 s.
        sock.set_read_timeout(Some(Duration::from_secs(3)))
            .map_err(failure)?;
        sock.set_write_timeout(Some(Duration::from_millis(350)))
            .map_err(failure)?;
        Ok(sock)
    }

    pub(super) fn request(&self, command: &str) -> Result<String> {
        if self.scan_only && !matches!(command, "STATUS" | "SIGNAL_POLL" | "SCAN" | "SCAN_RESULTS")
        {
            return Err(Failure::Unavailable);
        }
        // Keep one command channel for the session. Repeated disconnects
        // between requests can reset a peer's recvfrom on Darwin.
        let mut channel = self.command.borrow_mut();
        let name = format!("c{}", self.serial.get());
        let start = Instant::now();
        let response = (|| {
            if channel.is_none() {
                *channel = Some(self.socket(&name)?);
            }
            let sock = channel.as_ref().ok_or(Failure::Unavailable)?;
            sock.send(command.as_bytes()).map_err(failure)?;
            let mut buf = [0; 8192];
            let n = sock.recv(&mut buf).map_err(failure)?;
            if n == buf.len() {
                return Err(Failure::Unavailable);
            }
            Ok(String::from_utf8_lossy(&buf[..n]).into_owned())
        })();
        if let Err(e) = &response {
            air_journal::note!(
                "{} failed after {} ms: {e:?}",
                verb(command),
                start.elapsed().as_millis()
            );
            // A late reply must never be accepted as the next response.
            *channel = None;
            let _ = fs::remove_file(self.directory.join(name));
            self.serial.set(self.serial.get().wrapping_add(1));
        }
        response
    }

    pub(super) fn ok(&self, command: &str) -> Result<()> {
        if self.request(command)?.trim() == "OK" {
            Ok(())
        } else {
            Err(Failure::Connection)
        }
    }

    pub(super) fn watch(&mut self) -> Result<()> {
        let sock = self.socket("e")?;
        sock.send(b"ATTACH").map_err(failure)?;
        let mut buf = [0; 64];
        let n = sock.recv(&mut buf).map_err(failure)?;
        if buf[..n] != *b"OK\n" {
            return Err(Failure::Unavailable);
        }
        sock.set_read_timeout(Some(Duration::from_millis(180)))
            .map_err(failure)?;
        self.events = Some(sock);
        Ok(())
    }

    pub(super) fn event(&self) -> Result<String> {
        let mut buf = [0; 2048];
        match self
            .events
            .as_ref()
            .ok_or(Failure::Unavailable)?
            .recv(&mut buf)
        {
            Ok(n) => Ok(String::from_utf8_lossy(&buf[..n]).into_owned()),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Ok(String::new())
            }
            Err(e) => Err(failure(e)),
        }
    }

    pub(super) fn scan(&mut self, saved: &[Profile]) -> Result<Event> {
        self.watch()?;
        if !matches!(self.request("SCAN")?.trim(), "OK" | "FAIL-BUSY") {
            return Err(Failure::Unavailable);
        }
        let start = Instant::now();
        let mut asked = start;
        while start.elapsed() < Duration::from_secs(12) {
            self.running()?;
            // The supplicant can drop a scan accepted while it rejoins a
            // network, for example right after a cancelled connection.
            if asked.elapsed() >= SCAN_RETRY {
                let _ = self.request("SCAN");
                asked = Instant::now();
            }
            let event = self.event()?;
            if event.contains("CTRL-EVENT-SCAN-FAILED") {
                return Err(Failure::Unavailable);
            }
            if event.contains("CTRL-EVENT-SCAN-RESULTS") {
                let rows = self.request("SCAN_RESULTS")?;
                if !rows.starts_with("bssid") {
                    return Err(Failure::Unavailable);
                }
                let state = self.request("STATUS")?;
                return Ok(Event::Networks(scan_results(&rows, &state, saved)));
            }
        }
        Err(Failure::Timeout)
    }

    /// Every loaded entry with its decoded SSID and whether this app tagged it.
    pub(super) fn networks(&self) -> Result<Vec<(u32, String, bool)>> {
        let list = self.request("LIST_NETWORKS")?;
        if !list.starts_with("network id") {
            return Err(Failure::Unavailable);
        }
        let mut entries = Vec::new();
        for row in list.lines().skip(1) {
            let mut fields = row.split('\t');
            let Some(id) = fields.next().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            // A tagged row may not have an SSID yet if setup was interrupted.
            let ssid = fields.next().and_then(decode_ssid).unwrap_or_default();
            let tagged = self.request(&format!("GET_NETWORK {id} id_str"))?.trim() == TAG;
            entries.push((id, ssid, tagged));
        }
        Ok(entries)
    }

    pub(super) fn owned(&self) -> Result<Vec<(u32, String)>> {
        Ok(self
            .networks()?
            .into_iter()
            .filter(|(_, _, tagged)| *tagged)
            .map(|(id, ssid, _)| (id, ssid))
            .collect())
    }

    /// Drop the entries the supplicant loaded for a forgotten network,
    /// including those from the stock firmware.
    pub(super) fn forget_loaded(&self, ssid: &str) -> Result<()> {
        for (id, name, _) in self.networks()? {
            if name == ssid {
                self.ok(&format!("REMOVE_NETWORK {id}"))?;
            }
        }
        Ok(())
    }

    pub(super) fn remove(&self, id: u32) -> Result<()> {
        if self.request(&format!("GET_NETWORK {id} id_str"))?.trim() != TAG {
            return Err(Failure::Forget);
        }
        self.ok(&format!("REMOVE_NETWORK {id}"))
    }

    pub(super) fn configure(&self, id: u32, p: &Profile) -> Result<()> {
        self.mirror(id, p)?;
        self.ok(&format!(
            "SET_NETWORK {id} priority {}",
            1_000_000 + id.min(1_000_000)
        ))
    }

    /// Let the supplicant fall back to the other saved networks, for example
    /// when the device moves to another building. Their entries take the keys
    /// from the configuration: a copy loaded at startup can be out of date.
    /// The committed selection keeps its own entry and higher priority.
    pub(super) fn enable_saved(&self, entries: &[Profile], selected: &str) -> Result<()> {
        let loaded = self.networks()?;
        for p in entries.iter().filter(|p| p.ssid != selected) {
            let mut ids: Vec<u32> = loaded
                .iter()
                .filter(|(_, name, tagged)| !tagged && name == &p.ssid)
                .map(|(id, _, _)| *id)
                .collect();
            let added = ids.is_empty();
            if added {
                let id = self.request("ADD_NETWORK")?.trim().parse::<u32>();
                ids.push(id.map_err(|_| Failure::Unavailable)?);
            }
            for &id in &ids {
                let result = self
                    .mirror(id, p)
                    .and_then(|()| self.ok(&format!("SET_NETWORK {id} priority 0")))
                    .and_then(|()| self.ok(&format!("ENABLE_NETWORK {id}")));
                if let Err(e) = result {
                    if added {
                        let _ = self.ok(&format!("REMOVE_NETWORK {id}"));
                    }
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    fn mirror(&self, id: u32, p: &Profile) -> Result<()> {
        if !p.valid() {
            return Err(Failure::Unsupported);
        }
        let set = |key: &str, value: &str| self.ok(&format!("SET_NETWORK {id} {key} {value}"));
        set("ssid", &hex(p.ssid.as_bytes()))?;
        set("scan_ssid", if p.hidden { "1" } else { "0" })?;
        if let Some(psk) = &p.psk {
            set("key_mgmt", "WPA-PSK")?;
            set(
                "proto",
                if p.security == Security::Wpa2 {
                    "RSN"
                } else {
                    "WPA"
                },
            )?;
            set("psk", psk)
        } else {
            set("key_mgmt", "NONE")
        }
    }

    pub(super) fn associate(&self, id: u32) -> Result<()> {
        // SELECT_NETWORK disables unrelated profiles, including SnowApp's.
        self.ok(&format!("ENABLE_NETWORK {id}"))?;
        self.ok("REASSOCIATE")?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(22) {
            self.running()?;
            if connected(&self.request("STATUS")?) == Some(id) {
                return Ok(());
            }
            let event = self.event()?;
            if event.contains("CTRL-EVENT-SSID-TEMP-DISABLED")
                && event.contains(&format!(" id={id} "))
                && event.contains("reason=WRONG_KEY")
            {
                return Err(Failure::Password);
            }
        }
        Err(Failure::Timeout)
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        if let Some(events) = self.events.take() {
            let _ = events.send(b"DETACH");
        }
        let _ = fs::remove_file(self.directory.join("e"));
        let _ = fs::remove_file(self.directory.join(format!("c{}", self.serial.get())));
        let _ = fs::remove_dir(&self.directory);
    }
}
