//! Only allowlisted status vocabulary and counters can be logged.
use super::*;
use std::collections::HashMap;
const PAGES: &str = "Sensors Summary Quick Menu History Legend TvocHelp Light Screen AutoOff
OffTimer Night NightTime Saver SaverTimer SaverStyle SaverOptions Eyes Analog Flip Grid Clock FullClock Reading Sleep
Battery Pm25 Language About Diagnostics Plus
Forecast Iot Automation Update Location PrivateCloud Web MqttInfo Broker Reset Wifi Offset
Units DateTime true false Overview System Processes Sensor Main List Search Results Format Auth Input Host
Port Suffix Username Password Confirm Name Security Details Error Edit Keyboard Visible ResetCo2
ResetTvoc Co2Confirm TvocConfirm Busy Kind Restore Journal ClearJournal Installation Navigation
Pm25Interval Pm25Window Pm25Time Weather Addons AddonMenu Addon AddonInput AddonHomeInput AddonHome Standard HistoryStandard Temperature Tvoc Zone Review Date Time 0 1 2 3 4";
const CLOCK_ERRORS: &str =
    "network_pending dns no_public_ipv4 udp_timeout udp_refused invalid_reply
server_backoff stale_sample worker io retry_wait public_timeout";
const MQTT_ERRORS: &str = "tcp_refused connect_timeout auth_rejected puback_timeout connection_lost
broker_rejected suback_timeout protocol_error request_failed";
const SYNC: &str = "off checking synced unavailable conflict failed";
const SENSORS: [&str; 5] = ["pm25", "tvoc", "co2", "humidity", "temperature"];
#[derive(Default)]
struct Monitor {
    last: HashMap<&'static str, String>,
    trace_id: String,
    seq: u64,
    progress: HashMap<&'static str, (u64, u64, bool)>,
    lines: Vec<String>,
}

