//! Read-only transport for the Mac preview. Each worker owns at most one ADB client.
use air_display::{
    app::{history_loader::Loader, live::Live},
    decode, Egui, Result, KEYS,
};
use serde_json::Value;
use std::{
    io::Read,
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
    let mut child = Command::new("adb")
        .args(["-d", "shell"])
        .arg(format!(
            "curl --noproxy '*' -fsS -m 2 'http://127.0.0.1:18787/{path}'"
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    // The device-side curl timeout doesn't cover an unresponsive USB connection.
    // Drain stdout concurrently so a large history reply cannot fill the pipe.
    let mut stdout = child.stdout.take().unwrap().take(256 * 1024);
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
    Ok(serde_json::from_slice(&bytes)?)
}

fn state() -> Result<Value> {
    let packet = get("v1/state")?;
    validate(&packet)?;
    Ok(packet)
}

fn validate(packet: &Value) -> Result<()> {
    if packet["source"] != "direct"
        || packet["simulated"] != false
        || packet["history_display"] != true
        || !packet["sensors"]["co2"]["polls"].is_u64()
        || !KEYS
            .iter()
            .all(|key| packet["sensors"][key]["status"].is_string())
    {
        return Err("expected direct CGS1 sensors".into());
    }
    decode(packet)?;
    Ok(())
}

pub struct Connection {
    next: Instant,
    request: Option<(Instant, JoinHandle<Option<Value>>)>,
    live: Option<Live>,
    history: Loader,
    pub label: &'static str,
}

impl Connection {
    pub fn new() -> Self {
        Self {
            next: Instant::now(),
            request: None,
            live: None,
            history: Loader::default(),
            label: "Подключение по USB…",
        }
    }

    pub fn poll(&mut self, ui: &mut Egui, now: Instant) -> bool {
        let previous = self.label;
        if self
            .request
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
        {
            let (started, job) = self.request.take().unwrap();
            self.receive(ui, job.join().ok().flatten(), started);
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
        let updated = self.apply(ui, now);
        let history = self.live.is_some() && self.history.poll(ui, now, get);
        updated || history || self.label != previous
    }

    fn receive(&mut self, ui: &Egui, packet: Option<Value>, observed: Instant) {
        let Some(packet) = packet else {
            self.label = "Нет связи по USB";
            return;
        };
        self.label = "USB · онлайн";
        if let Some(live) = &mut self.live {
            let countdown = ui.countdown_changed(&packet);
            live.receive(packet, observed, countdown);
        } else {
            self.live = Some(Live::new(packet, observed));
        }
    }

    fn apply(&mut self, ui: &mut Egui, now: Instant) -> bool {
        let Some(live) = &mut self.live else {
            return false;
        };
        let settled = !ui.nav.page.is_home() || !(ui.nav.touching() || ui.nav.motion.animating());
        if !live.apply(now, settled) {
            return false;
        }
        if ui.update(&live.snapshot).is_err() {
            self.label = "Ошибка данных USB";
        } else {
            ui.nav.screen.prefs.pm25_enabled =
                live.snapshot["sensors"]["pm25"]["status"] != "disabled";
        }
        true
    }
}

#[cfg(test)]
impl Connection {
    pub fn sequence(&self, key: &str) -> Option<u64> {
        let live = self.live.as_ref()?;
        let sensor = &live.snapshot["sensors"][key];
        if live.pending || sensor["status"] != "collecting" || !sensor["value"].is_number() {
            return None;
        }
        sensor["polls"].as_u64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let mut ui = Egui::new()?;
        ui.nav.sync_display_time(None);
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut pixels)?;
        let mut usb = Connection::new();
        let now = Instant::now();
        usb.receive(&ui, Some(sample(1, 770)), now);
        assert!(usb.apply(&mut ui, now));
        ui.render(&mut pixels)?;
        let before = pixels.clone();
        usb.receive(&ui, Some(sample(2, 1200)), now + PERIOD);
        assert_eq!(usb.sequence("co2"), None);
        assert!(usb.apply(&mut ui, now + PERIOD));
        assert_eq!(usb.sequence("co2"), Some(2));
        assert_eq!(usb.sequence("temperature"), None);
        ui.render(&mut pixels)?;
        assert!(before != pixels);
        let fresh = pixels.clone();
        usb.receive(&ui, None, now + PERIOD * 2);
        assert_eq!(usb.label, "Нет связи по USB");
        assert!(!usb.apply(&mut ui, now + Duration::from_millis(7499)));
        assert!(usb.apply(&mut ui, now + Duration::from_millis(7500)));
        ui.render(&mut pixels)?;
        assert!(fresh != pixels);
        assert_eq!(usb.sequence("co2"), None);
        assert_eq!(
            usb.live.as_ref().unwrap().snapshot["sensors"]["co2"]["status"],
            "stale"
        );
        ui.nav.page = Page::Quick;
        usb.receive(&ui, Some(sample(3, 780)), now + PERIOD * 4);
        assert!(usb.apply(&mut ui, now + PERIOD * 4));
        assert_eq!(usb.label, "USB · онлайн");
        assert_eq!(ui.nav.page, Page::Quick);
        assert_eq!(usb.sequence("co2"), Some(3));
        Ok(())
    }
}
