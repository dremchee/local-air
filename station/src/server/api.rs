//! Read-only HTTP. One bounded request per connection.
use air_service::{
    history::Window,
    mqtt::Link,
    simulation::{
        storage::{Database, Settings},
        Snapshot,
    },
};
use serde_json::json;
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub struct Store {
    pub state: Mutex<(Snapshot, bool)>,
    pub db: Mutex<Database>,
    settings: Settings,
    mqtt: Option<Arc<Link>>,
}

impl Store {
    pub fn new(
        snapshot: Snapshot,
        settings: Settings,
        db: Database,
        mqtt: Option<Arc<Link>>,
    ) -> Self {
        Self {
            state: Mutex::new((snapshot, false)),
            db: Mutex::new(db),
            settings,
            mqtt,
        }
    }
}

const TIMEOUT: Duration = Duration::from_millis(750);
/// Clients send the request with the connection. Idle sockets, for example
/// from a LAN scanner or a browser preconnect, must not starve /v1/state.
const FIRST_BYTE: Duration = Duration::from_millis(200);
const WORKERS: usize = 3;

pub trait Backend: Send + Sync + 'static {
    fn get(&self, stream: TcpStream, path: Option<&[u8]>) -> io::Result<()>;
}

pub fn serve<T: Backend>(listener: TcpListener, store: Arc<T>) -> io::Result<()> {
    // Fixed readers allow a delayed request without creating a thread per connection.
    for n in 0..WORKERS {
        let listener = listener.try_clone()?;
        let store = Arc::clone(&store);
        thread::Builder::new()
            .name(format!("api-{n}"))
            .spawn(move || {
                for incoming in listener.incoming() {
                    match incoming {
                        Ok(stream) => {
                            let _ = request(stream, store.as_ref());
                        }
                        Err(_) => thread::sleep(Duration::from_millis(50)),
                    }
                }
            })?;
    }
    Ok(())
}

fn request(mut stream: TcpStream, store: &impl Backend) -> io::Result<()> {
    let start = Instant::now();
    let mut buffer = [0u8; 4096];
    let mut used = 0;
    stream.set_write_timeout(Some(TIMEOUT))?;
    loop {
        let mut budget = TIMEOUT.saturating_sub(start.elapsed());
        if used == 0 {
            budget = budget.min(FIRST_BYTE.saturating_sub(start.elapsed()));
        }
        if budget.is_zero() {
            return Ok(());
        }
        stream.set_read_timeout(Some(budget))?;
        let n = stream.read(&mut buffer[used..])?;
        if n == 0 {
            return Ok(());
        }
        let scan = used.saturating_sub(3);
        used += n;
        if buffer[scan..used].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if used == buffer.len() {
            return respond(
                &mut stream,
                "431 Request Header Fields Too Large",
                br#"{"error":"headers_too_large"}"#,
            );
        }
    }
    let line = buffer[..used]
        .split(|b| *b == b'\n')
        .next()
        .unwrap_or_default();
    let mut parts = line
        .strip_suffix(b"\r")
        .unwrap_or_default()
        .split(|b| *b == b' ');
    let method = parts.next();
    let path = parts.next();
    if !matches!(parts.next(), Some(b"HTTP/1.1" | b"HTTP/1.0")) || parts.next().is_some() {
        return respond(
            &mut stream,
            "400 Bad Request",
            br#"{"error":"bad_request"}"#,
        );
    }
    if method != Some(b"GET") {
        return respond(
            &mut stream,
            "405 Method Not Allowed",
            br#"{"error":"read_only"}"#,
        );
    }
    store.get(stream, path)
}
impl Backend for Store {
    fn get(&self, mut stream: TcpStream, path: Option<&[u8]>) -> io::Result<()> {
        let store = self;
        match path {
            Some(b"/v1/state") => {
                let snapshot = store.state.lock().unwrap().0;
                respond(&mut stream, "200 OK", &serde_json::to_vec(&snapshot)?)
            }
            Some(b"/v1/settings") => {
                let body = json!({"version":1,"simulated":true,"settings":store.settings});
                respond(&mut stream, "200 OK", &serde_json::to_vec(&body)?)
            }
            Some(b"/v1/history/24h" | b"/v1/history/30d") => {
                let window = if path == Some(b"/v1/history/24h") {
                    Window::Day
                } else {
                    Window::Month
                };
                let snapshot = store.state.lock().unwrap().0;
                let history =
                    store
                        .db
                        .lock()
                        .unwrap()
                        .history(snapshot.scenario, snapshot.now_ms, window);
                match history {
                    Ok(data) => respond(&mut stream, "200 OK", &serde_json::to_vec(&data)?),
                    Err(_) => respond(
                        &mut stream,
                        "503 Service Unavailable",
                        br#"{"error":"history_unavailable"}"#,
                    ),
                }
            }
            Some(b"/health") => {
                let pending = store.state.lock().unwrap().1;
                let body = json!({"simulated":true,"status": if pending { "degraded" } else { "ok" },
                "history_pending":pending,"mqtt":store.mqtt.as_ref().map(|link| link.health())});
                respond(&mut stream, "200 OK", &serde_json::to_vec(&body)?)
            }
            _ => respond(&mut stream, "404 Not Found", br#"{"error":"not_found"}"#),
        }
    }
}

pub(crate) fn respond(stream: &mut TcpStream, status: &str, body: &[u8]) -> io::Result<()> {
    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAllow: GET\r\nConnection: close\r\n\r\n",body.len())?;
    stream.write_all(body)
}
