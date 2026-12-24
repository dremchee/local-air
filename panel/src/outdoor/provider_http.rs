use serde_json::Value;
use std::collections::VecDeque;
use std::io::Read;
use std::net::Ipv4Addr;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};

const URL_LIMIT: usize = 4096;
const HEADER_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: u64 = 128 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);

fn provider_uri(url: &str) -> Option<Uri> {
    if url.len() > URL_LIMIT
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
        || url.contains('#')
    {
        return None;
    }
    let uri: Uri = url.parse().ok()?;
    let authority = uri.authority()?;
    let host = uri.host()?;
    if authority.as_str().contains('@') || host.is_empty() {
        return None;
    }
    let port = authority.as_str().strip_prefix(host)?;
    if !port.is_empty() {
        let digits = port.strip_prefix(':')?;
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) || uri.port_u16()? == 0 {
            return None;
        }
    }

    match uri.scheme_str()? {
        "https" => Some(uri),
        "http" => {
            let ip: Ipv4Addr = host.parse().ok()?;
            (ip.is_private() || ip.is_loopback()).then_some(uri)
        }
        _ => None,
    }
}

pub(crate) fn valid(url: &str) -> bool {
    provider_uri(url).is_some()
}

pub(super) fn fetch(url: &str) -> Result<Value, ()> {
    if met_uri(url).is_some() {
        return met_forecast(url);
    }
    fetch_json(url, TIMEOUT)
}

pub(super) fn fetch_json(url: &str, timeout: Duration) -> Result<Value, ()> {
    let uri = provider_uri(url).ok_or(())?;
    let mut response = direct_agent(timeout)
        .get(uri)
        .header(header::ACCEPT, "application/json")
        .call()
        .map_err(|_| ())?;
    if !response.status().is_success() {
        return Err(());
    }
    decode_json(&read_bytes(response.body_mut())?)
}

fn direct_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .max_response_header_size(HEADER_LIMIT)
        .timeout_global(Some(timeout))
        .build()
        .new_agent()
}

