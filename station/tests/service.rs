use serde_json::Value;
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

#[path = "service/rollback.rs"]
mod rollback;
#[path = "service/storage.rs"]
mod storage;

fn binary() -> Command {
    // Allow running the cross-compiled test suite from a private ARM staging directory.
    Command::new(
        env::var_os("LOCAL_AIR_TEST_BIN")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_air-service").into()),
    )
}

#[test]
fn refuses_implicit_hardware_mode_and_invalid_arguments() {
    for args in [
        "",
        "--hardware",
        "--observe",
        "--probe-co2 --simulate",
        "--station --simulate",
        "--station --duration 59",
        "--station --duration 3601",
        "--station --duration 120 --duration 90",
        "--supervise --duration 120",
        "--station --mqtt-host 1.1.1.1 --mqtt-port 1883",
        "--station --http-bind 0.0.0.0",
        "--station --http-bind 224.0.0.1",
        "--station --mqtt-port 8787",
        "--station --mqtt-port 1883 --mqtt-id sim_lab",
        "--station --mqtt-port 1883 --mqtt-auth /dev/null",
        "--station --ha-discovery",
        "--station --port 0 --port 9",
        "--wifi-status --station",
        "--supervise --simulate",
        "--supervise --mqtt-port 0",
        "--simulate --mqtt-host 192.168.1.1",
        "--station-handoff",
        "--station-handoff 191 789 254 809 --duration 59",
        "--station-handoff 191 789 254 809 --duration 3601",
        "--station-handoff 191 789 254 809 --duration 750 --db path",
        "--setup-station --simulate",
        "--device-history 7d",
        "--simulate --station",
        "--record-handoff",
        "--record-handoff 191 789 254 809 --duration 59",
        "--record-handoff 191 789 254 809 --duration 3601",
        "--record-handoff 191 789 254 809 --duration 180 --simulate",
        "--simulate --record-handoff",
        "--simulate --observe",
        "--observe --duration 60 --db file --mqtt-port 1883",
        "--observe --duration 60 --db file --simulate",
        "--observe --duration invalid --db file",
        "--simulate --mqtt-port 0",
        "--simulate --mqtt-port 8787",
        "--simulate --mqtt-port 1883 --at-ms 1",
        "--simulate --mqtt-port 1883 --history 30d",
        "--simulate --mqtt-id demo",
        "--simulate --ha-discovery",
        "--simulate --mqtt-port 1883 --mqtt-id a/#",
        "--simulate --mqtt-port remote:1883",
        "--simulate --history 7d",
        "--simulate --db",
        "--simulate --pm25-on --pm25-off",
        "--simulate --history 24h --port 0",
        "--simulate --scenario invalid",
        "--simulate --port 65536",
        "--simulate --duration 0",
        "--simulate --speed 0",
        "--simulate --speed 121",
        "--simulate --at-ms 2592000001",
        "--simulate --at-ms 0 --port 0",
        "--simulate --at-ms 0 --speed 1",
        "--simulate --at-ms 0 --duration 1",
    ] {
        let out = binary().args(args.split_whitespace()).output().unwrap();
        assert_eq!(out.status.code(), Some(2), "{args}");
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn single_snapshot_is_repeatable_and_does_not_start_a_server() {
    let run = || {
        let out = binary()
            .args([
                "--simulate",
                "--scenario",
                "faults",
                "--at-ms",
                "14700",
                "--pm25-off",
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        out.stdout
    };
    let bytes = run();
    assert_eq!(bytes, run());
    let s: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(s["simulated"], true);
    assert_eq!(s["now_ms"], 14700);
    assert_eq!(s["sensors"]["co2"]["status"], "abnormal");
    assert_eq!(s["sensors"]["co2"]["value"], Value::Null);
    assert_eq!(s["sensors"]["pm25"]["polls"], 0);
    assert_eq!(s["sensors"]["tvoc"]["status"], "collecting");
}

struct Server(Child, SocketAddr);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Server {
    fn start() -> Self {
        Self::launch(0, 8).unwrap()
    }

    fn launch(port: u16, seconds: u8) -> Result<Self, std::process::ExitStatus> {
        Self::launch_with(binary(), port, seconds)
    }

    fn launch_with(
        mut command: Command,
        port: u16,
        seconds: u8,
    ) -> Result<Self, std::process::ExitStatus> {
        let mut child = command
            .args([
                "--simulate",
                "--port",
                &port.to_string(),
                "--duration",
                &seconds.to_string(),
                "--speed",
                "10",
            ])
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        if line.is_empty() {
            return Err(child.wait().unwrap());
        }
        let addr = line
            .trim()
            .strip_prefix("http://")
            .unwrap()
            .strip_suffix("/v1/state")
            .unwrap();
        assert!(addr.starts_with("127.0.0.1:"));
        Ok(Self(child, addr.parse().unwrap()))
    }

    fn request(&self, request: &str, status: u16) -> Value {
        let timeout = Duration::from_secs(2);
        let mut stream = TcpStream::connect_timeout(&self.1, timeout).unwrap();
        stream.set_read_timeout(Some(timeout)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (headers, body) = response.split_once("\r\n\r\n").unwrap();
        assert!(
            headers.starts_with(&format!("HTTP/1.1 {status} ")),
            "{headers}"
        );
        assert!(headers.contains("Content-Type: application/json"));
        assert!(headers.contains("Cache-Control: no-store"));
        assert!(headers.contains(&format!("Content-Length: {}", body.len())));
        serde_json::from_str(body).unwrap()
    }
}

const STATE: &str = "GET /v1/state HTTP/1.1\r\nHost: localhost\r\n\r\n";

#[test]
fn service_polls_independently_of_slow_clients_and_returns_whole_snapshots() {
    let server = Server::start();
    let first = server.request(STATE, 200);
    assert_eq!(first["version"], 1);
    assert_eq!(first["simulated"], true);
    assert_eq!(first["sensors"].as_object().unwrap().len(), 5);
    assert_eq!(first["sensors"]["temperature"]["unit"], "°C");
    let mut slow = TcpStream::connect(server.1).unwrap();
    slow.write_all(b"GET /v1/").unwrap();
    thread::sleep(Duration::from_millis(320));
    let next = server.request(STATE, 200);
    for (key, r) in next["sensors"].as_object().unwrap() {
        assert_eq!(r["status"], "collecting");
        assert!(r["polls"].as_u64().unwrap() > first["sensors"][key]["polls"].as_u64().unwrap());
        assert_eq!(
            r["sampled_ms"].as_u64().unwrap() + r["age_ms"].as_u64().unwrap(),
            next["now_ms"]
        );
    }
}

#[test]
fn idle_connections_cannot_starve_the_state_route() {
    let server = Server::start();
    server.request(STATE, 200);
    let idle: Vec<_> = (0..4)
        .map(|_| TcpStream::connect(server.1).unwrap())
        .collect();
    thread::sleep(Duration::from_millis(20));
    let start = std::time::Instant::now();
    assert_eq!(server.request(STATE, 200)["version"], 1);
    assert!(
        start.elapsed() < Duration::from_millis(700),
        "{:?}",
        start.elapsed()
    );
    drop(idle);
}

#[test]
fn read_only_routes_reject_invalid_requests_and_stay_available() {
    let s = Server::start();
    s.request("POST /v1/state HTTP/1.1\r\n\r\n", 405);
    s.request("GET /missing HTTP/1.1\r\n\r\n", 404);
    s.request("invalid\r\n\r\n", 400);
    s.request(&"X".repeat(4096), 431);
    let health = s.request("GET /health HTTP/1.0\r\n\r\n", 200);
    assert_eq!(health["status"], "ok");
    assert!(health["mqtt"].is_null());
    assert_eq!(health["simulated"], true);
    assert_eq!(s.request(STATE, 200)["scenario"], "warm");
}

/// The device tests in `server::physical` expect these same paths to be routed.
/// Clients choose a form by the snapshot flags, so the simulator omits them.
#[test]
fn device_only_history_forms_are_absent_and_not_advertised() {
    let s = Server::start();
    let state = s.request(STATE, 200);
    for flag in [
        "history_display",
        "history_day_offset",
        "history_day_starts",
    ] {
        assert_ne!(state[flag], true, "{flag}");
    }
    for path in [
        "display/24h",
        "display/30d",
        "30d?day_offset_s=0",
        "display/30d?day_offset_s=20700",
        "30d?day_starts_s=0",
    ] {
        let reply = s.request(&format!("GET /v1/history/{path} HTTP/1.1\r\n\r\n"), 404);
        assert_eq!(reply["error"], "not_found", "{path}");
    }
    assert_eq!(s.request(STATE, 200)["scenario"], "warm");
}

#[path = "service/mqtt.rs"]
mod mqtt;
