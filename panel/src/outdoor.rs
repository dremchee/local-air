mod geocoding;
mod provider_http;
pub(crate) fn fetch_custom(url: &str) -> Outcome {
    provider_http::fetch(url)
}
pub(crate) use provider_http::valid as valid_url;
mod service;
use crate::weather_provider::{Config, Kind};
use serde_json::Value;
pub use service::Service;
use std::fs::File;
use std::io::{Read, Write};
use std::net::{SocketAddr, SocketAddrV4, TcpStream};
use std::path::Path;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(20);
pub(crate) const REFRESH: Duration = Duration::from_secs(30 * 60);
const PARTIAL_REFRESH: Duration = Duration::from_secs(5 * 60);
const RETRY_MIN: Duration = Duration::from_secs(60);
const RETRY_MAX: Duration = Duration::from_secs(300);
const HEADER_LIMIT: usize = 4096;
const BODY_LIMIT: usize = 12_288;

pub type Period = (i64, time::Date, &'static str, Option<u32>);
type Outcome = Result<Value, ()>;

/// No feed, thread or request exists unless a weather endpoint is explicitly configured.
struct Outdoor {
    feed: Feed,
    next_poll: Option<Instant>,
}

impl Outdoor {
    fn accept(&mut self, nav: &mut crate::nav::Navigation, now: Instant, result: Outcome) -> bool {
        if result.is_err() && nav.retain_forecast() {
            self.feed.schedule_retry(now);
            return true;
        }
        let redraw = nav.outdoor_update(Some(result.as_ref().map_err(|_| ())));
        // Only the panel knows whether this city's report passed validation.
        if nav.outdoor_ready() {
            let delay = if nav.outdoor_partial() {
                PARTIAL_REFRESH
            } else {
                REFRESH
            };
            self.feed.next = Some(now + delay);
            self.feed.received = Some(now);
            self.feed.retry = RETRY_MIN;
        } else {
            self.feed.schedule_retry(now);
        }
        redraw
    }

    fn update(&mut self, nav: &mut crate::nav::Navigation, now: Instant) -> bool {
        use crate::{nav::Page, screen::Mode};
        let visible = nav.screen.mode == Mode::Saver
            || (nav.screen.mode == Mode::Active
                && matches!(nav.page, Page::Plus | Page::Forecast | Page::Summary));
        let details = nav.screen.mode == Mode::Active && nav.page == Page::Forecast;
        if details
            && !self.feed.details
            && matches!(self.feed.endpoint, Endpoint::OpenMeteo(_))
            && self
                .feed
                .received
                .is_some_and(|last| now.saturating_duration_since(last) >= RETRY_MIN)
        {
            self.feed.next = None;
            self.next_poll = None;
        }
        self.feed.details = details;
        if !visible {
            self.next_poll = None;
            // The city can change in Settings while the previous request is pending.
            if let Some(request) = &mut self.feed.request {
                if !request.obsolete && self.feed.hour != nav.outdoor_key() {
                    request.obsolete = true;
                }
            }
            return false;
        }
        let key = nav.outdoor_key();
        let changed = key != self.feed.hour;
        if !changed && self.next_poll.is_some_and(|next| now < next) {
            return false;
        }
        self.next_poll = Some(now + Duration::from_secs(1));
        // A validated next slot or a recent current-only observation covers
        // the hour boundary. Keep the original deadline, but let poll discard
        // a request started in the old hour.
        let retained = changed && nav.retain_forecast();
        if retained && self.feed.request.is_none() {
            self.feed.hour = key;
        }
        if let Some(result) = self.feed.poll(now, key, nav.screen.source_utc()) {
            return self.accept(nav, now, result);
        }
        if changed || key.is_none() {
            return retained || nav.outdoor_update(None);
        }
        // A clock rollback needs a new request. Normal observation expiry
        // leaves the scheduled refresh and any outstanding retry intact.
        if self.feed.request.is_none() && nav.outdoor_issue_in_future() {
            self.feed.schedule_retry(now);
        }
        nav.outdoor_tick()
    }
}

struct Request {
    worker: JoinHandle<Outcome>,
    obsolete: bool,
}

#[derive(Clone)]
enum Endpoint {
    OpenMeteo(Box<crate::location::Selection>),
    Relay(SocketAddrV4, Option<String>),
    Met(String),
    Url(String),
}

impl Endpoint {
    fn from_config(profile: &Config, city: crate::location::Selection) -> Option<Self> {
        if !profile.valid() {
            return None;
        }
        match profile.kind {
            Kind::OpenMeteoDirect => {
                city.coordinates()?;
                Some(Self::OpenMeteo(Box::new(city)))
            }
            Kind::OpenMeteo => {
                // The optional header keeps GET /v1/forecast compatible with older relays.
                // Online results use their more precise place ID instead.
                let point = match (city.place_id(), city.key(), city.coordinates()) {
                    (None, Some(zone), Some((lat, lon))) => Some(format!("{zone},{lat},{lon}")),
                    _ => None,
                };
                Some(Self::Relay(profile.url.parse().ok()?, point))
            }
            Kind::MetNorway => Some(Self::Met(profile.named_for(city)?)),
            Kind::Wttr | Kind::OpenWeather | Kind::WeatherApi => {
                Some(Self::Url(profile.named_for(city)?))
            }
            Kind::Local | Kind::Json => Some(Self::Url(profile.url_for(city)?)),
            _ => None,
        }
    }

    fn relay(&self) -> Option<SocketAddrV4> {
        match self {
            Self::Relay(addr, _) => Some(*addr),
            Self::Url(_) | Self::Met(_) | Self::OpenMeteo(_) => None,
        }
    }

    fn get(&self, geo_id: Option<u32>, utc: Option<i64>) -> Outcome {
        match self {
            Self::OpenMeteo(city) => {
                let deadline = Instant::now() + DEADLINE;
                crate::ui::forecast::open_meteo::load(**city, utc.ok_or(())?, |url| {
                    provider_http::fetch_json(
                        url,
                        remaining(deadline)?.min(Duration::from_secs(15)),
                    )
                })
            }
            Self::Relay(addr, point) => {
                let path = geo_id.map(|id| format!("/v1/forecast?id={id}"));
                fetch_at(
                    *addr,
                    Instant::now() + DEADLINE,
                    path.as_deref().unwrap_or("/v1/forecast"),
                    point.as_deref(),
                )
            }
            Self::Met(url) => provider_http::met_forecast(url),
            Self::Url(url) => provider_http::fetch(url),
        }
    }
}

struct Feed {
    endpoint: Endpoint,
    hour: Option<Period>,
    next: Option<Instant>,
    received: Option<Instant>,
    details: bool,
    retry: Duration,
    request: Option<Request>,
}

impl Feed {
    fn new(addr: SocketAddrV4) -> Option<Self> {
        if addr.port() == 0 || !(addr.ip().is_private() || addr.ip().is_loopback()) {
            return None;
        }
        Some(Self::with_endpoint(Endpoint::Relay(addr, None)))
    }

    fn with_endpoint(endpoint: Endpoint) -> Self {
        Self {
            endpoint,
            hour: None,
            next: None,
            received: None,
            details: false,
            retry: RETRY_MIN,
            request: None,
        }
    }

    fn load(path: &Path) -> Option<Self> {
        use rustix::fs::{open, Mode, OFlags};

        let fd = open(
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .ok()?;
        let file = File::from(fd);
        let info = file.metadata().ok()?;
        if !info.is_file() || info.len() > 64 {
            return None;
        }
        let mut contents = String::new();
        file.take(65).read_to_string(&mut contents).ok()?;
        if contents.len() > 64 {
            return None;
        }
        Self::new(contents.trim().parse().ok()?)
    }

    fn poll(&mut self, now: Instant, hour: Option<Period>, utc: Option<i64>) -> Option<Outcome> {
        if self.hour != hour {
            self.hour = hour;
            self.next = None;
            self.retry = RETRY_MIN;
            if let Some(request) = &mut self.request {
                request.obsolete = true;
            }
        }
        if let Some(request) = &self.request {
            if !request.worker.is_finished() {
                return None;
            }
            let request = self.request.take()?;
            let result = request.worker.join().unwrap_or(Err(()));
            if !request.obsolete {
                return Some(result);
            }
        }
        let (_, _, _, geo_id) = hour?;
        if self.next.is_some_and(|next| now < next) {
            return None;
        }
        let endpoint = self.endpoint.clone();
        match thread::Builder::new()
            .name("outdoor-feed".into())
            .spawn(move || endpoint.get(geo_id, utc))
        {
            Ok(worker) => {
                self.request = Some(Request {
                    worker,
                    obsolete: false,
                });
                None
            }
            Err(_) => Some(Err(())),
        }
    }

    fn schedule_retry(&mut self, now: Instant) {
        self.received = None;
        self.next = Some(now + self.retry);
        self.retry = (self.retry * 2).min(RETRY_MAX);
    }
}

fn remaining(deadline: Instant) -> Result<Duration, ()> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(());
    }
    Ok(remaining)
}

