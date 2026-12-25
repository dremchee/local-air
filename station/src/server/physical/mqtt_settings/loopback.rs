use super::{tests, Monitor, POLL_INTERVAL};
use air_service::{
    live::Feed,
    model::Status,
    mqtt::Link,
    simulation::{Scenario, Simulation},
};
use bytes::BytesMut;
use mqtt_profile::Profile;
use rumqttc::{ConnAck, ConnectReturnCode, Packet, PubAck, QoS};
use serde_json::{json, Value};
use std::{
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    sync::{atomic::AtomicU16, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

struct Broker {
    stream: TcpStream,
    input: BytesMut,
    login: Option<(String, String)>,
}

impl Broker {
    fn accept(listener: &TcpListener, id: &str) -> Self {
        let deadline = Instant::now() + Duration::from_secs(8);
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "no connection for {id}");
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("accept {id}: {e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(6)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut broker = Self {
            stream,
            input: BytesMut::new(),
            login: None,
        };
        let Some(Packet::Connect(connect)) = broker.receive() else {
            panic!("expected CONNECT for {id}");
        };
        assert_eq!(connect.client_id, id);
        broker.login = connect.login.map(|l| (l.username, l.password));
        if id == "local_air_compat" {
            assert!(connect.last_will.is_none());
        }
        broker
    }

    fn send(&mut self, packet: Packet) {
        let mut bytes = BytesMut::new();
        packet.write(&mut bytes, 8192).unwrap();
        self.stream.write_all(&bytes).unwrap();
    }

    fn receive(&mut self) -> Option<Packet> {
        let mut buffer = [0; 4096];
        loop {
            match Packet::read(&mut self.input, 8192) {
                Ok(packet) => return Some(packet),
                Err(rumqttc::mqttbytes::Error::InsufficientBytes(_)) => {
                    let size = self.stream.read(&mut buffer).unwrap();
                    if size == 0 {
                        assert!(self.input.is_empty(), "truncated MQTT packet");
                        return None;
                    }
                    self.input.extend_from_slice(&buffer[..size]);
                }
                Err(e) => panic!("invalid MQTT packet: {e:?}"),
            }
        }
    }

    fn acknowledge_connect(&mut self) {
        self.send(Packet::ConnAck(ConnAck::new(
            ConnectReturnCode::Success,
            false,
        )));
    }

    fn expect_reading(&mut self, id: &str, sampled_ms: u64, ppm: f32) {
        let root = format!("local-air/device/{id}");
        let mut state = None;
        let mut pm_offline = false;
        loop {
            let Some(Packet::Publish(message)) = self.receive() else {
                panic!("expected initial {id} publication");
            };
            assert!(message.topic.starts_with(&format!("{root}/")));
            if message.qos == QoS::AtLeastOnce {
                self.send(Packet::PubAck(PubAck::new(message.pkid)));
            }
            if message.topic == format!("{root}/availability") {
                assert!(message.retain);
                assert_eq!(message.payload.as_ref(), b"online");
                break;
            }
            if message.topic == format!("{root}/pm25/availability") {
                assert!(message.retain);
                assert_eq!(message.payload.as_ref(), b"offline");
                pm_offline = true;
            }
            if message.topic.ends_with("/state") {
                assert_eq!(message.topic, format!("{root}/co2/state"));
                assert!(!message.retain);
                assert_eq!(message.qos, QoS::AtMostOnce);
                let reading: Value = serde_json::from_slice(&message.payload).unwrap();
                assert!(
                    state.replace(reading).is_none(),
                    "duplicate reading from {id}"
                );
            }
        }
        assert!(pm_offline);
        assert_eq!(
            state.unwrap(),
            json!({"simulated":false,"sampled_ms":sampled_ms,"value":ppm,"unit":"ppm"})
        );
    }

    fn expect_disconnect(mut self, id: &str, acknowledge: bool) {
        let Some(Packet::Publish(offline)) = self.receive() else {
            panic!("expected offline publication from {id}");
        };
        assert_eq!(offline.topic, format!("local-air/device/{id}/availability"));
        assert_eq!(offline.payload.as_ref(), b"offline");
        assert_eq!(offline.qos, QoS::AtLeastOnce);
        assert!(offline.retain);
        if acknowledge {
            self.send(Packet::PubAck(PubAck::new(offline.pkid)));
            assert!(matches!(self.receive(), Some(Packet::Disconnect)));
        }
        // A missing PUBACK must leave the broker's Last Will armed.
        assert!(self.receive().is_none(), "socket for {id} stayed open");
    }
}

fn listener() -> TcpListener {
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    listener
}

fn assert_no_connection(listener: &TcpListener) {
    assert!(matches!(listener.accept(), Err(e) if e.kind() == ErrorKind::WouldBlock));
}

fn wait_online(link: &Link) {
    let end = Instant::now() + Duration::from_secs(2);
    while link.health()["connected"] != true {
        assert!(Instant::now() < end, "profile not acknowledged");
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_error(link: &Link, code: &str) -> Value {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        let health = link.health();
        if health["error"] == code {
            assert_eq!(health["connected"], false);
            return health;
        }
        assert!(
            Instant::now() < end,
            "expected MQTT error {code}, got {}",
            health["error"]
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn mqtt_health_reports_tcp_refusal_on_loopback() {
    let endpoint = listener();
    let link =
        Arc::new(Link::new(endpoint.local_addr().unwrap().port(), "refusal", false).unwrap());
    let snapshot = Simulation::new(Scenario::Warm, false).advance_to(0);
    assert!(link.health().get("error").is_none());
    drop(endpoint);
    let _worker = link.clone().start(move || snapshot).unwrap();
    wait_error(&link, "tcp_refused");
}

#[test]
fn mqtt_health_reports_auth_rejection_recovery_and_connection_loss() {
    const ID: &str = "local_air_diagnostics";
    const TIME: u64 = 1_797_336_000_000;
    let endpoint = listener();
    let port = endpoint.local_addr().unwrap().port();
    let mut snapshot = Feed::default().snapshot();
    snapshot.now_ms = TIME;
    let co2 = &mut snapshot.sensors.co2;
    co2.polls = 1;
    co2.status = Status::Collecting;
    co2.sampled_ms = Some(TIME);
    co2.value = Some(617.);
    for rejection in [
        ConnectReturnCode::BadUserNamePassword,
        ConnectReturnCode::NotAuthorized,
    ] {
        let link = Arc::new(
            Link::station(
                Ipv4Addr::LOCALHOST,
                port,
                "diagnostics",
                false,
                Some(("broker_user".into(), "broker_secret".into())),
            )
            .unwrap(),
        );
        let _worker = link.clone().start(move || snapshot).unwrap();
        let mut broker = Broker::accept(&endpoint, ID);
        broker.send(Packet::ConnAck(ConnAck::new(rejection, false)));
        assert!(broker.receive().is_none());
        assert_eq!(
            wait_error(&link, "auth_rejected"),
            json!({"id": ID, "port": port, "ha_discovery": false, "connected": false, "error": "auth_rejected"})
        );

        let mut recovered = Broker::accept(&endpoint, ID);
        recovered.acknowledge_connect();
        recovered.expect_reading(ID, TIME, 617.);
        wait_online(&link);
        assert!(link.health().get("error").is_none());

        drop(recovered);
        wait_error(&link, "connection_lost");
    }
}

#[test]
fn applies_profile_changes_over_ipv4_loopback() {
    let dir = tests::TestDir::new();
    let status = Arc::new(tests::status());
    let first = listener();
    let second = listener();
    let mut profile = Profile {
        revision: 1,
        port: first.local_addr().unwrap().port(),
        suffix: "first".into(),
        ..Profile::default()
    };
    profile.save(&dir.0).unwrap();

    let origin = Instant::now();
    let now = move || 1_797_336_000_000 + origin.elapsed().as_millis() as u64;
    let sample = Arc::new(Mutex::new((0, 0.)));
    let set_sample = |ppm| {
        let sampled_ms = now();
        *sample.lock().unwrap() = (sampled_ms, ppm);
        sampled_ms
    };
    let read = sample.clone();
    let source = Feed::default();
    let monitor = Monitor::start(
        dir.0.clone(),
        Ipv4Addr::LOCALHOST,
        Arc::new(AtomicU16::new(1)),
        Arc::new(move || {
            let (sampled_ms, ppm) = *read.lock().unwrap();
            let mut snapshot = source.snapshot();
            snapshot.now_ms = now();
            snapshot.clock_available = true;
            snapshot.clock_trusted = true;
            let co2 = &mut snapshot.sensors.co2;
            co2.polls = 1;
            co2.sampled_ms = Some(sampled_ms);
            co2.value = Some(ppm);
            co2.status = Status::Collecting;
            snapshot.into()
        }),
        status.clone(),
        None,
    )
    .unwrap();
    let wait_for = |revision| {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            let current = status.lock().unwrap().clone();
            if current.revision == revision {
                assert_eq!(current.profile, super::ProfileState::Ready);
                break current.link;
            }
            assert!(
                Instant::now() < deadline,
                "revision {revision} was not applied"
            );
            thread::sleep(Duration::from_millis(10));
        }
    };

    assert!(wait_for(1).is_none());
    assert_no_connection(&first);
    assert_no_connection(&second);

    profile.enabled = true;
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    let mut first_session = Broker::accept(&first, "local_air_first");
    // Sample between CONNECT and CONNACK, as in the second session. Including
    // the initial profile poll would put shutdown at the 6 s CO2 expiry.
    let first_sample = set_sample(612.);
    first_session.acknowledge_connect();
    first_session.expect_reading("local_air_first", first_sample, 612.);
    let first_link = wait_for(2).unwrap();
    wait_online(&first_link);

    // Let the monitor poll the unchanged profile and the worker poll the same sample.
    thread::sleep(POLL_INTERVAL + Duration::from_millis(100));
    assert!(Arc::ptr_eq(&wait_for(2).unwrap(), &first_link));

    profile.port = second.local_addr().unwrap().port();
    profile.suffix = "second".into();
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    first_session.expect_disconnect("local_air_first", true);
    let mut second_session = Broker::accept(&second, "local_air_second");
    let second_sample = set_sample(746.);
    second_session.acknowledge_connect();
    second_session.expect_reading("local_air_second", second_sample, 746.);
    let second_link = wait_for(3).unwrap();
    assert_eq!(first_link.health()["connected"], false);
    wait_online(&second_link);

    profile.enabled = false;
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    second_session.expect_disconnect("local_air_second", false);
    assert!(wait_for(4).is_none());
    assert_eq!(second_link.health()["connected"], false);
    assert_no_connection(&first);
    assert_no_connection(&second);
    drop(monitor);
}

#[test]
fn station_distinguishes_retained_status_from_a_new_ha_birth() {
    use rumqttc::{Publish, SubAck, SubscribeReasonCode};

    const ID: &str = "local_air_receipt";
    const TIME: u64 = 1_797_336_000_000;
    let endpoint = listener();
    let link = Arc::new(
        Link::station(
            Ipv4Addr::LOCALHOST,
            endpoint.local_addr().unwrap().port(),
            "receipt",
            true,
            None,
        )
        .unwrap(),
    );
    let mut snapshot = Feed::default().snapshot();
    snapshot.clock_trusted = true;
    snapshot.clock_available = true;
    snapshot.now_ms = TIME;
    let co2 = &mut snapshot.sensors.co2;
    co2.polls = 1;
    co2.status = Status::Collecting;
    co2.sampled_ms = Some(TIME);
    co2.value = Some(617.);
    let latest = Arc::new(Mutex::new(snapshot));
    let source = latest.clone();
    let worker = link.clone().start(move || *source.lock().unwrap()).unwrap();
    let mut broker = Broker::accept(&endpoint, ID);
    broker.acknowledge_connect();
    let Some(Packet::Subscribe(sub)) = broker.receive() else {
        panic!("missing subscription")
    };
    assert_eq!(sub.filters.len(), 1);
    assert_eq!(sub.filters[0].path, "homeassistant/status");
    broker.send(Packet::SubAck(SubAck::new(
        sub.pkid,
        vec![SubscribeReasonCode::Success(QoS::AtLeastOnce)],
    )));
    let mut birth = Publish::new(
        "homeassistant/status",
        QoS::AtMostOnce,
        b"online".as_slice(),
    );
    birth.retain = true;
    broker.send(Packet::Publish(birth.clone()));

    let announce = |broker: &mut Broker, at, ppm| {
        for key in [
            "co2",
            "pm25",
            "temperature",
            "humidity",
            "tvoc",
            "illuminance",
        ] {
            let Some(Packet::Publish(config)) = broker.receive() else {
                panic!("missing Discovery")
            };
            assert_eq!(
                config.topic,
                format!("homeassistant/sensor/{ID}/{key}/config")
            );
            assert!(config.retain);
            let data: Value = serde_json::from_slice(&config.payload).unwrap();
            assert_eq!(data["unique_id"], format!("{ID}_{key}"));
            assert_eq!(
                data["state_topic"],
                format!("local-air/device/{ID}/{key}/state")
            );
            assert_eq!(config.qos, QoS::AtLeastOnce);
            broker.send(Packet::PubAck(PubAck::new(config.pkid)));
        }
        broker.expect_reading(ID, at, ppm);
    };
    announce(&mut broker, TIME, 617.);
    wait_online(&link);
    {
        let mut current = latest.lock().unwrap();
        current.now_ms += 2000;
        current.sensors.co2.sampled_ms = Some(current.now_ms);
        current.sensors.co2.value = Some(625.);
    }
    let Some(Packet::Publish(update)) = broker.receive() else {
        panic!("missing next sample")
    };
    assert_eq!(update.topic, format!("local-air/device/{ID}/co2/state"));
    assert_eq!(
        serde_json::from_slice::<Value>(&update.payload).unwrap()["value"],
        625.
    );
    birth.retain = false;
    broker.send(Packet::Publish(birth));
    announce(&mut broker, TIME + 2000, 625.);
    let stop = thread::spawn(move || drop(worker));
    broker.expect_disconnect(ID, true);
    stop.join().unwrap();
    assert_eq!(link.health()["connected"], false);
}

#[test]
fn report_waits_for_each_receipt_skips_stale_channels_and_dies_with_the_session() {
    use mqtt_profile::report::{self, Outcome};
    use std::{fs, os::unix::fs::DirBuilderExt, path::Path};

    const ID: &str = "local_air_report";
    const TIME: u64 = 1_797_336_000_000;
    let parent =
        tests::TestDir(Path::new("/tmp").join(format!("air-report-{}", std::process::id())));
    fs::DirBuilder::new().mode(0o700).create(&parent.0).unwrap();
    let dir = tests::TestDir(parent.0.join("panel"));
    let endpoint = listener();
    let mut link = Link::station(
        Ipv4Addr::LOCALHOST,
        endpoint.local_addr().unwrap().port(),
        "report",
        false,
        None,
    )
    .unwrap();
    link.enable_panel_reports(&dir.0);
    let link = Arc::new(link);
    let mut s = Feed::default().snapshot();
    s.clock_trusted = true;
    s.clock_available = true;
    s.now_ms = TIME;
    let co2 = &mut s.sensors.co2;
    co2.polls = 1;
    co2.status = Status::Collecting;
    co2.sampled_ms = Some(TIME);
    co2.value = Some(620.);
    let source = Arc::new(Mutex::new(s));
    let feed = source.clone();
    let worker = link.clone().start(move || *feed.lock().unwrap()).unwrap();
    let mut broker = Broker::accept(&endpoint, ID);
    assert!(link.health().get("report_token").is_none());
    broker.acknowledge_connect();
    broker.expect_reading(ID, TIME, 620.);
    wait_online(&link);
    // The local socket directory was missing at the first PUBACK. Recover
    // without replacing the worker or reconnecting to the broker.
    let online = link.health();
    assert!(online.get("report_token").is_none());
    fs::DirBuilder::new().mode(0o700).create(&dir.0).unwrap();
    let end = Instant::now() + Duration::from_secs(4);
    let token = loop {
        let mut health = link.health();
        let token = health.as_object_mut().unwrap().remove("report_token");
        assert_eq!(health, online);
        if let Some(token) = token {
            break token.as_u64().unwrap();
        }
        assert!(Instant::now() < end, "report endpoint did not recover");
        thread::sleep(Duration::from_millis(10));
    };
    assert_no_connection(&endpoint);
    let ask = || {
        let path = dir.0.clone();
        thread::spawn(move || report::send(&path, token).unwrap())
    };
    let receive = |broker: &mut Broker, topic: &str| {
        let Some(Packet::Publish(message)) = broker.receive() else {
            panic!("missing {topic}")
        };
        assert_eq!(message.topic, format!("local-air/device/{ID}/{topic}"));
        message
    };
    {
        let mut feed = source.lock().unwrap();
        // A 500 ms clock adjustment and a bad PM frame retain a valid,
        // 5.5 s old PM measurement whose UTC date is 6 s behind the clock.
        let pm = &mut feed.sensors.pm25;
        pm.powered = true;
        pm.status = Status::Collecting;
        pm.error = Some("checksum");
        pm.sampled_ms = Some(TIME - 6000);
        pm.age_ms = Some(5500);
        pm.value = Some(8.5);
        let temp = &mut feed.sensors.temperature;
        temp.status = Status::Collecting;
        temp.sampled_ms = Some(TIME - 1000);
        temp.value = Some(24.);
    }
    for key in ["pm25", "temperature"] {
        let availability = receive(&mut broker, &format!("{key}/availability"));
        assert_eq!(availability.payload.as_ref(), b"online");
        broker.send(Packet::PubAck(PubAck::new(availability.pkid)));
        assert_eq!(
            receive(&mut broker, &format!("{key}/state")).qos,
            QoS::AtMostOnce
        );
    }

    let panel = ask();
    for (topic, stamp) in [
        ("co2/state", TIME),
        ("pm25/state", TIME - 6000),
        ("temperature/state", TIME - 1000),
    ] {
        let message = receive(&mut broker, topic);
        assert!(!message.retain);
        assert_eq!(message.qos, QoS::AtLeastOnce);
        let payload: Value = serde_json::from_slice(&message.payload).unwrap();
        assert_eq!(payload["sampled_ms"], stamp);
        assert!(!panel.is_finished());
        broker.send(Packet::PubAck(PubAck::new(message.pkid)));
    }
    assert_eq!(panel.join().unwrap(), Outcome::Sent);
    {
        let mut feed = source.lock().unwrap();
        feed.now_ms += 6000;
        feed.sensors.pm25.age_ms = Some(11500);
    }
    for topic in [
        "co2/availability",
        "pm25/availability",
        "temperature/availability",
    ] {
        let off = receive(&mut broker, topic);
        assert_eq!(off.payload.as_ref(), b"offline");
        broker.send(Packet::PubAck(PubAck::new(off.pkid)));
    }
    assert_eq!(ask().join().unwrap(), Outcome::Empty);
    source.lock().unwrap().sensors.co2.sampled_ms = Some(TIME + 6000);
    let on = receive(&mut broker, "co2/availability");
    broker.send(Packet::PubAck(PubAck::new(on.pkid)));
    assert_eq!(receive(&mut broker, "co2/state").qos, QoS::AtMostOnce);
    let panel = ask();
    let message = receive(&mut broker, "co2/state");
    assert_eq!(message.qos, QoS::AtLeastOnce);
    // Withhold PUBACK. The normal publisher reconnects with a new endpoint.
    // The extra bind retry can put a keepalive inside the ACK timeout.
    if let Some(packet) = broker.receive() {
        assert!(matches!(packet, Packet::PingReq));
        broker.send(Packet::PingResp);
        assert!(broker.receive().is_none());
    }
    assert_eq!(panel.join().unwrap(), Outcome::Unconfirmed);
    assert!(wait_error(&link, "puback_timeout")
        .get("report_token")
        .is_none());
    let mut broker = Broker::accept(&endpoint, ID);
    broker.acknowledge_connect();
    broker.expect_reading(ID, TIME + 6000, 620.);
    wait_online(&link);
    assert!(link.health().get("error").is_none());
    assert_ne!(link.health()["report_token"].as_u64().unwrap(), token);
    assert!(report::send(&dir.0, token).is_err());
    let stop = thread::spawn(move || drop(worker));
    broker.expect_disconnect(ID, true);
    stop.join().unwrap();
    assert!(fs::read_dir(&dir.0).unwrap().next().is_none());
}

#[test]
fn corrected_credentials_after_rejection_recover_before_first_session() {
    use super::{Publisher, Source};
    const ID: &str = "local_air_cgs1";
    let (user, bad, good) = ("dummy-user", "dummy-wrong", "dummy-right");

    let dir = tests::TestDir::new();
    let listener = listener();
    let mut profile = Profile {
        revision: 1,
        enabled: true,
        port: listener.local_addr().unwrap().port(),
        username: user.into(),
        password: bad.into(),
        ..Profile::default()
    };
    profile.save(&dir.0).unwrap();

    let status = tests::status();
    let mut publisher = Publisher::default();
    let mut sample = Feed::default().snapshot();
    sample.clock_available = true;
    sample.clock_trusted = true;
    sample.now_ms = 1_797_336_000_000;
    sample.sensors.co2.polls = 1;
    sample.sensors.co2.status = Status::Collecting;
    sample.sensors.co2.sampled_ms = Some(sample.now_ms);
    sample.sensors.co2.value = Some(611.);
    let source: Source = Arc::new(move || sample.into());
    let refresh = |p: &mut Publisher| p.refresh(&dir.0, Ipv4Addr::LOCALHOST, 1, &source, &status);
    let link = || status.lock().unwrap().link.clone().unwrap();

    // Rejected with the saved (wrong) credentials before the first publication.
    refresh(&mut publisher);
    let mut rejected = Broker::accept(&listener, ID);
    assert!(rejected.login == Some((user.into(), bad.into())));
    rejected.send(Packet::ConnAck(ConnAck::new(
        ConnectReturnCode::BadUserNamePassword,
        false,
    )));
    assert!(rejected.receive().is_none());
    wait_error(&link(), "auth_rejected");
    drop(rejected);

    // The user corrects the saved profile while the station keeps running.
    profile.revision = 2;
    profile.password = good.into();
    profile.save(&dir.0).unwrap();
    refresh(&mut publisher);

    let mut broker = Broker::accept(&listener, ID);
    assert!(broker.login == Some((user.into(), good.into())));
    broker.acknowledge_connect();
    broker.expect_reading(ID, sample.now_ms, 611.);

    let recovered = link();
    wait_online(&recovered);
    assert!(recovered.health().get("error").is_none());
    assert_eq!(status.lock().unwrap().revision, profile.revision);
}

#[test]
fn saved_profile_stops_the_old_broker_before_the_next_monitor_poll() {
    use super::{Publisher, Source};
    use mqtt_profile::report::{self, Outcome};
    use std::{fs, os::unix::fs::DirBuilderExt, path::Path};

    let dir = tests::TestDir::new();
    let reports =
        tests::TestDir(Path::new("/tmp").join(format!("air-change-{}", std::process::id())));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&reports.0)
        .unwrap();
    let first = listener();
    let second = listener();
    let mut profile = Profile {
        revision: 1,
        enabled: true,
        port: first.local_addr().unwrap().port(),
        ..Profile::default()
    };
    profile.save(&dir.0).unwrap();
    let status = tests::status();
    let mut publisher = Publisher {
        report_dir: Some(reports.0.clone()),
        ..Publisher::default()
    };
    let mut sample = Feed::default().snapshot();
    sample.clock_available = true;
    sample.clock_trusted = true;
    sample.now_ms = 1_797_336_000_000;
    sample.sensors.co2.polls = 1;
    sample.sensors.co2.status = Status::Collecting;
    sample.sensors.co2.sampled_ms = Some(sample.now_ms);
    sample.sensors.co2.value = Some(611.);
    let latest = Arc::new(Mutex::new(sample));
    let read = latest.clone();
    let source: Source = Arc::new(move || (*read.lock().unwrap()).into());
    let refresh = |p: &mut Publisher| p.refresh(&dir.0, Ipv4Addr::LOCALHOST, 1, &source, &status);
    let link = || status.lock().unwrap().link.clone().unwrap();
    let ask = |token| {
        let path = reports.0.clone();
        thread::spawn(move || report::send(&path, token))
    };
    const ID: &str = "local_air_cgs1";
    refresh(&mut publisher);
    let mut a = Broker::accept(&first, ID);
    a.acknowledge_connect();
    a.expect_reading(ID, sample.now_ms, 611.);
    let old = link();
    wait_online(&old);
    let token = old.health()["report_token"].as_u64().unwrap();

    // Hold back refresh deliberately. The old monitor and a stale LCD still
    // know only A, but the atomic save has already committed B.
    profile.port = second.local_addr().unwrap().port();
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    let stale = ask(token);
    sample.now_ms += 1000;
    sample.sensors.co2.sampled_ms = Some(sample.now_ms);
    sample.sensors.co2.value = Some(743.);
    *latest.lock().unwrap() = sample;
    a.expect_disconnect(ID, true);
    assert!(!matches!(stale.join().unwrap(), Ok(Outcome::Sent)));
    assert_no_connection(&second);

    refresh(&mut publisher);
    let mut b = Broker::accept(&second, ID);
    b.acknowledge_connect();
    b.expect_reading(ID, sample.now_ms, 743.);
    let current = link();
    wait_online(&current);
    assert_eq!(old.health()["connected"], false);
    let new_token = current.health()["report_token"].as_u64().unwrap();
    assert_ne!(new_token, token);
    assert!(report::send(&reports.0, token).is_err());
    let fresh = ask(new_token);
    let Some(Packet::Publish(message)) = b.receive() else {
        panic!("missing manual report on B")
    };
    assert_eq!(message.topic, format!("local-air/device/{ID}/co2/state"));
    assert_eq!(message.qos, QoS::AtLeastOnce);
    assert_eq!(
        serde_json::from_slice::<Value>(&message.payload).unwrap(),
        json!({"simulated":false,"sampled_ms":sample.now_ms,"value":743.,"unit":"ppm"})
    );
    b.send(Packet::PubAck(PubAck::new(message.pkid)));
    assert_eq!(fresh.join().unwrap().unwrap(), Outcome::Sent);
    profile.enabled = false;
    profile.revision += 1;
    profile.save(&dir.0).unwrap();
    b.expect_disconnect(ID, true);
    refresh(&mut publisher);
    assert!(status.lock().unwrap().link.is_none());
    assert_no_connection(&first);
    assert_no_connection(&second);
    assert!(fs::read_dir(&reports.0).unwrap().next().is_none());
}

#[test]
fn qingping_only_sends_type_12_on_the_station_uplink() {
    let endpoint = listener();
    let mut link = Link::station(
        Ipv4Addr::LOCALHOST,
        endpoint.local_addr().unwrap().port(),
        "compat",
        true,
        None,
    )
    .unwrap();
    link.use_qingping("02:00:00:ab:cd:ef\n").unwrap();
    let link = Arc::new(link);
    let mut snap = Feed::default().snapshot();
    snap.now_ms = 1_797_336_000_000;
    snap.sensors.co2.polls = 1;
    snap.sensors.co2.status = Status::Collecting;
    snap.sensors.co2.sampled_ms = Some(snap.now_ms);
    snap.sensors.co2.value = Some(618.);
    let worker = link.clone().start(move || snap).unwrap();
    let mut silent = Broker::accept(&endpoint, "local_air_compat");
    assert!(link.health().get("error").is_none());
    assert!(silent.receive().is_none());
    assert_eq!(wait_error(&link, "connect_timeout")["format"], "qingping");
    let mut broker = Broker::accept(&endpoint, "local_air_compat");
    broker.acknowledge_connect();
    let Some(Packet::Publish(message)) = broker.receive() else {
        panic!("expected uplink")
    };
    assert_eq!(message.topic, "qingping/020000ABCDEF/up");
    assert!(!message.retain);
    assert_eq!(message.qos, QoS::AtLeastOnce);
    let payload: Value = serde_json::from_slice(&message.payload).unwrap();
    assert_eq!(payload["mac"], "020000ABCDEF");
    assert_eq!(payload["type"], "12");
    assert_eq!(payload["sensorData"][0]["co2"]["value"], 618.);
    assert_eq!(link.health()["connected"], false);
    broker.send(Packet::PubAck(PubAck::new(message.pkid)));
    wait_online(&link);
    assert_eq!(link.health()["format"], "qingping");
    assert_eq!(link.health()["ha_discovery"], false);
    assert!(link.health().get("error").is_none());
    drop(worker);
    assert!(matches!(broker.receive(), Some(Packet::Disconnect)));
    assert_eq!(link.health()["connected"], false);
    assert!(link.health().get("error").is_none());
}
