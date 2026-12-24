//! Read-only transport for the Mac preview. Each worker owns at most one ADB client.
use air_display::{
    app::{
        history_loader::Loader,
        live::{Live, StationState, Status},
        App,
    },
    wifi::{Command as Wifi, Event, Failure, Network},
    wifi_driver::observed,
    Result, Sensor,
};
use serde_json::Value;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const PERIOD: Duration = Duration::from_secs(2);
const TIMEOUT: Duration = Duration::from_secs(4);

fn get(path: &str) -> Result<Value> {
    // ADB passes its command to a shell. Only allow the panel's generated GET paths.
    if !(path == "v1/state" || path.starts_with("v1/history/display/"))
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/?=,_-".contains(&c))
    {
        return Err("unsupported preview request".into());
    }
    let bytes = shell(&format!(
        "curl --noproxy '*' -fsS -m 2 'http://127.0.0.1:18787/{path}'"
    ))?;
    let mut data: Value = serde_json::from_slice(&bytes)?;
    if data["window"] == "30d"
        && data["offsets_applied"] == true
        && data["history_pending"] != true
        && (data.get("band_counts").is_none() || data.get("daily_averages").is_none())
    {
        // Old stations return extrema only. Keep those usable if USB drops
        // or a new quarter commits while we are reading the archive.
        if let Ok(mut local) = legacy_statistics(&data) {
            for field in ["band_counts", "daily_averages"] {
                if data.get(field).is_none() {
                    data[field] = local[field].take();
                }
            }
        }
    }
    Ok(data)
}

// Preserve the device's calendar and measurement-time corrections. The
// collector's own query runs on a private RAM copy, never on a writable file.
fn legacy_statistics(data: &Value) -> Result<Value> {
    use air_service::{archive::Archive, history::Window};
    let now = data["now_ms"].as_u64().ok_or("missing history time")?;
    let bytes = adb(
        &["pull", device_paths::HISTORY, "/dev/stdout"],
        2 * 1024 * 1024,
    )?;
    if !bytes.starts_with(b"SQLite format 3\0") {
        return Err("invalid USB archive".into());
    }
    let mut db = rusqlite::Connection::open_in_memory()?;
    db.deserialize_read_exact(rusqlite::MAIN_DB, bytes.as_slice(), bytes.len(), true)?;
    let archive = Archive::read_only_connection(db)?;
    let local = if let Some(starts) = data.get("day_starts_s") {
        archive.display_history_by_days(now, &serde_json::from_value(starts.clone())?)?
    } else {
        let offset = data
            .get("day_offset_s")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()?;
        archive.display_history_with_offset(now, Window::Month, offset)?
    };
    for key in ["start_ms", "end_ms", "sensors", "indices"] {
        if local[key] != data[key] {
            return Err("USB archive differs from the requested month".into());
        }
    }
    Ok(local)
}

// The supplicant's own view: cached scan results, the association and the
// network names it loaded. These commands change nothing and print no keys.
const WIFI: &str = "wpa_cli -i wlan0 scan_results && echo @@ && \
    wpa_cli -i wlan0 status && echo @@ && wpa_cli -i wlan0 list_networks";

fn networks() -> Result<Vec<Network>> {
    // The ADB terminal ends lines with CR LF.
    let text = String::from_utf8(shell(WIFI)?)?.replace("\r\n", "\n");
    let parts: Vec<_> = text.split("@@\n").collect();
    let [scan, status, listed] = parts.as_slice() else {
        return Err("unexpected wpa_cli reply".into());
    };
    Ok(observed(scan, status, listed))
}

/// Run a fixed command on the CGS1 and collect its output.
pub(crate) fn shell(command: &str) -> Result<Vec<u8>> {
    adb(&["shell", command], 256 * 1024)
}

/// An app opened from the Finder has no Homebrew or Android SDK in its PATH.
pub(crate) fn program() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").unwrap_or_default();
    std::env::split_paths(&path)
        .chain([
            Path::new(&home).join("Library/Android/sdk/platform-tools"),
            "/opt/homebrew/bin".into(),
            "/usr/local/bin".into(),
        ])
        .map(|dir| dir.join("adb"))
        .find(|file| file.is_file())
        .unwrap_or_else(|| "adb".into())
}

