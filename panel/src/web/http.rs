mod maintenance;
use super::{
    auth::{self, Auth},
    i18n,
    settings::{Reply, Request},
    Approval, Queue, Slot,
};
use crate::locale::Locale;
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

const INDEX: &str = include_str!(concat!(env!("OUT_DIR"), "/dist/index.html"));
const CSS: &str = include_str!(concat!(env!("OUT_DIR"), "/dist/style.css"));
const JS: &str = include_str!(concat!(env!("OUT_DIR"), "/dist/app.js"));

fn asset(route: &str) -> Option<(&'static str, &'static str)> {
    let path = route.split('?').next()?;
    match path {
        "/style.css" => Some(("text/css", CSS)),
        "/app.js" => Some(("text/javascript", JS)),
        _ => match path.strip_suffix('/').unwrap_or(path) {
            "" | "/overview" | "/mqtt" | "/display" | "/sensors" | "/regional" | "/location"
            | "/wifi" | "/system" | "/account" => Some(("text/html", INDEX)),
            _ => None,
        },
    }
}

pub(super) struct Site {
    pub archive: Arc<super::archive::Source>,
    pub host: String,
    pub locale: Arc<AtomicU8>,
    pub active: Arc<AtomicBool>,
    pub initial_login: Arc<AtomicBool>,
    pub auth: Mutex<Auth>,
    // Reserve at least two of the four workers for ordinary requests.
    pub streams: [Mutex<()>; 2],
    pub send: Queue<Request>,
    pub approve: Queue<Approval>,
    // Set while one login waits for the operator on the LCD.
    pub approving: AtomicBool,
    // PBKDF2 takes about half a second on the RK3128. Run one at a time so
    // parallel guesses can't starve the UI, without blocking the auth lock.
    pub verifying: AtomicBool,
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

// The __Host- prefix would require Secure, which plain HTTP cannot keep.
const COOKIE: &str = "cgs1=";
#[derive(Clone)]
struct Input {
    route: String,
    token: String,
    body: Vec<u8>,
    len: usize,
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
        let binary = post && matches!(route.as_str(), "/api/ota/upload" | "/api/restore");
        let mime = if binary {
            "application/octet-stream"
        } else {
            "application/json"
        };
        if post
            && (*fields.get("origin")? != format!("http://{host}")
                || *fields.get("content-type")? != mime)
        {
            return None;
        }
        let len = fields
            .get("content-length")
            .unwrap_or(&"0")
            .parse::<usize>()
            .ok()?;
        let max = match route.as_str() {
            "/api/ota/upload" => super::package::MAX_BYTES,
            "/api/restore" => crate::services::backup::MAX_BYTES,
            _ => 4096,
        };
        if len > max || (binary && len == 0) || (!post && len != 0) || used > head + len {
            return None;
        }
        let token = fields
            .get("cookie")
            .and_then(|v| v.split(';').find_map(|s| s.trim().strip_prefix(COOKIE)))
            .unwrap_or("")
            .to_owned();
        while !binary && used < head + len {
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
            body: buf[head..used].to_vec(),
            len,
        });
    }
}