fn read_bytes(body: &mut ureq::Body) -> Result<Box<[u8]>, ()> {
    let mut bytes = Vec::new();
    body.with_config()
        .limit(BODY_LIMIT + 1)
        .reader()
        .take(BODY_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    if bytes.len() as u64 > BODY_LIMIT {
        return Err(());
    }
    Ok(bytes.into_boxed_slice())
}

fn decode_json(bytes: &[u8]) -> Result<Value, ()> {
    serde_json::from_slice(bytes).map_err(|_| ())
}

const MET_PATH: &str = "/weatherapi/locationforecast/2.0/compact";
const MET_USER_AGENT: &str = "Local-Air/0.1 (CGS1; personal weather display)";
const MET_CACHE_CAPACITY: usize = 2;
// Locationforecast requires at least three hours outside the Nordic region.
const MET_MIN_INTERVAL: Duration = Duration::from_secs(3 * 60 * 60);
// Failures of the server are usually short. Its terms ask for fewer requests
// after 429, so this is longer than the ordinary retry of the panel.
const MET_RETRY: Duration = Duration::from_secs(10 * 60);
static MET_CACHE: Mutex<VecDeque<MetEntry>> = Mutex::new(VecDeque::new());

struct MetEntry {
    uri: Uri,
    body: Option<Box<[u8]>>,
    last_modified: Option<HeaderValue>,
    retry_at: Instant,
    // The last answer was an error. The body before it stays for revalidation.
    failed: bool,
}

fn met_uri(url: &str) -> Option<Uri> {
    let uri = provider_uri(url)?;
    (uri.scheme_str() == Some("https")
        && uri.authority()?.as_str() == "api.met.no"
        && uri.path() == MET_PATH
        && uri.query().is_some_and(|query| !query.is_empty()))
    .then_some(uri)
}

pub(super) fn met_forecast(url: &str) -> Result<Value, ()> {
    let uri = met_uri(url).ok_or(())?;
    // The calling worker holds the cache lock through revalidation. Both the
    // periodic worker and an explicit provider check can use the same entry.
    let mut cache = MET_CACHE.lock().map_err(|_| ())?;
    met_cached(&mut cache, uri, Instant::now())
}

fn met_cached(cache: &mut VecDeque<MetEntry>, uri: Uri, now: Instant) -> Result<Value, ()> {
    let previous = if let Some(index) = cache.iter().position(|entry| entry.uri == uri) {
        if now < cache[index].retry_at {
            let entry = &cache[index];
            return match &entry.body {
                Some(body) if !entry.failed => decode_json(body),
                _ => Err(()),
            };
        }
        Some(index)
    } else {
        if cache.len() >= MET_CACHE_CAPACITY {
            // Evict only expired entries so revisiting a cached URL can't
            // bypass its Expires deadline.
            let index = cache
                .iter()
                .position(|entry| now >= entry.retry_at)
                .ok_or(())?;
            cache.remove(index);
        }
        None
    };

    let mut request = direct_agent(TIMEOUT)
        .get(uri.clone())
        .config()
        .http_status_as_error(false)
        .build()
        .header(header::ACCEPT, "application/json")
        .header(header::USER_AGENT, MET_USER_AGENT);
    if let Some(last_modified) = previous.and_then(|i| cache[i].last_modified.as_ref()) {
        request = request.header(header::IF_MODIFIED_SINCE, last_modified);
    }

    // Without any answer the entry stays, so the next attempt may ask again.
    let mut response = request.call().map_err(|_| ())?;
    let status = response.status();
    let delay = met_delay(response.headers());
    let (body, last_modified) = match previous.and_then(|index| cache.remove(index)) {
        Some(entry) => (entry.body, entry.last_modified),
        None => (None, None),
    };
    let mut entry = MetEntry {
        uri,
        body,
        last_modified,
        retry_at: now,
        failed: true,
    };
    let mut result = Err(());
    let mut temporary = status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS;
    if status == StatusCode::NOT_MODIFIED {
        result = entry.body.as_deref().ok_or(()).and_then(decode_json);
    } else if status.is_success() {
        let last_modified = response.headers().get(header::LAST_MODIFIED).cloned();
        let body = read_bytes(response.body_mut());
        result = body.as_deref().map_err(|_| ()).and_then(decode_json);
        temporary = result.is_err();
        if let (Ok(body), true) = (body, result.is_ok()) {
            entry.body = Some(body);
            entry.last_modified = last_modified;
        }
    }
    entry.failed = result.is_err();
    let delay = if temporary {
        met_retry(response.headers())
    } else {
        delay
    };
    entry.retry_at = now.max(Instant::now()) + delay;
    cache.push_back(entry);
    result
}

/// `Retry-After` in seconds, within the bounds of a normal answer.
fn met_retry(headers: &HeaderMap) -> Duration {
    headers
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok()?.trim().parse().ok())
        .map_or(MET_RETRY, Duration::from_secs)
        .clamp(MET_RETRY, MET_MIN_INTERVAL)
}

fn met_delay(headers: &HeaderMap) -> Duration {
    fn seconds(headers: &HeaderMap, name: header::HeaderName) -> Option<i64> {
        let value = headers.get(name)?;
        let timestamp = jiff::fmt::rfc2822::DateTimeParser::new()
            .parse_timestamp(value.as_bytes())
            .ok()?;
        Some(timestamp.as_second())
    }

    let Some(expires) = seconds(headers, header::EXPIRES) else {
        return MET_MIN_INTERVAL;
    };
    let date = seconds(headers, header::DATE).unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_secs() as i64)
    });
    let remaining = u64::try_from(expires - date).unwrap_or(0);
    MET_MIN_INTERVAL.max(Duration::from_secs(remaining))
}

#[cfg(test)]
mod tests;
