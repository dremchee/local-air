use crate::{
    provider::{label, now, Source},
    Place, ZONES,
};
use anyhow::{ensure, Context, Result};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq)]
pub enum Route {
    Forecast(Option<u32>),
    Search(String, String),
}
fn decode(s: &str) -> Option<String> {
    let mut raw = s.bytes();
    let mut bytes = Vec::new();
    while let Some(c) = raw.next() {
        bytes.push(match c {
            b'+' => b' ',
            b'%' => {
                let a = (raw.next()? as char).to_digit(16)?;
                let b = (raw.next()? as char).to_digit(16)?;
                (16 * a + b) as u8
            }
            _ => c,
        })
    }
    String::from_utf8(bytes).ok()
}
pub fn route(path: &str) -> Option<Route> {
    if path == "/v1/forecast" {
        return Some(Route::Forecast(None));
    }
    if path.len() > 768 || !path.is_ascii() {
        return None;
    }
    let (endpoint, query) = path.split_once('?')?;
    let mut params = query.split('&').map(|p| p.split_once('='));
    let (key, v) = params.next()??;
    if endpoint == "/v1/forecast"
        && key == "id"
        && params.next().is_none()
        && !v.starts_with('0')
        && v.bytes().all(|b| b.is_ascii_digit())
    {
        return Some(Route::Forecast(Some(v.parse().ok()?)));
    }
    let (other, w) = params.next()??;
    if endpoint != "/v1/places" || params.next().is_some() {
        return None;
    }
    let (name, lang) = match (key, other) {
        ("name", "language") => (v, w),
        ("language", "name") => (w, v),
        _ => return None,
    };
    let name = decode(name)?;
    (matches!(lang, "ru" | "en" | "de" | "fr" | "es" | "pt" | "it" | "zh")
        && label(&name)
        && !name.contains('%'))
    .then(|| Route::Search(name, lang.into()))
}

