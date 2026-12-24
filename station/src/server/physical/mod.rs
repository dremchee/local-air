//! Read-only physical telemetry. The sensor thread never waits for HTTP or MQTT.
mod mqtt_settings;

use super::api::{self, Backend};
use air_service::{
    history::{
        archive::{valid_day_starts, Archive},
        Window,
    },
    live::{self, Feed},
    model::{Sensors, Status},
    mqtt::Link,
};
use rustix::fs::{open, Mode, OFlags};
use serde_json::json;
use std::{
    collections::HashSet,
    error::Error,
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{
        atomic::{AtomicU16, Ordering},
        Arc, Mutex,
    },
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub struct Options {
    bind: Ipv4Addr,
    port: u16,
    mqtt: Option<CliMqtt>,
}

struct CliMqtt {
    address: SocketAddrV4,
    link: Arc<Link>,
}

fn private(s: &str) -> Result<Ipv4Addr> {
    let ip = s.parse::<Ipv4Addr>()?;
    if !(ip.is_private() || ip.is_loopback()) {
        return Err("expected a private IPv4 address".into());
    }
    Ok(ip)
}

fn credentials(path: &str) -> Result<(String, String)> {
    const MAX: u64 = 4096;
    let file = fs::File::from(open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY,
        Mode::empty(),
    )?);
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.mode() & 0o077 != 0 || meta.len() > MAX {
        return Err("expected a private, regular MQTT credentials file".into());
    }
    let mut text = String::new();
    file.take(MAX + 1).read_to_string(&mut text)?;
    if text.len() as u64 != meta.len() {
        return Err("MQTT credentials file changed while reading".into());
    }
    let mut lines = text.lines();
    match (lines.next(), lines.next(), lines.next()) {
        (Some(u), Some(p), None) if !u.is_empty() && !p.is_empty() => Ok((u.into(), p.into())),
        _ => Err("expected MQTT username and password on separate lines".into()),
    }
}

pub fn parse(args: &[String]) -> Result<Options> {
    let mut opts = Options {
        bind: Ipv4Addr::LOCALHOST,
        port: 8787,
        mqtt: None,
    };
    let mut host = Ipv4Addr::LOCALHOST;
    let mut port = None;
    let mut suffix = "cgs1";
    let mut auth = None;
    let mut discovery = false;
    let mut seen = HashSet::new();
    let mut iter = args.iter().map(String::as_str);
    while let Some(flag) = iter.next() {
        if !seen.insert(flag) {
            return Err("duplicate station option".into());
        }
        if flag == "--ha-discovery" {
            discovery = true;
            continue;
        }
        let v = iter
            .next()
            .filter(|v| !v.starts_with("--"))
            .ok_or("missing station option value")?;
        match flag {
            "--port" => opts.port = v.parse()?,
            "--http-bind" => opts.bind = private(v)?,
            "--mqtt-host" => host = private(v)?,
            "--mqtt-port" => port = Some(v.parse()?),
            "--mqtt-id" => suffix = v,
            "--mqtt-auth" => auth = Some(v),
            _ => return Err("unknown station option".into()),
        }
    }
    if let Some(port) = port {
        if opts.port == port && host == opts.bind {
            return Err("MQTT and HTTP address conflict".into());
        }
        opts.mqtt = Some(CliMqtt {
            address: SocketAddrV4::new(host, port),
            link: Arc::new(Link::station(
                host,
                port,
                suffix,
                discovery,
                auth.map(credentials).transpose()?,
            )?),
        });
    } else if discovery || seen.iter().any(|k| k.starts_with("--mqtt-")) {
        return Err("select --mqtt-port to enable MQTT".into());
    }
    Ok(opts)
}

struct Physical {
    feed: Arc<Feed>,
    mqtt: Arc<Mutex<mqtt_settings::Status>>,
}

fn settings(sensors: &Sensors) -> serde_json::Value {
    // Power can still be off while the enabled UART is starting or in error.
    json!({"version":1,"simulated":false,"settings":{
        "pm25_enabled": sensors.pm25.status != Status::Disabled || sensors.pm25.pm25_paused,
        "period_ms": sensors.co2.period_ms
    }})
}

fn health_status(s: &Sensors, clock_trusted: bool) -> &'static str {
    if [&s.co2, &s.temperature, &s.humidity, &s.tvoc, &s.pm25]
        .iter()
        .any(|r| matches!(r.status, Status::Abnormal | Status::Stale))
    {
        "degraded"
    } else if !s.polled() {
        "starting"
    } else if !clock_trusted {
        "degraded"
    } else {
        "ok"
    }
}

