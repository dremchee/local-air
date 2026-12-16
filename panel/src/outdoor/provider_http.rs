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
const MET_USER_AGENT: &str = "Qingping-Local-Air/0.1 (CGS1; personal weather display)";
const MET_CACHE_CAPACITY: usize = 2;
// Locationforecast requires at least three hours outside the Nordic region.
const MET_MIN_INTERVAL: Duration = Duration::from_secs(3 * 60 * 60);
static MET_CACHE: Mutex<VecDeque<MetEntry>> = Mutex::new(VecDeque::new());

struct MetEntry {
    uri: Uri,
    body: Result<Box<[u8]>, ()>,
    last_modified: Option<HeaderValue>,
    retry_at: Instant,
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
            return decode_json(cache[index].body.as_deref().map_err(|_| ())?);
        }
        cache.remove(index)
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
    if let Some(last_modified) = previous
        .as_ref()
        .and_then(|entry| entry.last_modified.as_ref())
    {
        request = request.header(header::IF_MODIFIED_SINCE, last_modified);
    }

    let delay;
    let (body, last_modified) = match request.call() {
        Ok(mut response) => {
            delay = met_delay(response.headers());
            if response.status() == StatusCode::NOT_MODIFIED {
                previous.map_or((Err(()), None), |entry| (entry.body, entry.last_modified))
            } else if response.status().is_success() {
                let last_modified = response.headers().get(header::LAST_MODIFIED).cloned();
                (read_bytes(response.body_mut()), last_modified)
            } else {
                (Err(()), None)
            }
        }
        Err(_) => return Err(()),
    };
    let result = body.as_deref().map_err(|_| ()).and_then(decode_json);
    cache.push_back(MetEntry {
        uri,
        body: if result.is_ok() { body } else { Err(()) },
        last_modified: last_modified.filter(|_| result.is_ok()),
        retry_at: now.max(Instant::now()) + delay,
    });
    result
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
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn met_requests_only_the_fixed_https_endpoint() {
        let path = "/weatherapi/locationforecast/2.0/compact?lat=55.75&lon=37.62";
        assert!(met_uri(&format!("https://api.met.no{path}")).is_some());
        for origin in [
            "http://api.met.no",
            "https://api.met.no:444",
            "https://api.met.no.example.com",
            "https://api.met.no@localhost",
        ] {
            assert!(met_forecast(&format!("{origin}{path}")).is_err());
        }
        assert!(
            met_uri("https://api.met.no/weatherapi/locationforecast/2.0/complete?lat=1").is_none()
        );
    }

    #[test]
    fn met_reuses_fresh_data_then_revalidates_with_last_modified() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let uri = format!("http://{}/weather", listener.local_addr().unwrap())
            .parse::<Uri>()
            .unwrap();
        let modified = "Wed, 31 Dec 2025 23:50:00 GMT";
        let server = thread::spawn(move || {
            for revalidation in [false, true] {
                let (mut client, _) = listener.accept().unwrap();
                client.set_read_timeout(Some(TIMEOUT)).unwrap();
                let mut reader = BufReader::new(&client);
                let mut headers = String::new();
                loop {
                    let mut line = String::new();
                    assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    headers.push_str(&line);
                }
                let headers = headers.to_ascii_lowercase();
                assert!(headers.contains(&format!(
                    "user-agent: {}\r\n",
                    MET_USER_AGENT.to_ascii_lowercase()
                )));
                assert_eq!(
                    headers.contains(&format!(
                        "if-modified-since: {}\r\n",
                        modified.to_ascii_lowercase()
                    )),
                    revalidation
                );
                if revalidation {
                    write!(client, "HTTP/1.1 304 Not Modified\r\nDate: Thu, 01 Jan 2026 04:00:00 GMT\r\nExpires: Thu, 01 Jan 2026 08:00:00 GMT\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    write!(client, "HTTP/1.1 200 OK\r\nDate: Thu, 01 Jan 2026 00:00:00 GMT\r\nExpires: Thu, 01 Jan 2026 04:00:00 GMT\r\nLast-Modified: {modified}\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntrue").unwrap();
                }
            }
        });

        let mut cache = VecDeque::new();
        let start = Instant::now();
        for hour in [0, 3, 5, 8] {
            let at = start + Duration::from_secs(hour * 3600);
            assert_eq!(
                met_cached(&mut cache, uri.clone(), at),
                Ok(Value::Bool(true))
            );
        }
        server.join().unwrap();
    }

    #[test]
    fn only_accepts_https_or_private_literal_http() {
        for url in [
            "https://api.example.com/v1?city=123",
            "https://api.example.com:8443/weather",
            "http://192.168.3.4/",
            "http://127.0.0.1:8080/weather",
        ] {
            assert!(valid(url), "{url}");
        }
        for url in [
            "https:",
            "/weather",
            "http://api.example.com/",
            "http://8.8.8.8/",
            "http://169.254.169.254/",
            "http://100.64.1.1/",
            "http://[::1]/",
            "http://0177.0.0.1/",
            "file:///etc/hosts",
            "https://api.example.com:0/",
            "https://api.example.com:65536/",
            "https://api.example.com:invalid/",
            "https://api.example.com:/",
            "http://127.0.0.1:+80/",
            "https://@api.example.com/",
            "https://user:password@api.example.com/",
            "https://api.example.com/weather#fragment",
            "https://api.example.com/\r\nheader",
            "https://api.example.com/a b",
        ] {
            assert!(!valid(url), "{url}");
        }
    }

    fn serve(status_and_headers: &str, body: &[u8]) -> Result<Value, ()> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = body.to_vec();
        let headers = status_and_headers.to_owned();
        let worker = thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            client.set_read_timeout(Some(TIMEOUT)).unwrap();
            client.set_write_timeout(Some(TIMEOUT)).unwrap();
            let mut reader = BufReader::new(&client);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "GET /weather?x=3 HTTP/1.1\r\n");
            while line != "\r\n" {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            }
            write!(client, "HTTP/1.1 {headers}\r\nConnection: close\r\n\r\n").unwrap();
            // The client may close the connection as soon as it sees the status or size.
            let _ = client.write_all(&body);
        });
        let result = fetch(&format!("http://{addr}/weather?x=3"));
        worker.join().unwrap();
        result
    }

    #[test]
    fn reads_chunked_json_and_rejects_malformed_or_oversized_bodies() {
        assert_eq!(
            serve(
                "200 OK\r\nTransfer-Encoding: chunked",
                b"4\r\nnull\r\n0\r\n\r\n"
            ),
            Ok(Value::Null)
        );
        assert!(serve("200 OK\r\nContent-Length: 3", b"{?!").is_err());
        let mut too_large = b"null".to_vec();
        too_large.resize(BODY_LIMIT as usize, b' ');
        assert_eq!(serve("200 OK", &too_large), Ok(Value::Null));
        too_large.push(b' ');
        assert!(serve("200 OK", &too_large).is_err());
    }

    #[test]
    fn rejects_redirects_even_with_valid_json() {
        assert!(serve(
            "302 Found\r\nLocation: /elsewhere\r\nContent-Length: 4",
            b"null"
        )
        .is_err());
    }
}