struct Cached {
    issued: i64,
    deadline: Option<Instant>,
    place: Place,
    bytes: Arc<[u8]>,
}
impl Cached {
    fn fresh(&self, t: i64) -> bool {
        self.issued <= t
            && self.issued / 3600 == t / 3600
            && self.place.local(t).date() == self.place.local(self.issued).date()
            && self.deadline.is_none_or(|d| Instant::now() < d)
    }
}
type Entry = Arc<Mutex<Option<Cached>>>;
#[derive(Default)]
struct Cache(Mutex<VecDeque<(String, Entry)>>);
impl Cache {
    fn entry(&self, key: &str) -> Entry {
        let mut cache = self.0.lock().unwrap();
        let slot = cache
            .iter()
            .position(|(k, _)| k == key)
            .and_then(|i| cache.remove(i))
            .map(|(_, e)| e)
            .unwrap_or_default();
        cache.push_front((key.into(), Arc::clone(&slot)));
        cache.truncate(16);
        slot
    }
}
pub struct Relay {
    default: Place,
    source: Source,
    primary: Entry,
    ids: Cache,
    catalogue: Cache,
}
impl Relay {
    pub fn new(default: Place, source: Source) -> Self {
        Self {
            default,
            source,
            primary: Entry::default(),
            ids: Cache::default(),
            catalogue: Cache::default(),
        }
    }
    pub fn response(&self, route: Route, point: Option<&str>) -> Result<Arc<[u8]>> {
        let bytes = match route {
            Route::Search(name, language) => {
                Arc::from(serde_json::to_vec(&self.source.search(&name, &language)?)?)
            }
            Route::Forecast(id) => {
                let mut selected = self.default.clone();
                let slot = if let Some(id) = id {
                    self.ids.entry(&id.to_string())
                } else if let Some(raw) = point {
                    let mut parts = raw.split(',');
                    let zone = parts.next().unwrap();
                    ensure!(ZONES.lines().any(|z| z == zone), "unknown catalogue point");
                    selected = Place::new(
                        zone,
                        parts.next().context("latitude")?.parse()?,
                        parts.next().context("longitude")?.parse()?,
                        None,
                    )?;
                    ensure!(parts.next().is_none());
                    if self.default.name.is_none()
                        && zone == self.default.key
                        && selected.lat == self.default.lat
                        && selected.lon == self.default.lon
                    {
                        self.primary.clone()
                    } else {
                        self.catalogue.entry(raw)
                    }
                } else {
                    self.primary.clone()
                };
                // Only requests for this location wait for the upstream refresh.
                let mut entry = slot.lock().unwrap();
                if let Some(record) = entry.as_ref().filter(|v| v.fresh(now())) {
                    return Ok(record.bytes.clone());
                }
                if let Some(id) = id {
                    selected = self.source.by_id(id)?;
                }
                let report = self.source.forecast(&selected, id);
                let delay = if report["status"] != "ready" {
                    Some(60)
                } else if report["hourly"][0]["aqi"].is_null() || report["uv"].is_null() {
                    Some(300)
                } else {
                    None
                };
                let bytes: Arc<[u8]> = serde_json::to_vec(&report)?.into();
                ensure!(bytes.len() <= 12288);
                *entry = Some(Cached {
                    issued: report["issued_s"].as_i64().unwrap(),
                    deadline: delay.map(|d| Instant::now() + Duration::from_secs(d)),
                    place: selected,
                    bytes: bytes.clone(),
                });
                bytes
            }
        };
        ensure!(bytes.len() <= 12288);
        Ok(bytes)
    }
    pub fn client(&self, mut socket: TcpStream) -> Result<()> {
        let timeout = Duration::from_secs(5);
        socket.set_write_timeout(Some(timeout))?;
        let mut buf = [0u8; 8192];
        let mut n = 0;
        let end = Instant::now() + timeout;
        loop {
            socket.set_read_timeout(Some(end.saturating_duration_since(Instant::now())))?;
            let read = socket.read(&mut buf[n..])?;
            if read == 0 {
                return Ok(());
            }
            n += read;
            let mut headers = [httparse::EMPTY_HEADER; 48];
            let mut req = httparse::Request::new(&mut headers);
            if req.parse(&buf[..n])?.is_partial() {
                continue;
            }
            let point = req
                .headers
                .iter()
                .find(|h| h.name.eq_ignore_ascii_case("X-CGS1-City"))
                .map(|h| std::str::from_utf8(h.value))
                .transpose()?;
            let (status, body) = match req
                .path
                .and_then(route)
                .filter(|_| req.method == Some("GET"))
            {
                None => ("404 Not Found", Arc::from(&b"{}"[..])),
                Some(action) => match self.response(action, point) {
                    Ok(data) => ("200 OK", data),
                    Err(_) => ("503 Service Unavailable", Arc::from(&b"{}"[..])),
                },
            };
            write!(socket,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",body.len())?;
            socket.write_all(&body)?;
            return Ok(());
        }
    }
}
pub fn serve(listener: TcpListener, relay: Relay, device: Option<Ipv4Addr>) -> Result<()> {
    let server = Arc::new(relay);
    for conn in listener.incoming() {
        let socket = conn?;
        if device.is_some_and(|ip| socket.peer_addr().ok().is_none_or(|peer| peer.ip() != ip))
            || Arc::strong_count(&server) > 8
        {
            continue;
        }
        let worker = server.clone();
        thread::Builder::new().spawn(move || {
            let _ = worker.client(socket);
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expires_on_midnight_clock_change_or_retry_deadline() {
        let issued = "2026-12-15T18:14:00Z"
            .parse::<jiff::Timestamp>()
            .unwrap()
            .as_second();
        let mut record = Cached {
            issued,
            deadline: None,
            place: Place::catalogue("Asia/Katmandu", None, None).unwrap(),
            bytes: Arc::from([]),
        };
        assert!(record.fresh(issued + 15));
        assert!(!record.fresh(issued - 1));
        assert!(!record.fresh(issued + 60));
        assert!(!record.fresh(issued + 3600));
        record.deadline = Some(Instant::now());
        assert!(!record.fresh(issued));
    }

    #[test]
    fn fresh_forecast_reuses_the_serialized_body() -> Result<()> {
        let relay = Relay::new(
            Place::catalogue("Europe/Moscow", None, None)?,
            Source::Fixture,
        );
        let first = relay.response(Route::Forecast(None), None)?;
        let cached = relay.primary.lock().unwrap();
        assert!(Arc::ptr_eq(&first, &cached.as_ref().unwrap().bytes));
        Ok(())
    }

    #[test]
    fn unrelated_requests_do_not_share_a_refresh_lock() {
        let cache = Cache::default();
        let slot = cache.entry("a");
        let _busy = slot.lock().unwrap();
        assert!(cache.entry("b").try_lock().is_ok());
        assert!(Arc::ptr_eq(&slot, &cache.entry("a")));
        for n in 0..16 {
            cache.entry(&n.to_string());
        }
        assert!(!Arc::ptr_eq(&slot, &cache.entry("a")));
    }
}