enum HistoryWindow {
    Fixed(Window, Option<i32>),
    ByDays(Box<[u64; 31]>),
}

fn history_window(path: &[u8], now_ms: Option<u64>) -> Option<(bool, HistoryWindow)> {
    let path = path.strip_prefix(b"/v1/history/")?;
    let display = path.strip_prefix(b"display/");
    parse_window(display.unwrap_or(path), now_ms).map(|w| (display.is_some(), w))
}

fn parse_window(path: &[u8], now_ms: Option<u64>) -> Option<HistoryWindow> {
    use HistoryWindow::{ByDays, Fixed};
    match path {
        b"24h" => Some(Fixed(Window::Day, None)),
        b"30d" => Some(Fixed(Window::Month, None)),
        _ => {
            let query = std::str::from_utf8(path.strip_prefix(b"30d?")?).ok()?;
            if let Some(raw) = query.strip_prefix("day_offset_s=") {
                let seconds = raw.parse::<i32>().ok()?;
                return (seconds.unsigned_abs() < 86400)
                    .then_some(Fixed(Window::Month, Some(seconds)));
            }
            let mut fields = query.strip_prefix("day_starts_s=")?.split(',');
            let mut starts = Box::new([0; 31]);
            for start in starts.iter_mut() {
                let field = fields.next()?;
                if !field.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                *start = field.parse().ok()?;
            }
            (fields.next().is_none() && valid_day_starts(&starts, now_ms)).then_some(ByDays(starts))
        }
    }
}

