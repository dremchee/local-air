//! Read-only physical telemetry. The sensor thread never waits for HTTP or MQTT.
mod mqtt_settings;

use super::api::{self, Backend};
use local_air::{
    history::{
        archive::{valid_day_starts, Archive},
        Window,
    },
    live::{self, Feed},
    mqtt::Link,
    simulation::{Sensors, Status},
};
use serde_json::json;
use std::{
    collections::HashSet,
    error::Error,
    fs,
    io::{self, Write},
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
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.mode() & 0o077 != 0 || meta.len() > 4096 {
        return Err("expected a private, regular MQTT credentials file".into());
    }
    let text = fs::read_to_string(path)?;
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
        "pm25_enabled": sensors.pm25.status != Status::Disabled,
        "period_ms": sensors.co2.period_ms
    }})
}

fn health_status(s: &Sensors, clock_trusted: bool) -> &'static str {
    if [&s.co2, &s.temperature, &s.humidity, &s.tvoc, &s.pm25]
        .iter()
        .any(|r| matches!(r.status, Status::Abnormal | Status::Stale))
    {
        "degraded"
    } else if s.co2.polls == 0 {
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
                    eprintln!("HTTP unavailable: {e}");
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
                eprintln!("MQTT profile monitor unavailable");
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
mod tests {
    use super::*;

    fn calendar_query() -> String {
        let fields = (0_u64..31)
            .map(|day| (1_797_336_000 + day * 86400).to_string())
            .collect::<Vec<_>>();
        format!("/v1/history/30d?day_starts_s={}", fields.join(","))
    }

    #[test]
    fn calendar_query_requires_exactly_31_unsigned_seconds_and_a_current_last_day() {
        let path = calendar_query();
        let now = (1_797_336_000 + 29 * 86400) * 1000;
        let Some((false, HistoryWindow::ByDays(starts))) =
            history_window(path.as_bytes(), Some(now))
        else {
            panic!("expected calendar query");
        };
        assert_eq!(starts[29], now / 1000);
        let display = path.replace("/30d", "/display/30d");
        assert!(
            matches!(history_window(display.as_bytes(),Some(now)),Some((true,HistoryWindow::ByDays(ref days))) if days == &starts)
        );
        assert!(matches!(
            history_window(b"/v1/history/display/24h", Some(now)),
            Some((true, HistoryWindow::Fixed(Window::Day, None)))
        ));
        assert!(matches!(
            history_window(b"/v1/history/display/30d?day_offset_s=4500", Some(now)),
            Some((true, HistoryWindow::Fixed(Window::Month, Some(4500))))
        ));
        assert!(history_window(b"/v1/history/display/display/24h", Some(now)).is_none());
        assert!(history_window(path.as_bytes(), Some(now - 1)).is_none());
        for bad in [
            path.replace("/30d", "/24h"),
            path.rsplit_once(',').unwrap().0.to_owned(),
            format!("{path},"),
            format!("{path},1800014400"),
            format!("{path}&day_offset_s=0"),
            path.replace("1797336000", ""),
            path.replace("1797336000", "+1797336000"),
            path.replace("1797336000", "-1797336000"),
            path.replace("1797336000", "1797336000.0"),
            path.replace("1797336000", "18446744073709551616"),
        ] {
            assert!(history_window(bad.as_bytes(), Some(now)).is_none(), "{bad}");
            assert!(
                history_window(
                    bad.replace("/history/", "/history/display/").as_bytes(),
                    Some(now)
                )
                .is_none(),
                "{bad}"
            );
        }
    }

    #[test]
    fn cold_start_exposes_no_calendar_or_history_before_the_first_dated_poll() {
        use std::io::Read;
        let server = Physical {
            feed: Arc::new(Feed::default()),
            mqtt: Arc::new(Mutex::new(mqtt_settings::Status::initial(true, None))),
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let get = |path: &str, status: &str| {
            let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            server
                .get(listener.accept().unwrap().0, Some(path.as_bytes()))
                .unwrap();
            let mut response = String::new();
            client.read_to_string(&mut response).unwrap();
            let (headers, body) = response.split_once("\r\n\r\n").unwrap();
            assert!(headers.lines().next().unwrap().contains(status));
            serde_json::from_str::<serde_json::Value>(body).unwrap()
        };
        let state = get("/v1/state", "200 OK");
        assert_eq!(state["indices"], json!({"pmv":null,"poa":null}));
        assert_eq!(state["sensors"].as_object().unwrap().len(), 5);
        assert_eq!(state["clock_available"], false);
        assert_eq!(state["now_ms"], 0);
        let health = get("/health", "200 OK");
        assert_eq!(health.get("compensation"), Some(&serde_json::Value::Null));
        assert!(state.get("compensation").is_none());
        assert_eq!(health["clock_available"], false);
        assert_eq!(health["clock_trusted"], false);
        assert_eq!(health["status"], "starting");
        assert_eq!(health["mqtt_profile_pending"], true);
        assert_eq!(health["mqtt_profile_error"], false);
        for state in [
            mqtt_settings::ProfileState::Error,
            mqtt_settings::ProfileState::Ready,
        ] {
            server.mqtt.lock().unwrap().profile = state;
            let health = get("/health", "200 OK");
            assert!(health["mqtt"].is_null());
            assert_eq!(health["mqtt_profile_pending"], false);
            assert_eq!(
                health["mqtt_profile_error"],
                state == mqtt_settings::ProfileState::Error
            );
        }
        assert_eq!(state["history_day_offset"], true);
        assert_eq!(state["history_day_starts"], true);
        assert_eq!(state["history_display"], true);
        assert_eq!(
            get(&calendar_query(), "503 Service Unavailable")["error"],
            "clock_unavailable"
        );
        for path in [
            "/v1/history/24h?day_offset_s=0",
            "/v1/history/30d?day_offset_s=86400",
            "/v1/history/30d?day_offset_s=-86400",
            "/v1/history/30d?day_offset_s=0&other=1",
            "/v1/history/30d?day_offset_s=-2147483648",
            "/v1/history/30d?day_offset_s=",
        ] {
            assert_eq!(get(path, "404 Not Found")["error"], "not_found");
        }
        for path in [
            "/v1/history/24h",
            "/v1/history/30d",
            "/v1/history/30d?day_offset_s=-28800",
            "/v1/history/30d?day_offset_s=20700",
        ] {
            assert_eq!(
                get(path, "503 Service Unavailable")["error"],
                "clock_unavailable"
            );
        }
    }

    #[test]
    fn appliance_http_requires_its_fixed_loopback_port() {
        assert!(http_address(Ipv4Addr::LOCALHOST, 0, true).is_err());
        assert!(http_address(Ipv4Addr::new(192, 168, 0, 1), 18787, true).is_err());
        assert!(http_address(Ipv4Addr::LOCALHOST, 0, false).is_ok());
        let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = occupied.local_addr().unwrap().port();
        let address = http_address(Ipv4Addr::LOCALHOST, port, true).unwrap();
        assert_eq!(
            bind_http(address, None).unwrap_err().kind(),
            io::ErrorKind::AddrInUse
        );
        drop(occupied);
        assert_eq!(
            bind_http(address, None).unwrap().local_addr().unwrap(),
            address.into()
        );
    }

    #[test]
    fn mqtt_only_runs_in_station_and_dev_modes() {
        let parent = Some(["watchdog", "1", "app", "2"]);
        for explicit in [false, true] {
            assert!(mqtt_available(None, None, false, explicit));
            assert!(mqtt_available(parent, None, false, explicit));
            assert!(!mqtt_available(parent, Some(60), false, explicit));
            assert!(!mqtt_available(parent, Some(60), true, explicit));
        }
        assert!(!mqtt_available(None, Some(120), false, false));
        assert!(mqtt_available(None, Some(120), false, true));
    }

    #[test]
    fn pm_setting_follows_requested_state_even_when_power_is_not_confirmed() {
        let mut sensors = Feed::default().snapshot().sensors;
        assert_eq!(health_status(&sensors, true), "starting");
        assert_eq!(health_status(&sensors, false), "starting");
        sensors.co2.polls = 1;
        assert_eq!(health_status(&sensors, false), "degraded");
        assert_eq!(settings(&sensors)["settings"]["pm25_enabled"], false);
        assert_eq!(health_status(&sensors, true), "ok");
        for (status, health) in [
            (Status::Preparing, "ok"),
            (Status::Collecting, "ok"),
            (Status::Abnormal, "degraded"),
            (Status::Stale, "degraded"),
        ] {
            sensors.pm25.status = status;
            sensors.pm25.powered = status == Status::Collecting;
            assert_eq!(settings(&sensors)["settings"]["pm25_enabled"], true);
            assert_eq!(health_status(&sensors, true), health);
        }
    }
}
