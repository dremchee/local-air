//! A loopback MQTT 3.1.1 peer for testing the actual binary on Mac and ARM.
use super::{binary, Server, STATE};
use bytes::BytesMut;
use rumqttc::{ConnAck, ConnectReturnCode, Packet, PubAck, QoS, SubAck, SubscribeReasonCode};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

fn send(stream: &mut TcpStream, packet: Packet) {
    let mut data = BytesMut::new();
    packet.write(&mut data, 8192).unwrap();
    stream.write_all(&data).unwrap();
}

fn receive(stream: &mut TcpStream, input: &mut BytesMut) -> Packet {
    let mut buf = [0u8; 4096];
    loop {
        match Packet::read(input, 8192) {
            Ok(packet) => return packet,
            Err(rumqttc::mqttbytes::Error::InsufficientBytes(_)) => {
                let n = stream.read(&mut buf).unwrap();
                assert_ne!(n, 0);
                input.extend_from_slice(&buf[..n]);
            }
            Err(e) => panic!("{e:?}"),
        }
    }
}

#[test]
fn plain_mqtt_has_no_subscriptions_or_discovery_topics() {
    check_session(false, Duration::ZERO);
}

#[test]
fn discovery_subscribes_only_to_birth() {
    check_session(true, Duration::ZERO);
}

#[test]
fn slow_connack_keeps_the_same_tcp_connection_and_publishes_the_current_sample() {
    check_session(true, Duration::from_millis(350));
}

fn start(discovery: bool, seconds: u8) -> (TcpListener, Server) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut cmd = binary();
    cmd.args([
        "--mqtt-port",
        &listener.local_addr().unwrap().port().to_string(),
        "--pm25-off",
    ]);
    if discovery {
        cmd.arg("--ha-discovery");
    }
    (listener, Server::launch_with(cmd, 0, seconds).unwrap())
}

fn accept(listener: &TcpListener, end: Instant) -> (TcpStream, BytesMut, String) {
    let mut stream = loop {
        if let Ok((stream, _)) = listener.accept() {
            break stream;
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(10));
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut buf = BytesMut::new();
    let Packet::Connect(connect) = receive(&mut stream, &mut buf) else {
        panic!()
    };
    assert_eq!(connect.client_id, "local_air_sim_cgs1");
    let will = connect.last_will.unwrap();
    assert!(will.retain);
    assert_eq!(will.topic, "local-air/sim/local_air_sim_cgs1/availability");
    assert_eq!(will.message.as_ref(), b"offline");
    (stream, buf, will.topic)
}

#[test]
fn silent_broker_allows_polling_retry_and_prompt_shutdown() {
    let (listener, mut server) = start(false, 5);
    let start = Instant::now();
    let (mut stream, _, _) = accept(&listener, start + Duration::from_secs(2));
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let polls = || {
        server.request(STATE, 200)["sensors"]["co2"]["polls"]
            .as_u64()
            .unwrap()
    };
    let initial = polls();
    // Withhold CONNACK. The peer must close at the handshake deadline, not at
    // the first sample tick. While it waits, HTTP and the sensor loop stay live.
    assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    assert!(start.elapsed() >= Duration::from_millis(2500));
    assert!(polls() > initial);
    assert_eq!(
        server.request("GET /health HTTP/1.0\r\n\r\n", 200)["mqtt"]["connected"],
        false
    );
    let (_retry, _, _) = accept(&listener, start + Duration::from_secs(5));
    // Keep the second socket open. Shutdown must interrupt the pending handshake.
    loop {
        if let Some(status) = server.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(6));
        thread::sleep(Duration::from_millis(20));
    }
}