fn adb(args: &[&str], limit: u64) -> Result<Vec<u8>> {
    let mut child = Command::new(program())
        .arg("-d")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // The device-side curl timeout doesn't cover an unresponsive USB connection.
    // Drain stdout concurrently so a large history reply cannot fill the pipe.
    let mut stdout = child.stdout.take().unwrap().take(limit + 1);
    let mut bytes = Vec::new();
    thread::scope(|scope| -> Result<()> {
        let reader = scope.spawn(|| stdout.read_to_end(&mut bytes));
        let end = Instant::now() + TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(10)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("USB or CGS1 API unavailable".into());
                }
            }
        }
        reader.join().map_err(|_| "USB reader stopped")??;
        Ok(())
    })?;
    if bytes.len() as u64 > limit {
        return Err("oversized USB reply".into());
    }
    Ok(bytes)
}

fn state() -> Result<StationState> {
    validate(&get("v1/state")?)
}

fn validate(packet: &Value) -> Result<StationState> {
    let state = StationState::decode(packet)?;
    if !state.direct()
        || !state.history_display
        || state.sensors.co2.polls.is_none()
        || !Sensor::ALL
            .iter()
            .all(|&sensor| state.sensors.get(sensor).status.is_some())
    {
        return Err("expected direct CGS1 sensors".into());
    }
    Ok(state)
}

pub struct Connection {
    next: Instant,
    request: Option<(Instant, JoinHandle<Option<StationState>>)>,
    live: Option<Live>,
    history: Loader,
    wifi: Option<JoinHandle<Option<Vec<Network>>>>,
    pub label: &'static str,
}

impl Connection {
    pub fn new() -> Self {
        Self {
            next: Instant::now(),
            request: None,
            live: None,
            history: Loader::default(),
            wifi: None,
            label: "Подключение по USB…",
        }
    }

    pub fn poll(&mut self, app: &mut App, now: Instant) -> bool {
        let previous = self.label;
        if self
            .request
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
        {
            let (started, job) = self.request.take().unwrap();
            self.receive(app, job.join().ok().flatten(), started);
        }
        if self.request.is_none() && now >= self.next {
            // Keep the cadence independent of rendering and skip missed ticks after sleep.
            self.next += PERIOD;
            if self.next <= now {
                self.next = now + PERIOD;
            }
            self.request = thread::Builder::new()
                .name("usb-state".into())
                .spawn(|| state().ok())
                .ok()
                .map(|job| (now, job));
            if self.request.is_none() {
                self.label = "Нет связи по USB";
            }
        }
        let wifi = self.wifi(app);
        let updated = self.apply(app, now) || wifi;
        let history = self.live.is_some() && self.history.poll(app, now, get);
        updated || history || self.label != previous
    }

    // The preview only reads: joining or forgetting reports Wi-Fi unavailable.
    fn wifi(&mut self, app: &mut App) -> bool {
        match app.connectivity.wifi.take_request() {
            Some(Wifi::Scan) if self.wifi.is_none() => {
                self.wifi = thread::Builder::new()
                    .name("usb-wifi".into())
                    .spawn(|| networks().ok())
                    .ok();
                if self.wifi.is_none() {
                    return app.wifi_reply(Event::Error(Failure::Unavailable));
                }
            }
            Some(_) => return app.wifi_reply(Event::Error(Failure::Unavailable)),
            None => {}
        }
        if !self.wifi.as_ref().is_some_and(|job| job.is_finished()) {
            return false;
        }
        let event = match self.wifi.take().unwrap().join() {
            Ok(Some(networks)) => Event::Networks(networks),
            _ => Event::Error(Failure::Unavailable),
        };
        app.wifi_reply(event)
    }

    fn receive(&mut self, app: &App, packet: Option<StationState>, observed: Instant) {
        let Some(packet) = packet else {
            self.label = "Нет связи по USB";
            return;
        };
        self.label = "USB · онлайн";
        if let Some(live) = &mut self.live {
            let countdown = app.countdown_changed_state(&packet);
            live.receive(packet, observed, countdown);
        } else {
            self.live = Some(Live::new(packet, observed));
        }
    }

    fn apply(&mut self, app: &mut App, now: Instant) -> bool {
        let Some(live) = &mut self.live else {
            return false;
        };
        let settled = !app.navigation.page.is_home()
            || !(app.touching() || app.navigation.motion.animating());
        if !live.apply(now, settled) {
            return false;
        }
        app.observe_state(&live.snapshot);
        app.screen.prefs.pm25.enabled = live.snapshot.sensors.pm25.status != Some(Status::Disabled);
        true
    }
}

