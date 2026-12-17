use super::{
    auth::{self, Auth},
    i18n,
    settings::{Reply, Request},
    Approval,
};
use crate::locale::Locale;
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    net::TcpStream,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

macro_rules! modules {
    ($($path:literal),+ $(,)?) => {
        pub(super) const MODULES: &[(&str, &str)] = &[$((concat!("/", $path), include_str!($path))),+];
    }
}
modules! {
    "app.mjs", "api.mjs", "updates.mjs", "components/toast/toast.mjs", "locale.mjs",
    "component.mjs", "components/password/password.mjs", "components/login/login.mjs",
    "components/mqtt/mqtt.mjs", "components/display/display.mjs", "components/sensors/sensors.mjs",
    "components/regional/regional.mjs", "components/location/location.mjs", "components/wifi/wifi.mjs", "components/system/system.mjs",
    "components/account/account.mjs", "components/dialogs/dialogs.mjs",
}

pub(super) struct Site {
    pub tls: Arc<ServerConfig>,
    pub host: String,
    pub locale: Arc<AtomicU8>,
    pub active: Arc<AtomicBool>,
    pub initial_login: Arc<AtomicBool>,
    pub auth: Mutex<Auth>,
    // Reserve at least two of the four TLS workers for ordinary requests.
    pub streams: [Mutex<()>; 2],
    pub send: mpsc::SyncSender<Request>,
    pub approve: mpsc::SyncSender<Approval>,
    // Set while one login waits for the operator on the LCD.
    pub approving: AtomicBool,
    // PBKDF2 takes about half a second on the RK3128. Run one at a time so
    // parallel guesses can't starve the UI, without blocking the auth lock.
    pub verifying: Mutex<()>,
    pub dir: PathBuf,
    pub health: fn() -> Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    username: String,
    password: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    current: String,
    password: String,
}