fn check_session(discovery: bool, delay: Duration) {
    let (listener, server) = start(discovery, 8);
    let end = Instant::now() + Duration::from_secs(4);
    let (mut stream, mut buf, will_topic) = accept(&listener, end);
    thread::sleep(delay);
    let at_ack = server.request(STATE, 200)["sensors"]["co2"]["sampled_ms"]
        .as_u64()
        .unwrap();
    send(
        &mut stream,
        Packet::ConnAck(ConnAck::new(ConnectReturnCode::Success, false)),
    );
    if discovery {
        let Packet::Subscribe(sub) = receive(&mut stream, &mut buf) else {
            panic!()
        };
        assert_eq!(sub.filters.len(), 1);
        assert_eq!(sub.filters[0].path, "homeassistant/status");
        send(
            &mut stream,
            Packet::SubAck(SubAck::new(
                sub.pkid,
                vec![SubscribeReasonCode::Success(QoS::AtLeastOnce)],
            )),
        );
    }
    let mut counts = [0, 0, 0];
    let online_id = loop {
        assert!(Instant::now() < end);
        let Packet::Publish(msg) = receive(&mut stream, &mut buf) else {
            panic!()
        };
        if !discovery {
            assert!(msg.topic.starts_with("local-air/sim/local_air_sim_cgs1/"));
        }
        if msg.topic == will_topic {
            assert_eq!(msg.payload.as_ref(), b"online");
            assert_eq!(msg.qos, QoS::AtLeastOnce);
            break msg.pkid;
        }
        if msg.qos == QoS::AtLeastOnce {
            send(&mut stream, Packet::PubAck(PubAck::new(msg.pkid)));
        }
        if msg.topic.ends_with("/config") {
            assert!(msg.retain);
            counts[0] += 1;
        } else if msg.topic.ends_with("/availability") {
            assert!(msg.retain);
            assert_eq!(
                msg.payload.as_ref() == b"offline",
                msg.topic.contains("/pm25/")
            );
            counts[1] += 1;
        } else {
            assert!(msg.topic.ends_with("/state") && !msg.retain && !msg.topic.contains("/pm25/"));
            if msg.topic.ends_with("/co2/state") {
                let body: serde_json::Value = serde_json::from_slice(&msg.payload).unwrap();
                assert!(body["sampled_ms"].as_u64().unwrap() >= at_ack);
            }
            counts[2] += 1;
        }
    };
    assert_eq!(counts, [if discovery { 5 } else { 0 }, 5, 4]);
    // An open TCP connection and buffered publications are not a receipt.
    thread::sleep(Duration::from_millis(150));
    assert!(!connected(&server));
    send(&mut stream, Packet::PubAck(PubAck::new(online_id)));
    assert_eq!(
        server.request(STATE, 200)["sensors"]["pm25"]["powered"],
        false
    );
    wait_connected(&server);
}

fn connected(server: &Server) -> bool {
    server.request("GET /health HTTP/1.0\r\n\r\n", 200)["mqtt"]["connected"]
        .as_bool()
        .unwrap()
}

fn wait_connected(server: &Server) {
    let until = Instant::now() + Duration::from_secs(2);
    while !connected(server) {
        assert!(
            Instant::now() < until,
            "broker receipt did not reach /health"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn missing_puback_restarts_from_the_current_sample_without_restarting_http() {
    let (listener, server) = start(false, 12);
    let (mut stream, mut buf, topic) = accept(&listener, Instant::now() + Duration::from_secs(2));
    send(
        &mut stream,
        Packet::ConnAck(ConnAck::new(ConnectReturnCode::Success, false)),
    );
    let mut skipped = false;
    loop {
        let Packet::Publish(msg) = receive(&mut stream, &mut buf) else {
            panic!()
        };
        if msg.qos == QoS::AtLeastOnce {
            if !skipped {
                skipped = true;
            } else {
                send(&mut stream, Packet::PubAck(PubAck::new(msg.pkid)));
            }
        }
        if msg.topic == topic {
            break;
        }
    }
    assert!(skipped);
    let before = server.request(STATE, 200)["sensors"]["co2"]["polls"]
        .as_u64()
        .unwrap();
    thread::sleep(Duration::from_millis(300));
    assert!(!connected(&server));
    let (mut second, mut input, _) = accept(&listener, Instant::now() + Duration::from_secs(6));
    assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    let state = server.request(STATE, 200);
    assert!(state["sensors"]["co2"]["polls"].as_u64().unwrap() > before);
    let fresh = state["sensors"]["co2"]["sampled_ms"].as_u64().unwrap();
    send(
        &mut second,
        Packet::ConnAck(ConnAck::new(ConnectReturnCode::Success, false)),
    );
    let mut co2 = false;
    loop {
        let Packet::Publish(msg) = receive(&mut second, &mut input) else {
            panic!()
        };
        if msg.qos == QoS::AtLeastOnce {
            send(&mut second, Packet::PubAck(PubAck::new(msg.pkid)));
        }
        if msg.topic.ends_with("/co2/state") {
            let payload: serde_json::Value = serde_json::from_slice(&msg.payload).unwrap();
            assert!(payload["sampled_ms"].as_u64().unwrap() >= fresh);
            co2 = true;
        }
        if msg.topic == topic {
            break;
        }
    }
    assert!(co2);
    wait_connected(&server);
}