#[cfg(test)]
impl Connection {
    pub fn sequence(&self, key: &str) -> Option<u64> {
        let live = self.live.as_ref()?;
        let sensor = live.snapshot.sensors.get(Sensor::from_key(key)?);
        if live.pending || sensor.status != Some(Status::Collecting) || sensor.value.is_none() {
            return None;
        }
        sensor.polls
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use air_display::{Preview, KEYS};

    #[test]
    #[ignore = "needs a CGS1 on USB with archived CO2 readings"]
    fn usb_month_has_display_counts() -> Result<()> {
        let data = get("v1/history/display/30d")?;
        assert!(data["band_counts"]["co2"].is_array());
        assert!(data["daily_averages"]["temperature"].is_array());
        for i in 0..30 {
            let counts = data["band_counts"]["co2"][i].as_array().unwrap();
            let total: u64 = counts.iter().map(|n| n.as_u64().unwrap()).sum();
            assert_eq!(total > 0, !data["sensors"]["co2"][i].is_null());
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs a CGS1 on USB"]
    fn usb_wifi_reads_the_supplicant_lists() -> Result<()> {
        let list = networks()?;
        assert!(list.iter().any(|n| n.connected || n.saved || n.signal > 0));
        for n in &list {
            println!(
                "{} connected={} saved={} away={}",
                n.ssid, n.connected, n.saved, n.away
            );
        }
        Ok(())
    }
    use air_display::{nav::Page, SIDE};
    use serde_json::json;

    fn sample(seq: u64, co2: u32) -> Value {
        let mut frame = json!({"version":1,"simulated":false,"source":"direct",
            "now_ms":90_000_000 + seq * 2000, "history_display":true,"clock_available":true,
            "sensors":{}});
        for key in KEYS {
            frame["sensors"][key] = json!({"status":"disabled"});
        }
        frame["sensors"]["co2"] = json!({"status":"collecting","polls":seq,"value":co2,
            "age_ms":500,"stale_after_ms":6000});
        frame
    }

    #[test]
    fn rejects_simulated_incomplete_and_unexpected_api_requests() {
        let mut packet = sample(1, 770);
        validate(&packet).unwrap();
        packet["simulated"] = true.into();
        assert!(validate(&packet).is_err());
        packet["simulated"] = false.into();
        packet["sensors"]["humidity"] = Value::Null;
        assert!(validate(&packet).is_err());
        assert!(get("health").is_err());
        assert!(get("v1/history/display/24h'").is_err());
    }

    #[test]
    fn live_redraw_expiry_and_reconnect_preserve_navigation() -> Result<()> {
        let mut ui = Preview::new()?;
        ui.app.sync_display_time(None);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels)?;
        let mut usb = Connection::new();
        let now = Instant::now();
        usb.receive(&ui.app, Some(validate(&sample(1, 770))?), now);
        assert!(usb.apply(&mut ui.app, now));
        ui.render(&mut pixels)?;
        let before = pixels.clone();
        usb.receive(&ui.app, Some(validate(&sample(2, 1200))?), now + PERIOD);
        assert_eq!(usb.sequence("co2"), None);
        assert!(usb.apply(&mut ui.app, now + PERIOD));
        assert_eq!(usb.sequence("co2"), Some(2));
        assert_eq!(usb.sequence("temperature"), None);
        ui.render(&mut pixels)?;
        assert!(before != pixels);
        let fresh = pixels.clone();
        usb.receive(&ui.app, None, now + PERIOD * 2);
        assert_eq!(usb.label, "Нет связи по USB");
        assert!(!usb.apply(&mut ui.app, now + Duration::from_millis(7499)));
        assert!(usb.apply(&mut ui.app, now + Duration::from_millis(7500)));
        ui.render(&mut pixels)?;
        assert!(fresh != pixels);
        assert_eq!(usb.sequence("co2"), None);
        assert_eq!(
            usb.live.as_ref().unwrap().snapshot.sensors.co2.status,
            Some(Status::Stale)
        );
        ui.app.navigation.page = Page::Quick;
        usb.receive(&ui.app, Some(validate(&sample(3, 780))?), now + PERIOD * 4);
        assert!(usb.apply(&mut ui.app, now + PERIOD * 4));
        assert_eq!(usb.label, "USB · онлайн");
        assert_eq!(ui.app.navigation.page, Page::Quick);
        assert_eq!(usb.sequence("co2"), Some(3));
        Ok(())
    }
}
