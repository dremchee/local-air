//! Bounded outbound MQTT sessions. Simulation and hardware have separate identities.
use crate::simulation::{Reading, Snapshot};
use failure::Failure;
use mqtt_profile::report::{Endpoint, Outcome, Request};
use rumqttc::{
    AsyncClient, ClientError, Event, Incoming, LastWill, MqttOptions, Outgoing, QoS,
    SubscribeReasonCode,
};
use serde_json::{json, Value};
use std::{
    io,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

mod discovery;
mod failure;
mod qingping;
const TICK: Duration = Duration::from_millis(100);
const ACK_TIMEOUT: Duration = Duration::from_secs(3);
const REPORT_RETRY: Duration = Duration::from_secs(2);
const KEYS: [&str; 5] = ["co2", "pm25", "temperature", "humidity", "tvoc"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum SessionStatus {
    Idle,
    Connected,
    Failed(Failure),
}

pub struct Link {
    id: String,
    physical: bool,
    host: std::net::Ipv4Addr,
    credentials: Option<(String, String)>,
    port: u16,
    ha_discovery: bool,
    qingping: Option<String>,
    session_status: Mutex<SessionStatus>,
    report_dir: Option<std::path::PathBuf>,
    profile: Option<mqtt_profile::ProfileFile>,
    report_token: AtomicU64,
}

impl Link {
    pub fn new(port: u16, suffix: &str, ha_discovery: bool) -> Result<Self, &'static str> {
        if port == 0
            || suffix.is_empty()
            || suffix.len() > 24
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err("expected nonzero MQTT port and 1..24 lowercase letters, digits or underscores for --mqtt-id");
        }
        Ok(Self {
            id: format!("local_air_sim_{suffix}"),
            physical: false,
            host: std::net::Ipv4Addr::LOCALHOST,
            credentials: None,
            port,
            ha_discovery,
            qingping: None,
            session_status: Mutex::new(SessionStatus::Idle),
            report_dir: None,
            profile: None,
            report_token: AtomicU64::new(0),
        })
    }

    pub fn station(
        host: std::net::Ipv4Addr,
        port: u16,
        suffix: &str,
        ha: bool,
        credentials: Option<(String, String)>,
    ) -> Result<Self, &'static str> {
        if !(host.is_loopback() || host.is_private()) {
            return Err("use a loopback or private broker address");
        }
        if suffix.starts_with("sim_") {
            return Err("reserved simulation ID");
        }
        let mut link = Self::new(port, suffix, ha)?;
        link.physical = true;
        link.id = format!("local_air_{suffix}");
        link.host = host;
        link.credentials = credentials;
        Ok(link)
    }
    pub fn watch_profile(&mut self, file: mqtt_profile::ProfileFile) {
        self.profile = Some(file);
    }

    fn current(&self) -> bool {
        self.profile.as_ref().is_none_or(|file| file.current())
    }

    pub fn enable_panel_reports(&mut self, dir: &std::path::Path) {
        if self.physical {
            self.report_dir = Some(dir.to_owned());
        }
    }

    pub fn health(&self) -> Value {
        let session = *self.session_status.lock().unwrap();
        let connected = session == SessionStatus::Connected;
        let mut status = json!({"id": self.id, "port":self.port, "ha_discovery":self.ha_discovery, "connected": connected});
        if let SessionStatus::Failed(failure) = session {
            status["error"] = json!(failure);
        }
        if self.qingping.is_some() {
            status["format"] = json!(mqtt_profile::Format::Qingping);
        }
        let token = self.report_token.load(Ordering::Relaxed);
        if connected && token != 0 {
            status["report_token"] = json!(token);
        }
        status
    }

    fn root(&self) -> String {
        if self.physical {
            format!("local-air/device/{}", self.id)
        } else {
            format!("local-air/sim/{}", self.id)
        }
    }
}

// None until the first publication, then Some(None) for an unavailable channel
// or Some(Some(t)) for the actual sample time. Errors never refresh that time.
#[derive(Default)]
struct Sent([Option<Option<u64>>; 5]);