fn known<'a>(value: &'a str, allowed: &str, default: &'a str) -> &'a str {
    if allowed.split_whitespace().any(|s| s == value) {
        value
    } else {
        default
    }
}
fn page_name(value: &str) -> &str {
    if pattern!(r"^[A-Za-z0-9]+(?:\([A-Za-z0-9]+(?:\([A-Za-z0-9]+\))?\))?$").is_match(value)
        && value
            .split(['(', ')'])
            .filter(|p| !p.is_empty())
            .all(|p| !known(p, PAGES, "").is_empty())
    {
        value
    } else {
        "?"
    }
}
impl Monitor {
    fn different(&mut self, key: &'static str, value: &str) -> bool {
        if self.last.get(key).is_some_and(|s| s == value) {
            return false;
        }
        self.last.insert(key, value.into());
        true
    }
    fn change(&mut self, key: &'static str, value: impl AsRef<str>) {
        if self.different(key, value.as_ref()) {
            self.lines.push(format!("{key:7} {}", value.as_ref()))
        }
    }
    fn watch(&mut self, key: &'static str, n: u64, now: u64) {
        let record = self.progress.entry(key).or_insert((n, now, false));
        if record.0 != n {
            if record.2 {
                self.lines.push(format!("{key:7} resumed"))
            }
            *record = (n, now, false);
        } else if !record.2 && now.saturating_sub(record.1) >= 12 {
            self.lines.push(format!("{key:7} stalled for >=12s"));
            record.2 = true;
        }
    }
    fn events<'a>(
        &mut self,
        mut trace: impl Iterator<Item = &'a str>,
        session: &str,
        version: &str,
    ) -> bool {
        let Some(header) = trace.next() else {
            return false;
        };
        if !pattern!(r"^v1 [a-f0-9]{64} [0-9]+$").is_match(header)
            || header.split_whitespace().nth(1) != Some(version)
        {
            return false;
        }
        let id = format!("{session}/{header}");
        if self.trace_id != id {
            self.trace_id = id;
            self.seq = 0;
        }
        let mut valid = false;
        for line in trace {
            let Some(c)=pattern!(r"^([0-9]{1,20}) ([0-9]{1,20}) (\S+) (Active|Saver|Off) (\w+) (24h|30d) ([01]) (off|enabled|pending|failed)$").captures(line) else{continue};
            let (Ok(n), Ok(ms)) = (c[1].parse::<u64>(), c[2].parse::<u64>()) else {
                continue;
            };
            valid = true;
            if n <= self.seq {
                continue;
            }
            if self.seq > 0 && n - self.seq > 1 {
                self.lines
                    .push(format!("LCD     missed {} events", n - self.seq - 1));
            }
            self.seq = n;
            let label = known(&c[5], "pm25 tvoc co2 humidity temperature poa pmv", "?");
            let detail = match &c[3] {
                "History" | "Legend" => format!(" {label} {}", &c[6]),
                "Sensors" => format!(" {label}"),
                _ => String::new(),
            };
            self.lines.push(format!(
                "LCD     +{}.{:03}s {} {}{detail} web={}{}",
                ms / 1000,
                ms % 1000,
                page_name(&c[3]),
                &c[4],
                &c[8],
                if &c[7] == "1" { " save_error" } else { "" }
            ));
        }
        valid
    }
    fn compensation(&mut self, c: &Value) {
        let status = c["humidity_status"].as_str().unwrap_or("");
        let detail = match status {
            "unsupported" => Some("unsupported"),
            "version_unknown" => Some("firmware version unknown"),
            "waiting" => Some("waiting for humidity"),
            "written" => Some("humidity written"),
            "write_failed" => Some("humidity write failed"),
            _ => None,
        };
        if let Some(detail) = detail.filter(|_| self.different("humidity_status", status)) {
            let mg = c["humidity_mg_m3"]
                .as_u64()
                .filter(|n| *n <= 82785)
                .map(|n| format!(" ({n} mg/m³ attempted)"))
                .unwrap_or_default();
            self.lines
                .push(format!("TVOC    compensation {detail}{mg}"));
        }
        if let Some(n) = c["humidity_failures"].as_u64() {
            self.change("TVOC", format!("compensation write failures={n}"));
        }
        if !self.last.contains_key("heat") && c["heat"].is_object() {
            if let Some(age) = c.get("heat_restored_after_s") {
                if age.is_null() {
                    self.change("heat", "cold start")
                } else if let Some(n) = age.as_u64().filter(|n| *n < 1800) {
                    self.change("heat", format!("restored after {n}s"))
                }
            }
        }
    }
    fn parse(&mut self, raw: &str, now: u64) -> Option<()> {
        let mut input = raw.lines();
        let (session, version, lcd) = (input.next()?, input.next()?, input.next()?);
        let health: Value = serde_json::from_str(input.next()?).ok()?;
        let state: Value = serde_json::from_str(input.next()?).ok()?;
        let sensors = state["sensors"].as_object()?;
        let polls = sensors.get("co2")?.get("polls")?;
        if state["source"] != "direct"
            || state["simulated"] != false
            || health["simulated"] != false
            || !pattern!(r"^[A-Za-z0-9]{6}$").is_match(session)
            || !pattern!(r"^(base|-|[0-9a-f]{64})$").is_match(version)
        {
            return None;
        }
        if self.different("usb", session) {
            self.last.retain(|k, _| *k == "usb");
            self.progress.clear();
            self.lines.push("USB     connected".into());
        }
        if self.different("version", version) {
            self.last.remove("LCD");
            self.progress.remove("LCD");
            self.lines.push(format!(
                "panel   {}",
                if version == "-" {
                    "pending"
                } else {
                    &version[..8.min(version.len())]
                }
            ));
        }
        if version != "-" {
            let field = |k: &str| {
                lcd.split_whitespace()
                    .find_map(|f| f.strip_prefix(k))
                    .unwrap_or("")
            };
            if let Ok(n) = field("cycle=").parse() {
                self.watch("LCD", n, now)
            }
            if !self.events(input, session, version) {
                self.change(
                    "LCD",
                    format!(
                        "{} {}",
                        page_name(field("page=")),
                        known(field("mode="), "Active Saver Off", "?")
                    ),
                );
            }
        }
        if let Some(n) = polls.as_u64() {
            self.watch("station", n, now)
        }
        self.change(
            "sensors",
            SENSORS
                .iter()
                .filter_map(|&k| {
                    let s = sensors.get(k)?["status"].as_str().unwrap_or("");
                    Some(format!(
                        "{k}={}",
                        known(
                            s,
                            "disabled preparing initializing collecting stale abnormal",
                            "?"
                        )
                    ))
                })
                .collect::<Vec<_>>()
                .join(" "),
        );
        self.change(
            "Wi-Fi",
            match health["wifi_link"].as_bool() {
                Some(true) => "up",
                Some(false) => "down",
                None => "?",
            },
        );
        let mut mqtt = cgs1_appliance::mqtt_status(&health).to_owned();
        if mqtt == "disconnected" {
            let reason = known(
                health["mqtt"]["error"].as_str().unwrap_or(""),
                MQTT_ERRORS,
                "",
            );
            if !reason.is_empty() {
                mqtt.push(' ');
                mqtt.push_str(reason);
            }
        }
        self.change("MQTT", mqtt);
        let sync = |k: &str, allowed: &str, fallback: &'static str| {
            known(state[k].as_str().unwrap_or(""), allowed, fallback)
        };
        self.change(
            "clock",
            [
                if state["clock_trusted"] == true {
                    "trusted"
                } else {
                    "unconfirmed"
                },
                sync("time_sync", SYNC, "?"),
                sync("time_sync_source", "dhcp public", ""),
                sync("time_sync_error", CLOCK_ERRORS, ""),
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        );
        self.compensation(&health["compensation"]);
        Some(())
    }
    fn update(&mut self, raw: &str, now: u64) -> Vec<String> {
        if self.parse(raw, now).is_none() && self.different("usb", "waiting") {
            self.last.retain(|k, _| *k == "usb");
            self.progress.clear();
            self.lines
                .push("USB     waiting for Qingping and local API".into());
        }
        std::mem::take(&mut self.lines)
    }
}