impl Site {
    // A worker may have finished verifying a password after the LCD reset
    // the profiles. Recheck the listener while holding the same reservation.
    fn reserve_write(&self) -> Result<Slot<'static>, u16> {
        let slot = Slot::claim(&super::ota::BUSY).ok_or(503u16)?;
        if !self.live() {
            return Err(401);
        }
        Ok(slot)
    }

    fn locale(&self) -> Locale {
        Locale::ALL[self.locale.load(Ordering::Relaxed) as usize]
    }
    pub fn live(&self) -> bool {
        self.active.load(Ordering::Acquire) && !super::restore_requires_restart()
    }
    pub fn serve(&self, socket: TcpStream) -> io::Result<()> {
        let peer = socket.peer_addr()?.ip().to_string();
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        socket.set_write_timeout(Some(Duration::from_secs(3)))?;
        let mut stream = socket;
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
            if req.route == "/api/backup" {
                // Preserve the bounded JSON bytes without recreating the entire
                // archive as an intermediate tree of dynamic values.
                return match self.download(&req.token) {
                    Ok(body) => respond(
                        &mut stream,
                        200,
                        "application/json",
                        &body,
                        "Content-Disposition: attachment; filename=local-air-backup.json\r\n",
                    ),
                    Err(code) => respond(&mut stream, code, "application/json", "{}", ""),
                };
            }
            if req.route == "/api/debug-log" {
                let body: Result<String, u16> = self.permit(&req.token).and_then(|_| {
                    let dir = air_journal::dir().ok_or(404u16)?;
                    air_journal::read(dir).map_err(|_| 500u16)
                });
                return match body {
                    Ok(text) => respond(
                        &mut stream,
                        200,
                        "text/plain; charset=utf-8",
                        &text,
                        "Content-Disposition: attachment; filename=local-air-debug.log\r\n",
                    ),
                    Err(code) => respond(&mut stream, code, "application/json", "{}", ""),
                };
            }
            if let Some((kind, content)) = asset(&req.route) {
                return respond(&mut stream, 200, kind, content, "");
            }
        }
        let stop = req.post && matches!(req.route.as_str(), "/api/stop" | "/api/reset");
        let mut cookie = String::new();
        let mut unread = 0;
        let reply = if req.post && matches!(req.route.as_str(), "/api/ota/upload" | "/api/restore")
        {
            let mut body = req.body.as_slice().chain(&mut stream).take(req.len as u64);
            let reply = self.binary(&req, peer, &mut body);
            // The part that came with the headers has already left the socket.
            unread = body.limit().min((req.len - req.body.len()) as u64);
            reply
        } else {
            self.api(req, peer, &mut cookie)
        };
        let (status, body) = match reply {
            Ok(v) => (200, v.to_string()),
            Err(code) => (code, "{}".into()),
        };
        if self.live() || (stop && status == 200) {
            respond(&mut stream, status, "application/json", &body, &cookie)?;
            if unread > 0 {
                self.discard(&mut stream, unread, status);
            }
            if stop && status == 200 {
                self.active.store(false, Ordering::Release);
            }
        }
        Ok(())
    }
    fn events(&self, stream: &mut TcpStream, mut req: Input, peer: String) -> io::Result<()> {
        let Some(_slot) = self.streams.iter().find_map(|slot| slot.try_lock().ok()) else {
            return respond(stream, 503, "application/json", "{}", "");
        };
        req.route = req.route.replace("/events/", "/");
        let mut previous = None;
        let mut heartbeat = Instant::now();
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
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
            match stream.peek(&mut [0]) {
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
            // Reserve CPU before admitting the attempt. A busy worker must
            // not leave a peer marked as verifying or delay unrelated reads.
            let cpu = Slot::claim(&self.verifying).ok_or(503u16)?;
            let record = auth.admit(&peer, Instant::now())?;
            drop(auth);
            let ok = Auth::verify(&record, &form.username, &form.password);
            let mut auth = self.auth.lock().map_err(|_| 503u16)?;
            auth.settle(&peer, &record, ok, Instant::now())
                .map_err(|e| if e == 409 { 401 } else { e })?;
            drop(cpu);
            if auth.initial() {
                // Don't block existing sessions while the operator checks the LCD.
                drop(auth);
                self.confirm(peer, super::Purpose::Login)?;
                auth = self.auth.lock().map_err(|_| 503u16)?;
                if !auth.initial() {
                    return Err(403);
                }
            }
            *cookie = format!(
                "Set-Cookie: {COOKIE}{}; HttpOnly; SameSite=Strict; Path=/\r\n",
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
            (false, "/api/maintenance")
            | (
                true,
                "/api/ota/install" | "/api/ota/online" | "/api/ota/check" | "/api/ota/download",
            ) => {
                let permit = auth.permit(session);
                drop(auth);
                self.maintenance(req, peer, permit)
            }
            (true, "/api/logout") => {
                auth.logout(session);
                *cookie = format!(
                    "Set-Cookie: {COOKIE}; HttpOnly; SameSite=Strict; Path=/; Max-Age=0\r\n"
                );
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
                let _cpu = Slot::claim(&self.verifying).ok_or(503u16)?;
                let record = auth.admit(&peer, Instant::now())?;
                drop(auth);
                // Keep the slot until the new credential is committed and synced.
                let ok = Auth::verify(&record, "root", &form.current);
                let staged = ok.then(|| Auth::stage(&self.dir, &form.password));
                let mut auth = self.auth.lock().map_err(|_| 503u16)?;
                auth.settle(&peer, &record, ok, Instant::now())
                    .map_err(|e| if e == 401 { 403 } else { e })?;
                auth.session(&req.token).ok_or(401u16)?;
                let _write = self.reserve_write()?;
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
            (false, path) if path.starts_with("/api/history/") => {
                let permit = auth.permit(session);
                drop(auth);
                let result = self.archive.load(path);
                if !permit.valid(Instant::now()) {
                    return Err(401);
                }
                result
            }
            (false, "/api/status") => {
                drop(auth);
                let h = (self.health)();
                Ok(
                    json!({"locale":self.locale(),"qingping":true,"demo":h["demo"]==true,"connected":h["mqtt"]["connected"],"report":h["mqtt"]["report_token"].is_u64(),"revision":h["mqtt_revision"].as_u64().map(|n|n.to_string()),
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
                let permit = auth.permit(session);
                drop(auth);
                if req.route == "/api/mqtt" {
                    let h = (self.health)();
                    if h["mqtt_source"] != "profile" {
                        return Err(409);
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
                self.request(permit, req.route, body)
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
    fn verification_and_lcd_slots_reject_contention_and_release_on_drop() {
        let flag = AtomicBool::new(false);
        let first = Slot::claim(&flag).unwrap();
        assert!(Slot::claim(&flag).is_none());
        drop(first);
        assert!(Slot::claim(&flag).is_some());
        assert!(!flag.load(Ordering::Acquire));
    }
}
