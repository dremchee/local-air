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
    assert!(met_uri("https://api.met.no/weatherapi/locationforecast/2.0/complete?lat=1").is_none());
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
fn met_recovers_soon_after_a_server_error_and_keeps_the_forecast_for_revalidation() {
    let answers = [
        (
            "200 OK\r\nLast-Modified: Wed, 31 Dec 2025 23:50:00 GMT",
            "true",
        ),
        ("503 Service Unavailable", ""),
        ("429 Too Many Requests\r\nRetry-After: 1800", ""),
        ("200 OK", "{?!"),
        ("304 Not Modified", ""),
        ("403 Forbidden", ""),
    ];
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let uri = format!("http://{}/weather", listener.local_addr().unwrap())
        .parse::<Uri>()
        .unwrap();
    let server = thread::spawn(move || {
        for (i, (status, body)) in answers.into_iter().enumerate() {
            let (mut client, _) = listener.accept().unwrap();
            client.set_read_timeout(Some(TIMEOUT)).unwrap();
            let mut reader = BufReader::new(&client);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
            }
            let conditional = headers.to_ascii_lowercase().contains("if-modified-since:");
            assert_eq!(conditional, i > 0, "request {i}");
            let length = if status.starts_with("304") {
                String::new()
            } else {
                format!("Content-Length: {}\r\n", body.len())
            };
            write!(
                client,
                "HTTP/1.1 {status}\r\n{length}Connection: close\r\n\r\n{body}"
            )
            .unwrap();
        }
    });
    let mut cache = VecDeque::new();
    let start = Instant::now();
    let good = Ok(Value::Bool(true));
    // Minutes since the first request. The ones between the answers must not
    // reach the server.
    for (minute, expected) in [
        (0, good.clone()),
        (179, good.clone()),
        (181, Err(())),
        (185, Err(())),
        (192, Err(())),
        (215, Err(())),
        (223, Err(())),
        (234, good.clone()),
        (413, good.clone()),
        (415, Err(())),
        (590, Err(())),
    ] {
        let at = start + Duration::from_secs(minute * 60);
        assert_eq!(
            met_cached(&mut cache, uri.clone(), at),
            expected,
            "{minute}"
        );
    }
    server.join().unwrap();
    assert_eq!(cache.len(), 1);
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