fn open_log(directory: &Path) -> Result<(File, PathBuf)> {
    mkdir(directory)?;
    let stamp = jiff::Zoned::now()
        .strftime("local-air-%Y%m%d-%H%M%S-")
        .to_string();
    Ok(tempfile::Builder::new()
        .prefix(&stamp)
        .suffix(".log")
        .tempfile_in(directory)?
        .keep()?)
}

pub fn monitor(once: bool, metrics: bool) -> Result<bool> {
    let mut output = if once {
        None
    } else {
        let folder = if metrics { "metrics" } else { "logs" };
        let (file, path) = open_log(&Path::new(STATION).join("recordings").join(folder))?;
        println!("Log: {}", path.display());
        Some(file)
    };
    let mut monitor = Monitor::default();
    let mut previous = None;
    let start = Instant::now();
    loop {
        let tick = Instant::now();
        let (lines, ok) = if metrics {
            let current = metrics::read();
            let line = metrics::describe(current.as_ref(), previous.as_ref());
            previous = current;
            (vec![line], previous.is_some())
        } else {
            let raw = adb_timeout(&["shell", commands::LOG], 7).unwrap_or_default();
            let lines = monitor.update(&raw, start.elapsed().as_secs());
            (lines, monitor.last["usb"] != "waiting")
        };
        for line in lines {
            let entry = format!(
                "{} {line}",
                jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S")
            );
            if let Some(f) = &mut output {
                writeln!(f, "{entry}")?;
                f.flush()?
            }
            println!("{entry}");
        }
        if once {
            return Ok(ok);
        }
        sleep(if metrics {
            Duration::from_secs(60).saturating_sub(tick.elapsed())
        } else {
            Duration::from_secs(2)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    fn sample(health: Value, trace: &str) -> String {
        let mut h = json!({"simulated":false,"mqtt":null,"wifi_link":true});
        h.as_object_mut()
            .unwrap()
            .extend(health.as_object().unwrap().clone());
        let state = json!({"simulated":false,"source":"direct","time_sync":"unavailable","time_sync_error":"retry_wait","clock_trusted":true,"sensors":{"co2":{"status":"collecting","polls":123},"tvoc":{"status":"preparing"}}});
        let hash = "a".repeat(64);
        format!("abcdef\n{hash}\ncycle=121 page=Wifi(Password) mode=Active\n{h}\n{state}\nv1 {hash} 101\n{trace}")
    }
    /// The variants of `name` in a source of the panel, with their values.
    fn variants(file: &str, name: &str) -> Vec<String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../panel/src")
            .join(file);
        let source = fs::read_to_string(path).unwrap();
        let (_, body) = source.split_once(&format!("pub enum {name} {{\n")).unwrap();
        let (body, _) = body.split_once("\n}").unwrap();
        body.lines()
            .map(str::trim)
            .filter(|line| line.starts_with(|c: char| c.is_ascii_uppercase()))
            .map(|line| line.split(['(', ',']).next().unwrap().to_owned())
            .collect()
    }
    #[test]
    fn every_page_of_the_panel_is_known() {
        for (file, name) in [
            ("app/nav.rs", "Page"),
            ("app/wifi/mod.rs", "View"),
            ("app/mqtt/settings.rs", "View"),
            ("app/mqtt/settings.rs", "Field"),
            ("app/settings/reset.rs", "View"),
            ("app/settings/units.rs", "View"),
            ("app/settings/offset/mod.rs", "View"),
            ("app/settings/weather/mod.rs", "View"),
            ("app/settings/location/mod.rs", "View"),
            ("app/settings/datetime/mod.rs", "View"),
            ("app/settings/screen/options.rs", "View"),
            ("app/settings/about/diagnostics.rs", "Diagnostic"),
        ] {
            let found = variants(file, name);
            assert!(!found.is_empty(), "{file}");
            for page in found {
                assert_eq!(page_name(&page), page, "{name} in {file}");
            }
        }
        assert_eq!(page_name("Addon(0)"), "Addon(0)");
        assert_eq!(page_name("SaverOptions(Eyes)"), "SaverOptions(Eyes)");
        assert_eq!(
            page_name("SaverOptions(FullClock)"),
            "SaverOptions(FullClock)"
        );
        assert_eq!(page_name("SaverOptions(Grid)"), "SaverOptions(Grid)");
        assert_eq!(page_name("SaverOptions(Unknown)"), "?");
        assert_eq!(page_name("home-network"), "?");
    }
    #[test]
    fn deltas_and_stalls() {
        let mut m = Monitor::default();
        let raw = sample(json!({}), "");
        let start = m.update(&raw, 0).join("\n");
        for word in [
            "aaaaaaaa",
            "Wifi(Password)",
            "collecting",
            "retry_wait",
            "off",
        ] {
            assert!(start.contains(word))
        }
        assert!(m.update(&raw, 2).is_empty());
        let change = m
            .update(
                &sample(
                    json!({"mqtt":{"connected":false,"error":"tcp_refused"}}),
                    "",
                ),
                4,
            )
            .join("\n");
        assert!(change.contains("tcp_refused") && !change.contains("collecting"));
        assert!(m.update(&raw, 13).join("\n").contains("stalled"));
        assert!(m.update(&raw, 15).is_empty());
        assert!(m
            .update(&raw.replace("123", "126"), 17)
            .join("\n")
            .contains("resumed"));
        assert!(m.update("", 19).join("\n").contains("waiting"));
        assert!(m.update("", 20).is_empty());
        assert!(m.update(&raw, 22).join("\n").contains("collecting"));
        for (version, expected) in [("-", "pending"), ("base", "Wifi(Password)")] {
            assert!(m
                .update(&raw.replace(&"a".repeat(64), version), 23)
                .join("\n")
                .contains(expected))
        }
    }
    #[test]
    fn untrusted_inputs_are_never_printed() {
        let mut m = Monitor::default();
        let raw=sample(json!({"mqtt":{"connected":false,"error":"PRIVATE","report_token":987654321},"ssid":"PRIVATE","compensation":{"humidity_status":"PRIVATE","heat":{"raw":"PRIVATE"}}}),"1 12 PRIVATE Active PRIVATE 24h 0 off").replace("Password","PRIVATE").replace("collecting","PRIVATE");
        let output = m.update(&raw, 0).join("\n");
        for word in ["PRIVATE", "987654321", "TVOC", "heat"] {
            assert!(!output.contains(word))
        }
        assert!(!m.update("PRIVATE", 4).join("\n").contains("PRIVATE"));
    }
    #[test]
    fn compensation_changes() {
        let mut m = Monitor::default();
        let tick = |m: &mut Monitor, c: &Value| {
            m.update(&sample(json!({"compensation":c}), ""), 0)
                .join("\n")
        };
        let mut c = json!({"humidity_status":"waiting","humidity_failures":0,"heat":null,"heat_restored_after_s":18});
        let first = tick(&mut m, &c);
        assert!(first.contains("waiting for humidity") && !first.contains("heat"));
        c["humidity_status"] = json!("written");
        c["humidity_mg_m3"] = json!(12000);
        c["heat"] = json!({});
        let next = tick(&mut m, &c);
        assert!(
            next.contains("humidity written (12000 mg/m³ attempted)")
                && next.contains("restored after 18s")
        );
        c["humidity_mg_m3"] = json!(12001);
        assert!(tick(&mut m, &c).is_empty());
        c["humidity_failures"] = json!(1);
        assert_eq!(tick(&mut m, &c), "TVOC    compensation write failures=1");
        c["humidity_status"] = json!("write_failed");
        assert!(tick(&mut m, &c).contains("humidity write failed (12001 mg/m³ attempted)"));
        let mut m = Monitor::default();
        c["heat_restored_after_s"] = json!(1800);
        assert!(!tick(&mut m, &c).contains("heat"));
        c["heat_restored_after_s"] = Value::Null;
        assert!(tick(&mut m, &c).contains("cold start"));
        assert!(tick(&mut m, &c).is_empty());
    }
    #[test]
    fn events_restart_skip_and_stale_trace() {
        let mut m = Monitor::default();
        let raw = sample(json!({}), "1 13 Sensors Active co2 24h 0 off");
        assert!(m.update(&raw, 0).join("\n").contains("Sensors"));
        m.update("", 3);
        let next=format!("{raw}\n18 252 History Active poa 30d 0 enabled\n19 401 Broker(Input(Host)) Active co2 24h 1 pending");
        let output = m.update(&next, 5).join("\n");
        for key in [
            "missed 16 events",
            "poa 30d",
            "web=pending",
            "Broker(Input(Host))",
            "save_error",
        ] {
            assert!(output.contains(key))
        }
        assert!(!output.contains("Sensors"));
        assert!(m.update(&next, 6).is_empty());
        assert!(m
            .update(&raw.replace("101", "102"), 7)
            .join("\n")
            .contains("Sensors"));
        assert!(!m
            .update(&raw.replacen(&"a".repeat(64), &"b".repeat(64), 1), 8)
            .join("\n")
            .contains("Sensors"));
    }
    #[test]
    fn private_log_and_rollover() -> Result<()> {
        let d = tempfile::tempdir()?;
        let (mut f, path) = open_log(d.path())?;
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
        let mut m = Monitor::default();
        for n in 1..=40 {
            let raw = sample(
                json!({"mqtt":{"connected":true,"report_token":123456789}}),
                &format!("{n} {n} History Active co2 24h 0 off"),
            );
            for line in m.update(&raw, n) {
                writeln!(f, "{line}")?;
            }
        }
        assert_ne!(open_log(d.path())?.1, path);
        let s = fs::read_to_string(path)?;
        assert_eq!(s.matches("History Active co2 24h").count(), 40);
        assert!(!s.contains("123456789"));
        Ok(())
    }
}