fn sample(now: u64, r: Reading) -> Option<(u64, f32)> {
    let time = r.sampled_ms?;
    // A held UART frame keeps its UTC timestamp even if Linux adjusts its
    // clock. Use the same elapsed age as HTTP. A date is still mandatory,
    // and a future sample cannot be published, even with a plausible age.
    let elapsed = now.checked_sub(time)?;
    let value = r.fresh_value(Some(r.age_ms.unwrap_or(elapsed)))?;
    Some((time, value))
}

pub struct Frame {
    pub now_ms: u64,
    pub sensors: crate::simulation::Sensors,
    pub scenario: Option<crate::simulation::Scenario>,
}
impl From<Snapshot> for Frame {
    fn from(s: Snapshot) -> Self {
        Self {
            now_ms: s.now_ms,
            sensors: s.sensors,
            scenario: Some(s.scenario),
        }
    }
}

#[derive(serde::Serialize)]
struct Measurement {
    simulated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    scenario: Option<crate::simulation::Scenario>,
    sampled_ms: u64,
    unit: &'static str,
    value: f32,
}

#[derive(PartialEq, Eq)]
enum Batch {
    Tick,
    Announce,
    Report,
}

impl Sent {
    // Announce online only after enqueuing the configuration, channel
    // availability and fresh values. A full queue ends this session.
    fn publish(
        &mut self,
        link: &Link,
        client: &AsyncClient,
        frame: Frame,
        batch: Batch,
    ) -> Result<(usize, bool), ClientError> {
        if let Some(mac) = &link.qingping {
            return self.publish_qingping(mac, client, frame, batch);
        }
        let announce = batch == Batch::Announce;
        let manual = batch == Batch::Report;
        let mut has_values = false;
        let mut receipts = 0;
        if announce && link.ha_discovery {
            for i in 0..KEYS.len() {
                let (topic, json) = link.discovery(i);
                client.try_publish(topic, QoS::AtLeastOnce, true, json.to_string())?;
                receipts += 1;
            }
            *self = Self::default();
        }
        self.update(link, frame, manual, |topic, retain, payload| {
            has_values |= !retain;
            let qos = if retain || manual {
                receipts += 1;
                QoS::AtLeastOnce
            } else {
                QoS::AtMostOnce
            };
            client.try_publish(topic, qos, retain, payload)
        })?;
        if announce {
            let topic = format!("{}/availability", link.root());
            client.try_publish(topic, QoS::AtLeastOnce, true, "online")?;
            receipts += 1;
        }
        Ok((receipts, has_values))
    }

    fn update(
        &mut self,
        link: &Link,
        snapshot: impl Into<Frame>,
        manual: bool,
        mut publish: impl FnMut(String, bool, Vec<u8>) -> Result<(), ClientError>,
    ) -> Result<(), ClientError> {
        let snapshot = snapshot.into();
        if link.physical == snapshot.scenario.is_some() {
            return Ok(());
        }
        let s = snapshot.sensors;
        let root = link.root();
        for (index, reading) in [s.co2, s.pm25, s.temperature, s.humidity, s.tvoc]
            .into_iter()
            .enumerate()
        {
            let current = sample(snapshot.now_ms, reading);
            let stamp = current.map(|(t, _)| t);
            let previous = self.0[index];
            if previous == Some(stamp) && !(manual && current.is_some()) {
                continue;
            }
            let key = KEYS[index];
            if previous.map(|v| v.is_some()) != Some(current.is_some()) {
                let status = if current.is_some() {
                    "online"
                } else {
                    "offline"
                };
                publish(
                    format!("{root}/{key}/availability"),
                    true,
                    status.as_bytes().to_vec(),
                )?;
            }
            if let Some((sampled_ms, value)) = current {
                let payload = Measurement {
                    simulated: snapshot.scenario.is_some(),
                    scenario: snapshot.scenario,
                    sampled_ms,
                    unit: reading.unit,
                    value,
                };
                publish(
                    format!("{root}/{key}/state"),
                    false,
                    serde_json::to_vec(&payload).unwrap(),
                )?;
            }
            self.0[index] = Some(stamp);
        }
        Ok(())
    }
}