fn places_path(name: &str, language: &str) -> String {
    use std::fmt::Write as _;

    let mut path = String::from("/v1/places?name=");
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            path.push(char::from(byte));
        } else {
            write!(path, "%{byte:02X}").unwrap();
        }
    }
    write!(path, "&language={language}").unwrap();
    path
}

fn fetch(addr: SocketAddrV4, deadline: Instant, path: &str) -> Outcome {
    fetch_at(addr, deadline, path, None)
}

fn fetch_at(addr: SocketAddrV4, deadline: Instant, path: &str, point: Option<&str>) -> Outcome {
    let city = point
        .map(|v| format!("X-CGS1-City: {v}\r\n"))
        .unwrap_or_default();
    let mut stream =
        TcpStream::connect_timeout(&SocketAddr::V4(addr), remaining(deadline)?).map_err(|_| ())?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\n{city}Accept: application/json\r\nConnection: close\r\n\r\n"
    );
    let mut pending = request.as_bytes();
    while !pending.is_empty() {
        stream
            .set_write_timeout(Some(remaining(deadline)?))
            .map_err(|_| ())?;
        let written = stream.write(pending).map_err(|_| ())?;
        if written == 0 {
            return Err(());
        }
        pending = &pending[written..];
    }

    let mut response = Vec::new();
    let mut body = None;
    let mut buffer = [0; 1024];
    loop {
        stream
            .set_read_timeout(Some(remaining(deadline)?))
            .map_err(|_| ())?;
        let read = stream.read(&mut buffer).map_err(|_| ())?;
        if read == 0 {
            return Err(());
        }
        response.extend_from_slice(&buffer[..read]);
        if body.is_none() {
            if let Some(end) = response.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                if end + 4 > HEADER_LIMIT {
                    return Err(());
                }
                body = Some((end + 4, content_length(&response[..end])?));
            } else if response.len() >= HEADER_LIMIT {
                return Err(());
            }
        }
        if let Some((start, len)) = body {
            match response.len().cmp(&(start + len)) {
                std::cmp::Ordering::Less => {}
                std::cmp::Ordering::Greater => return Err(()),
                std::cmp::Ordering::Equal => {
                    remaining(deadline)?;
                    return serde_json::from_slice(&response[start..]).map_err(|_| ());
                }
            }
        }
    }
}