const COOKIE: &str = "__Host-cgs1=";
#[derive(Clone)]
struct Input {
    route: String,
    token: String,
    body: Vec<u8>,
    post: bool,
}
fn parse(stream: &mut impl Read, host: &str) -> Option<Input> {
    let mut buf = [0u8; 12288];
    let mut used = 0;
    let end = Instant::now() + Duration::from_secs(6);
    loop {
        if used >= 8192 || Instant::now() >= end {
            return None;
        }
        let n = stream.read(&mut buf[used..]).ok()?;
        if n == 0 {
            return None;
        }
        used += n;
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut r = httparse::Request::new(&mut headers);
        let httparse::Status::Complete(head) = r.parse(&buf[..used]).ok()? else {
            continue;
        };
        if head > 8192 || r.version != Some(1) {
            return None;
        }
        let post = match r.method? {
            "GET" => false,
            "POST" => true,
            _ => return None,
        };
        let route = r.path?.to_owned();
        let mut fields = std::collections::HashMap::new();
        for h in r.headers.iter() {
            let name = h.name.to_ascii_lowercase();
            if name == "transfer-encoding"
                || fields
                    .insert(name, std::str::from_utf8(h.value).ok()?)
                    .is_some()
            {
                return None;
            }
        }
        if *fields.get("host")? != host {
            return None;
        }
        if post
            && (*fields.get("origin")? != format!("https://{host}")
                || *fields.get("content-type")? != "application/json")
        {
            return None;
        }
        let len = fields
            .get("content-length")
            .unwrap_or(&"0")
            .parse::<usize>()
            .ok()?;
        if len > 4096 || (!post && len != 0) || used > head + len {
            return None;
        }
        let token = fields
            .get("cookie")
            .and_then(|v| v.split(';').find_map(|s| s.trim().strip_prefix(COOKIE)))
            .unwrap_or("")
            .to_owned();
        while used < head + len {
            if Instant::now() >= end {
                return None;
            }
            let n = stream.read(&mut buf[used..head + len]).ok()?;
            if n == 0 {
                return None;
            }
            used += n;
        }
        return Some(Input {
            route,
            token,
            post,
            body: buf[head..head + len].to_vec(),
        });
    }
}
struct Waiting<'a>(&'a AtomicBool);
impl<'a> Waiting<'a> {
    fn claim(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(flag))
    }
}
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Site {
    fn lock_verify(&self) -> std::sync::MutexGuard<'_, ()> {
        self.verifying.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn locale(&self) -> Locale {
        Locale::ALL[self.locale.load(Ordering::Relaxed) as usize]
    }
    pub fn live(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub fn serve(&self, mut socket: TcpStream) -> io::Result<()> {
        let peer = socket.peer_addr()?.ip().to_string();
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        socket.set_write_timeout(Some(Duration::from_secs(3)))?;
        // Browsers default to HTTP when the owner types just IP:8443.
        // Never accept credentials or serve the application on that transport.
        let mut first = [0u8; 1];
        if socket.peek(&mut first)? == 0 {
            return Ok(());
        }
        if first[0].is_ascii_uppercase() {
            if let Some(req) = parse(&mut socket, &self.host) {
                if !req.post && req.route == "/" && self.live() {
                    return write!(socket,"HTTP/1.1 302 Found\r\nLocation: https://{}/\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",self.host);
                }
            }
            return respond(&mut socket, 400, "text/plain", "HTTPS required", "");
        }
        let tls = ServerConnection::new(self.tls.clone()).map_err(io::Error::other)?;
        let mut stream = StreamOwned::new(tls, socket);
        let Some(req) = parse(&mut stream, &self.host) else {
            return respond(&mut stream, 400, "application/json", "{}", "");
        };
        if !self.live() {
            return Ok(());
        }
        if !req.post {
            if matches!(
                req.route.as_str(),
                "/api/events/status" | "/api/events/samples"
            ) {
                return self.events(&mut stream, req, peer);
            }
            let asset = match req.route.as_str() {
                "/" => {
                    return respond(
                        &mut stream,
                        200,
                        "text/html",
                        &i18n::page(self.locale()),
                        "",
                    )
                }
                "/style.css" => Some((
                    "text/css",
                    include_str!(concat!(env!("OUT_DIR"), "/style.css")),
                )),
                "/alpine.js" => Some((
                    "text/javascript",
                    concat!(
                        "/*",
                        include_str!("vendor/LICENSE.alpine.md"),
                        "*/\n",
                        include_str!("vendor/alpine-csp-3.17.6.min.js")
                    ),
                )),
                path => MODULES
                    .iter()
                    .find(|(route, _)| *route == path)
                    .map(|(_, js)| ("text/javascript", *js)),
            };
            if let Some((kind, content)) = asset {
                return respond(&mut stream, 200, kind, content, "");
            }
        }
        let stop = req.post && req.route == "/api/stop";
        let mut cookie = String::new();
        let (status, body) = match self.api(req, peer, &mut cookie) {
            Ok(v) => (200, v.to_string()),
            Err(code) => (code, "{}".into()),
        };
        if self.live() || (stop && status == 200) {
            respond(&mut stream, status, "application/json", &body, &cookie)?;
            if stop && status == 200 {
                self.active.store(false, Ordering::Release);
            }
        }
        Ok(())
    }
    fn events(
        &self,
        stream: &mut StreamOwned<ServerConnection, TcpStream>,
        mut req: Input,
        peer: String,
    ) -> io::Result<()> {
        let Some(_slot) = self.streams.iter().find_map(|slot| slot.try_lock().ok()) else {
            return respond(stream, 503, "application/json", "{}", "");
        };
        req.route = req.route.replace("/events/", "/");
        let mut previous = None;
        let mut heartbeat = Instant::now();
        stream.sock.set_read_timeout(Some(Duration::from_secs(5)))?;
        while self.live() {
            // Reuse the authenticated GET, including its public field allowlist.
            // Never hold the auth lock while waiting for the UI or the socket.
            let data = match self.api(req.clone(), peer.clone(), &mut String::new()) {
                Ok(value) => value,
                Err(status) if previous.is_none() => {
                    return respond(stream, status, "application/json", "{}", "");
                }
                Err(_) => break,
            };
            if !self.live()
                || !self
                    .auth
                    .lock()
                    .is_ok_and(|mut a| a.session(&req.token).is_some())
            {
                break;
            }
            if previous.is_none() {
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n")?;
            }
            if previous.as_ref() != Some(&data) {
                write!(stream, "data: {data}\n\n")?;
                previous = Some(data);
                heartbeat = Instant::now();
            } else if heartbeat.elapsed() >= Duration::from_secs(15) {
                stream.write_all(b"event: ping\ndata: {}\n\n")?;
                heartbeat = Instant::now();
            }
            stream.flush()?;
            // No more requests on this connection. Wake immediately on disconnect.
            match stream.sock.peek(&mut [0]) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                _ => break,
            }
        }
        Ok(())
    }

    fn api(&self, req: Input, peer: String, cookie: &mut String) -> Reply {
        if !req.post && req.route == "/api/locale" {
            return Ok(i18n::dictionary(self.locale()));
        }
        let mut auth = self.auth.lock().map_err(|_| 503u16)?;
        if req.post && req.route == "/api/login" {
            let form: Login = serde_json::from_slice(&req.body).map_err(|_| 400u16)?;
            let record = auth.admit(&peer, Instant::now())?;
            drop(auth);
            let ok = {
                let _cpu = self.lock_verify();
                Auth::verify(&record, &form.username, &form.password)
            };
            let mut auth = self.auth.lock().map_err(|_| 503u16)?;
            auth.settle(&peer, &record, ok, Instant::now())
                .map_err(|e| if e == 409 { 401 } else { e })?;
            if auth.initial() {
                // Don't block existing sessions while the operator checks the LCD.
                drop(auth);
                // One request at a time may wait for the LCD. Others fail at
                // once instead of holding one of the four TLS workers.
                let _waiting = Waiting::claim(&self.approving).ok_or(429u16)?;
                let (reply, rx) = mpsc::channel();
                let until = Instant::now() + Duration::from_secs(45);
                self.approve
                    .try_send(Approval { peer, until, reply })
                    .map_err(|_| 503u16)?;
                if rx.recv_timeout(Duration::from_secs(45)) != Ok(true) || !self.live() {
                    return Err(403);
                }
                auth = self.auth.lock().map_err(|_| 503u16)?;
                if !auth.initial() {
                    return Err(403);
                }
            }
            *cookie = format!(
                "Set-Cookie: {COOKIE}{}; Secure; HttpOnly; SameSite=Strict; Path=/\r\n",
                auth.issue().map_err(|_| 500u16)?
            );
            return Ok(json!({"locale":self.locale(),"initial":auth.initial()}));
        }
        if !req.post && req.route == "/api/session" {
            return Ok(
                json!({"locale":self.locale(),"initial":auth.initial(),"signed_in":auth.session(&req.token).is_some()}),
            );
        }
        let session = auth.session(&req.token).ok_or(401u16)?;
        match (req.post, req.route.as_str()) {
            (true, "/api/logout") => {
                auth.logout(session);
                *cookie=format!("Set-Cookie: {COOKIE}; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=0\r\n");
                Ok(json!({}))
            }
            (true, "/api/password") => {
                let form: Change = serde_json::from_slice(&req.body).map_err(|_| 400u16)?;
                if form.password.chars().count() < 10
                    || form.password.len() > 128
                    || form.password == form.current
                {
                    return Err(422);
                }
                let record = auth.admit(&peer, Instant::now())?;
                drop(auth);
                // PBKDF2 and fsync run outside the shared lock. Changes are
                // serialised by the verification lock, logins can't race them.
                let _cpu = self.lock_verify();
                let ok = Auth::verify(&record, "root", &form.current);
                let staged = ok.then(|| Auth::stage(&self.dir, &form.password));
                let mut auth = self.auth.lock().map_err(|_| 503u16)?;
                auth.settle(&peer, &record, ok, Instant::now())
                    .map_err(|e| if e == 401 { 403 } else { e })?;
                auth.session(&req.token).ok_or(401u16)?;
                let changed = match staged {
                    Some(Ok(staged)) => auth.commit(&self.dir, &record, staged),
                    _ => Err(500),
                };
                self.initial_login.store(auth.initial(), Ordering::Release);
                drop(auth);
                changed?;
                auth::sync(&self.dir).map_err(|_| 500u16)?;
                Ok(json!({}))
            }
            (false, "/api/status") => {
                drop(auth);
                let h = (self.health)();
                Ok(
                    json!({"locale":self.locale(),"qingping":h["mqtt_qingping"]==true || h["demo"]==true,"demo":h["demo"]==true,"connected":h["mqtt"]["connected"],"report":h["mqtt"]["report_token"].is_u64(),"revision":h["mqtt_revision"].as_u64().map(|n|n.to_string()),
                    "error":h["mqtt_profile_error"],"pending":h["mqtt_profile_pending"],"source":h["mqtt_source"]}),
                )
            }
            (false, "/api/settings" | "/api/info" | "/api/samples")
            | (
                true,
                "/api/weather"
                | "/api/weather/result"
                | "/api/mqtt"
                | "/api/display"
                | "/api/regional"
                | "/api/time"
                | "/api/sensors"
                | "/api/wifi"
                | "/api/verify"
                | "/api/reset"
                | "/api/preview"
                | "/api/report"
                | "/api/stop",
            ) => {
                drop(auth);
                if req.route == "/api/mqtt" {
                    let h = (self.health)();
                    if h["mqtt_source"] != "profile" {
                        return Err(409);
                    }
                    let config: Value = serde_json::from_slice(&req.body).map_err(|_| 422u16)?;
                    if config["format"] == "qingping"
                        && h["mqtt_qingping"] != true
                        && h["demo"] != true
                    {
                        return Err(422);
                    }
                }
                let mut body = req.body;
                if req.route == "/api/report" {
                    let h = (self.health)();
                    let config: Value = serde_json::from_slice(&body).map_err(|_| 422u16)?;
                    if h["mqtt_revision"]
                        .as_u64()
                        .map(|r| r.to_string())
                        .as_deref()
                        != Some(config["revision"].as_str().ok_or(422u16)?)
                    {
                        return Err(409);
                    }
                    body = h.to_string().into_bytes();
                }
                let (reply, rx) = mpsc::channel();
                let deadline = Instant::now() + Duration::from_secs(3);
                self.send
                    .try_send(Request {
                        route: req.route,
                        body,
                        deadline,
                        reply,
                    })
                    .map_err(|_| 503u16)?;
                rx.recv_timeout(Duration::from_secs(5))
                    .map_err(|_| 503u16)?
            }
            _ => Err(404),
        }
    }
}

fn respond(
    out: &mut impl Write,
    status: u16,
    kind: &str,
    text: &str,
    cookie: &str,
) -> io::Result<()> {
    let label = if status == 200 { "OK" } else { "Error" };
    write!(out,"HTTP/1.1 {status} {label}\r\nConnection: close\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\n{cookie}Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; object-src 'none'\r\n\r\n{text}",text.len())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_login_waits_for_the_lcd() {
        let flag = AtomicBool::new(false);
        let first = Waiting::claim(&flag).unwrap();
        assert!(Waiting::claim(&flag).is_none());
        drop(first);
        assert!(Waiting::claim(&flag).is_some());
        assert!(!flag.load(Ordering::Acquire));
    }
}