pub struct Worker {
    stop: mpsc::Sender<()>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub fn is_finished(&self) -> bool {
        self.handle
            .as_ref()
            .is_none_or(thread::JoinHandle::is_finished)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Link {
    pub fn start<T: Into<Frame>>(
        self: Arc<Self>,
        source: impl Fn() -> T + Send + 'static,
    ) -> io::Result<Worker> {
        let latest = move || source().into();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (stop, rx) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("mqtt-publisher".into())
            .spawn(move || {
                loop {
                    let first = latest();
                    if first.scenario.is_some() == self.physical {
                        return;
                    }
                    if !self.physical || first.sensors.co2.polls > 0 {
                        break;
                    }
                    if rx.recv_timeout(Duration::from_millis(100))
                        != Err(mpsc::RecvTimeoutError::Timeout)
                    {
                        return;
                    }
                }
                let mut delay = 1;
                while self.current() {
                    let result = runtime.block_on(self.session(&latest, &rx));
                    let status = result.map_or_else(SessionStatus::Failed, |_| SessionStatus::Idle);
                    let previous =
                        std::mem::replace(&mut *self.session_status.lock().unwrap(), status);
                    self.report_token.store(0, Ordering::Relaxed);
                    if result.is_ok() {
                        break;
                    }
                    if previous == SessionStatus::Connected {
                        delay = 1;
                    }
                    if rx.recv_timeout(Duration::from_secs(delay))
                        != Err(mpsc::RecvTimeoutError::Timeout)
                    {
                        break;
                    }
                    delay = (delay * 2).min(8);
                }
            })?;
        Ok(Worker {
            stop,
            handle: Some(handle),
        })
    }

    async fn session(
        &self,
        latest: &impl Fn() -> Frame,
        stop: &mpsc::Receiver<()>,
    ) -> Result<(), Failure> {
        // Recreate both the transport and its bounded queue on reconnect.
        // Never replay measurements queued before the outage.
        let availability = format!("{}/availability", self.root());
        let mut options = MqttOptions::new(&self.id, self.host.to_string(), self.port);
        if let Some((user, pass)) = &self.credentials {
            options.set_credentials(user, pass);
        }
        options
            .set_keep_alive(Duration::from_secs(5))
            .set_clean_session(true);
        if self.qingping.is_none() {
            options.set_last_will(LastWill::new(
                &availability,
                "offline",
                QoS::AtLeastOnce,
                true,
            ));
        }
        let (client, mut connection) = AsyncClient::new(options, 64);
        let mut sent = Sent::default();
        let mut connack_received = false;
        let mut ready = false;
        let mut announce = false;
        let mut next = Instant::now();
        let mut deadline = next + ACK_TIMEOUT;
        // rumqttc checks packet identifiers. Only one batch of QoS 1
        // publications may be in flight, so each PUBACK belongs to that
        // batch. QoS 0 samples are always taken from the latest frame.
        let mut pending = 0usize;
        let mut closing = None;
        let mut endpoint = None::<Endpoint>;
        let mut retry_report = None;
        let bind_report = |retry: &mut Option<Instant>| {
            let dir = self.report_dir.as_deref()?;
            match Endpoint::bind(dir) {
                Ok(socket) => {
                    *retry = None;
                    self.report_token.store(socket.token(), Ordering::Release);
                    Some(socket)
                }
                Err(_) => {
                    *retry = Some(Instant::now() + REPORT_RETRY);
                    None
                }
            }
        };
        let mut report = None::<Request>;
        loop {
            // Keep the *same* I/O operation alive across publication ticks.
            // Dropping poll() before CONNACK tears down the in-flight socket.
            let mut poll = std::pin::pin!(connection.poll());
            let event = loop {
                // The profile monitor polls every two seconds. Check the
                // exact saved file after taking the sample and any LCD
                // request, before queueing this batch on the old connection.
                let due = closing.is_none() && ready && pending == 0 && Instant::now() >= next;
                let batch = due.then(|| {
                    let kind = if announce {
                        Batch::Announce
                    } else if let Some(request) = endpoint.as_ref().and_then(Endpoint::take) {
                        report = Some(request);
                        Batch::Report
                    } else {
                        Batch::Tick
                    };
                    (kind, latest())
                });
                if closing.is_none() && (stop.try_recv().is_ok() || (due && !self.current())) {
                    *self.session_status.lock().unwrap() = SessionStatus::Idle;
                    self.report_token.store(0, Ordering::Relaxed);
                    drop(endpoint.take());
                    drop(report.take());
                    if !ready {
                        return Ok(());
                    }
                    if self.qingping.is_none() {
                        client
                            .try_publish(&availability, QoS::AtLeastOnce, true, "offline")
                            .map_err(|_| Failure::RequestFailed)?;
                        pending += 1;
                    } else if pending == 0 {
                        client
                            .try_disconnect()
                            .map_err(|_| Failure::RequestFailed)?;
                    }
                    closing = Some(Instant::now() + Duration::from_millis(500));
                }
                let now = Instant::now();
                if let Some(end) = closing {
                    if now >= end {
                        return Ok(());
                    }
                } else if (!ready || pending != 0) && now >= deadline {
                    return Err(if pending != 0 {
                        Failure::PubackTimeout
                    } else if connack_received {
                        Failure::SubackTimeout
                    } else {
                        Failure::ConnectTimeout
                    });
                } else if let Some((kind, frame)) = batch {
                    // Retry local IPC only on a current, acknowledged session.
                    // A missing panel directory must not interrupt telemetry.
                    if retry_report.is_some_and(|at| now >= at) {
                        endpoint = bind_report(&mut retry_report);
                    }
                    let (receipts, has_values) = sent
                        .publish(self, &client, frame, kind)
                        .map_err(|_| Failure::RequestFailed)?;
                    pending = receipts;
                    if !has_values {
                        if let Some(request) = report.take() {
                            request.finish(Outcome::Empty);
                        }
                    }
                    deadline = now + ACK_TIMEOUT;
                    announce = false;
                    next = Instant::now() + TICK;
                }

                if let Ok(result) = tokio::time::timeout(TICK, &mut poll).await {
                    break result;
                }
            };
            if matches!(event, Ok(Event::Incoming(Incoming::PubAck(_)))) {
                pending = pending.checked_sub(1).ok_or(Failure::ProtocolError)?;
                if pending == 0 {
                    if closing.is_some() {
                        // Without an offline receipt the bounded timeout above
                        // drops TCP without DISCONNECT, leaving the will armed.
                        if client.try_disconnect().is_err() {
                            return Ok(());
                        }
                    } else {
                        if let Some(request) = report.take() {
                            request.finish(Outcome::Sent);
                        }
                        let connected =
                            *self.session_status.lock().unwrap() == SessionStatus::Connected;
                        if !connected && self.current() {
                            // Expose an address only after the broker has
                            // acknowledged the first complete announcement.
                            endpoint = bind_report(&mut retry_report);
                            *self.session_status.lock().unwrap() = SessionStatus::Connected;
                        }
                    }
                }
                continue;
            }
            if closing.is_some() {
                if matches!(event, Ok(Event::Outgoing(Outgoing::Disconnect)) | Err(_)) {
                    return Ok(());
                }
                continue;
            }
            match event? {
                Event::Incoming(Incoming::ConnAck(_)) => {
                    connack_received = true;
                    if self.ha_discovery {
                        client
                            .try_subscribe(discovery::BIRTH, QoS::AtLeastOnce)
                            .map_err(|_| Failure::RequestFailed)?;
                    } else {
                        ready = true;
                        announce = true;
                    }
                }
                Event::Incoming(Incoming::SubAck(ack)) => {
                    if !matches!(
                        ack.return_codes.as_slice(),
                        [SubscribeReasonCode::Success(_)]
                    ) {
                        return Err(Failure::BrokerRejected);
                    }
                    ready = true;
                    announce = true;
                }
                Event::Incoming(Incoming::Publish(p))
                    if self.ha_discovery
                        // SUBACK already triggers an announcement. A retained
                        // status replays the previous birth on subscription.
                        && !p.retain
                        && p.topic == discovery::BIRTH
                        && p.payload.as_ref() == b"online" =>
                {
                    announce = true
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{Scenario, Simulation, Status};

    fn collect(sent: &mut Sent, snapshot: Snapshot) -> Vec<(String, bool, String)> {
        let mut messages = Vec::new();
        sent.update(
            &Link::new(1883, "test", false).unwrap(),
            snapshot,
            false,
            |topic, retain, data| {
                messages.push((topic, retain, String::from_utf8(data).unwrap()));
                Ok(())
            },
        )
        .unwrap();
        messages
    }

    #[test]
    fn live_values_without_confirmed_time_go_offline_until_a_dated_sample() {
        let link =
            Link::station(std::net::Ipv4Addr::LOCALHOST, 1883, "clock", false, None).unwrap();
        let mut sent = Sent::default();
        let mut send = |at, sampled| {
            let mut s = crate::live::Feed::default().snapshot();
            s.now_ms = at;
            s.clock_trusted = sampled;
            let co2 = &mut s.sensors.co2;
            co2.value = Some(745.);
            co2.status = Status::Collecting;
            co2.sampled_ms = sampled.then_some(at);
            let mut messages = Vec::new();
            sent.update(&link, s, false, |topic, retained, payload| {
                if topic.contains("/co2/") {
                    let value = if retained {
                        assert!(topic.ends_with("/availability"));
                        String::from_utf8(payload).unwrap()
                    } else {
                        assert!(topic.ends_with("/state"));
                        serde_json::from_slice::<Value>(&payload).unwrap()["sampled_ms"].to_string()
                    };
                    messages.push(value);
                }
                Ok(())
            })
            .unwrap();
            messages
        };
        assert_eq!(send(10000, true), ["online", "10000"]);
        assert_eq!(send(12000, false), ["offline"]);
        assert!(send(14000, false).is_empty());
        assert_eq!(send(16000, true), ["online", "16000"]);
    }

    #[test]
    fn pm_availability_uses_elapsed_age_across_clock_steps_and_reconnect() {
        let link = Link::station(std::net::Ipv4Addr::LOCALHOST, 1883, "age", false, None).unwrap();
        let mut frame = crate::live::Feed::default().snapshot();
        frame.clock_available = true;
        frame.clock_trusted = true;
        let pm = &mut frame.sensors.pm25;
        pm.status = Status::Collecting;
        pm.powered = true;
        pm.value = Some(8.5);
        pm.error = Some("checksum");
        pm.sampled_ms = Some(10000);
        let mut publish = |sent: &mut Sent, now, age, manual| {
            frame.now_ms = now;
            frame.sensors.pm25.age_ms = Some(age);
            let mut messages = Vec::new();
            sent.update(&link, frame, manual, |topic, retain, bytes| {
                if topic.contains("/pm25/") {
                    let msg = if retain {
                        assert!(topic.ends_with("/availability"));
                        String::from_utf8(bytes).unwrap()
                    } else {
                        assert!(topic.ends_with("/state"));
                        let data: Value = serde_json::from_slice(&bytes).unwrap();
                        assert_eq!(data["value"], 8.5);
                        data["sampled_ms"].to_string()
                    };
                    messages.push(msg);
                }
                Ok(())
            })
            .unwrap();
            messages
        };
        let mut sent = Sent::default();
        assert_eq!(publish(&mut sent, 10000, 0, false), ["online", "10000"]);
        assert!(publish(&mut sent, 16000, 5500, false).is_empty());
        assert_eq!(publish(&mut sent, 16001, 5501, true), ["10000"]);
        let mut resumed = Sent::default();
        assert_eq!(
            publish(&mut resumed, 16499, 5999, false),
            ["online", "10000"]
        );
        assert_eq!(publish(&mut resumed, 16500, 6000, true), ["offline"]);
        // A backwards adjustment cannot keep an expired sample alive.
        assert_eq!(
            publish(&mut Sent::default(), 15500, 6000, false),
            ["offline"]
        );
        assert_eq!(publish(&mut Sent::default(), 9999, 100, false), ["offline"]);
    }

    #[test]
    fn hardware_id_and_topics_are_disjoint_and_simulation_cannot_leak() {
        let host = std::net::Ipv4Addr::LOCALHOST;
        assert!(Link::station(host, 1883, "sim_lab", true, None).is_err());
        let link = Link::station(
            host,
            1883,
            "lab",
            true,
            Some(("user".into(), "secret".into())),
        )
        .unwrap();
        let mut sent = Sent::default();
        let mut sim = Simulation::new(Scenario::Warm, false);
        let s = sim.advance_to(10000);
        sent.update(&link, s, false, |_, _, _| panic!("simulated publication"))
            .unwrap();
        let mut data = Frame::from(s);
        data.scenario = None;
        let mut published = false;
        sent.update(&link, data, false, |topic, retain, payload| {
            assert!(topic.starts_with("local-air/device/local_air_lab/"));
            if !retain {
                let msg: Value = serde_json::from_slice(&payload).unwrap();
                assert_eq!(msg["simulated"], false);
                assert!(msg.get("scenario").is_none());
                published = true;
            }
            Ok(())
        })
        .unwrap();
        assert!(published);
        assert!(!link.health().to_string().contains("secret"));
        assert_eq!(link.discovery(0).1["unique_id"], "local_air_lab_co2");
    }

    #[test]
    fn disabled_pm_and_warming_tvoc_have_no_numeric_state() {
        let mut sim = Simulation::new(Scenario::Cold, false);
        let mut sent = Sent::default();
        let first = collect(&mut sent, sim.advance_to(0));
        assert_eq!(first.len(), 5);
        assert!(first
            .iter()
            .all(|(_, retain, data)| *retain && data == "offline"));
        let now = sim.advance_to(3000);
        let next = collect(&mut sent, now);
        assert_eq!(next.len(), 6);
        for (topic, retain, data) in next {
            assert!(!topic.contains("/pm25/") && !topic.contains("/tvoc/"));
            if topic.ends_with("/state") {
                assert!(!retain);
                let body: Value = serde_json::from_str(&data).unwrap();
                assert_eq!(body["simulated"], true);
                assert!(body["sampled_ms"].is_number());
            } else {
                assert!(retain && data == "online");
            }
        }
        assert!(collect(&mut sent, now).is_empty());
    }

    #[test]
    fn reset_replay_only_republishes_after_a_fresh_measurement() {
        let mut sim = Simulation::new(Scenario::Reset, true);
        let mut sent = Sent::default();
        let mut messages = |time, channel: &str| {
            collect(&mut sent, sim.advance_to(time))
                .into_iter()
                .filter(|(topic, _, _)| topic.contains(channel))
                .map(|(_, _, message)| message)
                .collect::<Vec<_>>()
        };
        assert_eq!(messages(0, "/co2/")[0], "online");
        assert_eq!(messages(30_000, "/co2/"), ["offline"]);
        assert!(messages(282_200, "/co2/").is_empty());
        let back = messages(330_000, "/co2/");
        assert_eq!(back[0], "online");
        assert_eq!(
            serde_json::from_str::<Value>(&back[1]).unwrap()["sampled_ms"],
            330_000
        );
        assert_eq!(messages(400_000, "/tvoc/"), ["offline"]);
        assert!(messages(14_800_000, "/tvoc/").is_empty());
        let back = messages(18_400_000, "/tvoc/");
        assert_eq!(back[0], "online");
        assert_eq!(
            serde_json::from_str::<Value>(&back[1]).unwrap()["sampled_ms"],
            18_400_000
        );
    }

    #[test]
    fn crc_does_not_refresh_a_sample_and_recovery_restores_only_live_data() {
        let mut sim = Simulation::new(Scenario::Faults, true);
        let mut sent = Sent::default();
        let mut co2 = |time| {
            collect(&mut sent, sim.advance_to(time))
                .into_iter()
                .filter(|(topic, _, _)| topic.contains("/co2/"))
                .collect::<Vec<_>>()
        };
        assert_eq!(co2(2100).len(), 2);
        assert!(co2(4200).is_empty());
        let stale = co2(8400);
        assert_eq!(stale.len(), 1);
        assert!(stale[0].1 && stale[0].2 == "offline");
        assert!(co2(14700).is_empty());
        let back = co2(16800);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].2, "online");
        let body: Value = serde_json::from_str(&back[1].2).unwrap();
        assert_eq!(body["sampled_ms"], 16800);
    }
}