fn content_length(headers: &[u8]) -> Result<usize, ()> {
    let headers = std::str::from_utf8(headers).map_err(|_| ())?;
    let mut lines = headers.split("\r\n");
    let mut status = lines.next().ok_or(())?.splitn(3, ' ');
    if !matches!(status.next(), Some("HTTP/1.0" | "HTTP/1.1")) || status.next() != Some("200") {
        return Err(());
    }
    let mut length = None;
    let mut json = false;
    for line in lines {
        let (name, value) = line.split_once(':').ok_or(())?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^`_|~".contains(&byte))
            || value
                .bytes()
                .any(|byte| byte.is_ascii_control() && byte != b'\t')
        {
            return Err(());
        }
        let value = value.trim_matches([' ', '\t']);
        if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(());
            }
            let len = value.parse::<usize>().map_err(|_| ())?;
            if len > BODY_LIMIT {
                return Err(());
            }
            length = Some(len);
        } else if name.eq_ignore_ascii_case("content-type") {
            if json
                || !value.split(';').next().is_some_and(|media| {
                    media
                        .trim_matches([' ', '\t'])
                        .eq_ignore_ascii_case("application/json")
                })
            {
                return Err(());
            }
            json = true;
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("content-encoding")
        {
            return Err(());
        }
    }
    length.filter(|_| json).ok_or(())
}

#[cfg(test)]
mod tests;