impl Backend for Physical {
    fn get(&self, mut stream: TcpStream, path: Option<&[u8]>) -> io::Result<()> {
        let s = self.feed.snapshot();
        let body = match path {
            Some(b"/v1/state") => serde_json::to_vec(&s)?,
            Some(b"/v1/settings") => serde_json::to_vec(&settings(&s.sensors))?,
            Some(b"/health") => {
                let online = fs::read_to_string("/sys/class/net/wlan0/operstate")
                    .is_ok_and(|s| s.trim() == "up");
                let mqtt = self.mqtt.lock().unwrap().clone();
                serde_json::to_vec(
                    &json!({"simulated":false,"status":health_status(&s.sensors, s.clock_trusted),
                    "polls":s.sensors.co2.polls,"wifi_link":online,"clock_trusted":s.clock_trusted,
                    "clock_available":s.clock_available,"time_sync":s.time_sync,
                    "history_error":s.history_error,
                    "time_sync_source":s.time_sync_source,"time_sync_error":s.time_sync_error,
                    "compensation":s.compensation,
                    "mqtt":mqtt.link.as_ref().map(|link| link.health()),
                    "mqtt_source":mqtt.source,"mqtt_qingping":true,
                    "mqtt_profile_error":mqtt.profile == mqtt_settings::ProfileState::Error,
                    "mqtt_profile_pending":mqtt.profile == mqtt_settings::ProfileState::Pending,
                    "mqtt_revision":mqtt.revision}),
                )?
            }
            Some(path) if path.starts_with(b"/v1/history/") => {
                let Some((display, window)) =
                    history_window(path, s.clock_available.then_some(s.now_ms))
                else {
                    return api::respond(&mut stream, "404 Not Found", br#"{"error":"not_found"}"#);
                };
                if !s.clock_available {
                    return api::respond(
                        &mut stream,
                        "503 Service Unavailable",
                        br#"{"error":"clock_unavailable"}"#,
                    );
                }
                let data =
                    Archive::read_only(Path::new(device_paths::HISTORY)).and_then(
                        |db| match window {
                            HistoryWindow::Fixed(window, offset) if display => {
                                db.display_history_with_offset(s.now_ms, window, offset)
                            }
                            HistoryWindow::ByDays(starts) if display => {
                                db.display_history_by_days(s.now_ms, &starts)
                            }
                            HistoryWindow::Fixed(window, offset) => {
                                db.history_with_offset(s.now_ms, window, offset)
                            }
                            HistoryWindow::ByDays(starts) => db.history_by_days(s.now_ms, &starts),
                        },
                    );
                match data {
                    Ok(mut v) if display && s.history_pending => {
                        v["history_pending"] = json!(true);
                        serde_json::to_vec(&v)?
                    }
                    Ok(v) => serde_json::to_vec(&v)?,
                    Err(_) => {
                        return api::respond(
                            &mut stream,
                            "503 Service Unavailable",
                            br#"{"error":"history_unavailable"}"#,
                        )
                    }
                }
            }
            _ => return api::respond(&mut stream, "404 Not Found", br#"{"error":"not_found"}"#),
        };
        api::respond(&mut stream, "200 OK", &body)
    }
}

// Timed standalone runs include the one-shot boot trial. Never inherit a
// saved broker there, even when the previous interactive session enabled it.
fn mqtt_available(
    parent: Option<[&str; 4]>,
    duration: Option<u64>,
    record: bool,
    explicit: bool,
) -> bool {
    !record && (duration.is_none() || (parent.is_none() && explicit))
}

fn http_address(bind: Ipv4Addr, port: u16, appliance: bool) -> io::Result<SocketAddrV4> {
    if appliance && (!bind.is_loopback() || port == 0) {
        return Err(io::Error::other(
            "appliance HTTP requires a fixed loopback port",
        ));
    }
    Ok(SocketAddrV4::new(bind, port))
}

fn bind_http(address: SocketAddrV4, broker: Option<SocketAddrV4>) -> io::Result<TcpListener> {
    let listener = TcpListener::bind(address)?;
    let bound = listener.local_addr()?;
    if broker.is_some_and(|broker| bound == broker.into()) {
        // Hold the first listener during the second bind so the OS cannot
        // reassign the CLI broker's port when HTTP requested port zero.
        return TcpListener::bind(address);
    }
    Ok(listener)
}

pub fn run(
    parent: Option<[&str; 4]>,
    duration: Option<u64>,
    opts: Options,
    record: bool,
) -> Result<()> {
    let appliance = !record
        && parent.is_none()
        && duration.is_none()
        && std::env::var_os("LOCAL_AIR_SUPERVISED").is_some_and(|v| v == "1")
        && std::env::var_os("LOCAL_AIR_APPLIANCE").is_some_and(|v| v == "1");
    let address = http_address(opts.bind, opts.port, appliance)?;
    live::check_ownership(parent)?;
    let feed = Arc::new(Feed::default());
    let enable_mqtt = mqtt_available(parent, duration, record, opts.mqtt.is_some());
    let cli = opts.mqtt.filter(|_| enable_mqtt);
    let mqtt = Arc::new(Mutex::new(mqtt_settings::Status::initial(
        enable_mqtt,
        cli.as_ref().map(|cli| cli.link.clone()),
    )));
    let backend = Arc::new(Physical {
        feed: feed.clone(),
        mqtt: mqtt.clone(),
    });
    let broker = cli.as_ref().map(|cli| cli.address);
    let http_port = Arc::new(AtomicU16::new(opts.port));
    let bound_port = http_port.clone();
    let listen = move || -> io::Result<()> {
        let listener = bind_http(address, broker)?;
        let bound = listener.local_addr()?;
        api::serve(listener, backend.clone())?;
        bound_port.store(bound.port(), Ordering::Relaxed);
        if appliance {
            let _ = writeln!(io::stdout().lock(), "http://{bound}/v1/state");
        } else {
            println!("http://{bound}/v1/state");
        }
        Ok(())
    };
    if appliance || parent.is_some() || duration.is_some() {
        // A supervised panel must never attach to an unrelated listener on our port.
        listen()?;
    } else {
        // A private address can be assigned later by DHCP. Keep sampling and
        // archiving even if the requested listener is temporarily unavailable.
        std::thread::Builder::new()
            .name("http-bind".into())
            .spawn(move || {
                while let Err(e) = listen() {
                    air_journal::report!("HTTP unavailable: {e}");
                    std::thread::sleep(std::time::Duration::from_secs(10));
                }
            })?;
    }
    let mut _publisher = None;
    let mut _monitor = None;
    if let Some(cli) = cli {
        _publisher = Some(cli.link.start(feed.clone().publisher())?);
    } else if enable_mqtt {
        let source = feed.clone().publisher();
        match mqtt_settings::Monitor::start(
            mqtt_profile::DIR.into(),
            opts.bind,
            http_port,
            Arc::new(move || source().into()),
            mqtt.clone(),
            std::env::current_dir().ok().filter(|dir| {
                appliance
                    && std::env::var_os("LOCAL_AIR_SHUTDOWN_DIR").as_deref()
                        == Some(dir.as_os_str())
            }),
        ) {
            Ok(monitor) => _monitor = Some(monitor),
            Err(_) => {
                mqtt.lock().unwrap().profile = mqtt_settings::ProfileState::Error;
                air_journal::report!("MQTT profile monitor unavailable");
            }
        }
    }

    match (record, parent, duration) {
        (true, Some([wd, wt, app, at]), Some(t)) => live::record(wd, wt, app, at, t, &feed),
        (false, _, _) => live::station(parent, duration, &feed),
        _ => Err("expected a supervised recording".into()),
    }
}

#[cfg(test)]
mod tests;
