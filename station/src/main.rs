#![forbid(unsafe_code)]
mod server;

use air_service::{
    history::Window,
    mqtt::Link,
    simulation::{
        storage::{Database, Recorder},
        Scenario,
    },
};
use server::{api, physical};
use std::{
    env,
    io::{self, Write},
    net::{Ipv4Addr, TcpListener},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

// Keep simulation and hardware trials in desktop and development builds.
const DEV_TOOLS: bool = !cfg!(all(
    feature = "compact-firmware",
    target_arch = "arm",
    target_os = "linux"
));

const HELP: &str = if DEV_TOOLS {
    "air-service --setup-station | --device-history [24h|30d] | --station (dedicated CGS1 only)
air-service --appliance (CGS1 boot launcher only, panel and station on localhost:18787)
air-service --wifi-status | --supervise (same network options as --station)
    --station [--duration SECONDS] [--port 8787] [--http-bind PRIVATE_IP] [--mqtt-port PORT [--mqtt-host PRIVATE_IP]
              [--mqtt-id ID] [--mqtt-auth FILE] [--ha-discovery]]
air-service --station-handoff WD START APP START --duration SECONDS (supervised trial)
air-service --battery-check (read-only CGS1 battery trial preflight)
air-service --dev-handoff WD START APP START (supervised development session, localhost:18787)
air-service --appliance-pm25-off (autonomous guard recovery only)
air-service --pm25-cleanup WD START APP START (guarded development recovery only)
air-service --observe --duration SECONDS --db NEW_FILE (5..300 s, CGS1, read-only sensor trace)
air-service --record-handoff WD START APP START --duration SECONDS (guarded CGS1 trial only)
air-service --probe-co2 (one CO2 read, requires a free powered sensor, no SnowApp/watchdog)
air-service --simulate [--scenario warm|cold|restart|faults|power|reset|day] [--pm25-off|--pm25-on]
    [--db PATH] (default: in memory)
    [--port 8787] [--speed 1..120] [--duration SECONDS] [--mqtt-port PORT [--mqtt-id NAME] [--ha-discovery]]
    OR --at-ms 0..2592000000 [--history 24h|30d] (single JSON result, no listener)
    OR --history 24h|30d (last saved window)

Read-only HTTP on 127.0.0.1: GET /v1/state, /v1/settings, /v1/history/{24h,30d}, /health
--port 0 picks a free port. --duration is real time. MQTT is opt-in. Simulation is loopback only. Simulation never connects to physical sensors."
} else {
    "air-service --setup-station | --device-history [24h|30d] | --wifi-status
air-service --appliance | --appliance-pm25-off | --station | --supervise (CGS1 only)"
};

struct Options {
    scenario: Option<Scenario>,
    pm_enabled: Option<bool>,
    db: Option<PathBuf>,
    history: Option<Window>,
    port: u16,
    speed: Option<u64>,
    duration: Option<Duration>,
    at: Option<u64>,
    mqtt: Option<Arc<Link>>,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, &'static str> {
    let mut options = Options {
        scenario: None,
        pm_enabled: None,
        db: None,
        history: None,
        port: 8787,
        speed: None,
        duration: None,
        at: None,
        mqtt: None,
    };
    let mut args = args.into_iter();
    let mut mqtt_port = None;
    let mut mqtt_id = None;
    let mut ha_discovery = false;
    let mut simulation = false;
    let mut service_flags = false;
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or("missing option value");
        match flag.as_str() {
            "--simulate" => simulation = true,
            "--scenario" => {
                options.scenario = Some(
                    serde_json::from_value(serde_json::Value::String(value()?))
                        .map_err(|_| "unknown scenario")?,
                );
            }
            "--pm25-off" | "--pm25-on" => {
                if options.pm_enabled.replace(flag == "--pm25-on").is_some() {
                    return Err("select one PM2.5 setting");
                }
            }
            "--db" => {
                let path = value()?;
                if path.is_empty() || path.starts_with("--") || options.db.is_some() {
                    return Err("expected one database file");
                }
                options.db = Some(path.into());
            }
            "--history" => {
                options.history = Some(match value()?.as_str() {
                    "24h" => Window::Day,
                    "30d" => Window::Month,
                    _ => return Err("expected --history 24h or 30d"),
                })
            }
            "--at-ms" => {
                let t = value()?.parse().map_err(|_| "invalid --at-ms")?;
                if t > 2_592_000_000 {
                    return Err("--at-ms exceeds 30 days");
                }
                options.at = Some(t);
            }
            "--mqtt-port" => {
                service_flags = true;
                if mqtt_port
                    .replace(value()?.parse().map_err(|_| "invalid MQTT port")?)
                    .is_some()
                {
                    return Err("specify one MQTT port");
                }
            }
            "--ha-discovery" => ha_discovery = true,
            "--mqtt-id" => {
                if mqtt_id.replace(value()?).is_some() {
                    return Err("specify one MQTT id");
                }
            }
            "--port" => {
                service_flags = true;
                options.port = value()?.parse().map_err(|_| "invalid port")?;
            }
            "--speed" => {
                service_flags = true;
                let speed = value()?.parse().map_err(|_| "invalid speed")?;
                options.speed = Some(speed);
                if !(1..=120).contains(&speed) {
                    return Err("--speed must be 1..120");
                }
            }
            "--duration" => {
                service_flags = true;
                let seconds = value()?.parse().map_err(|_| "invalid duration")?;
                if seconds == 0 {
                    return Err("--duration must be positive");
                }
                options.duration = Some(Duration::from_secs(seconds));
            }
            _ => return Err("unknown option"),
        }
    }
    if !simulation {
        return Err("explicit --simulate required");
    }
    if (options.at.is_some() || options.history.is_some()) && service_flags {
        return Err("snapshot/history cannot take server options");
    }
    if let Some(port) = mqtt_port {
        if port == options.port {
            return Err("HTTP and MQTT need different ports");
        }
        options.mqtt = Some(Arc::new(Link::new(
            port,
            mqtt_id.as_deref().unwrap_or("cgs1"),
            ha_discovery,
        )?));
    } else if mqtt_id.is_some() || ha_discovery {
        return Err("--mqtt-id and --ha-discovery require --mqtt-port");
    }
    Ok(options)
}

fn run(options: Options) -> Result<(), Box<dyn std::error::Error>> {
    // A failed bind must not change saved preferences.
    let listener = if options.at.is_none() && options.history.is_none() {
        Some(TcpListener::bind((Ipv4Addr::LOCALHOST, options.port))?)
    } else {
        None
    };
    let mut db = Database::open(options.db.as_deref())?;
    let saved = db.settings()?;
    let mut settings = saved;
    if let Some(scenario) = options.scenario {
        settings.scenario = scenario;
    }
    if let Some(enabled) = options.pm_enabled {
        settings.pm25_enabled = enabled;
    }
    if let Some(speed) = options.speed {
        settings.speed = speed;
    }
    let latest = db.latest(settings.scenario)?;
    let mut recorder = Recorder::new(settings, latest);

    let Some(listener) = listener else {
        let mut out = io::stdout().lock();
        let t = options.at.unwrap_or(latest);
        let snapshot = if options.at.is_some() {
            let s = recorder.advance_to(t);
            recorder.flush(&mut db)?;
            if settings != saved {
                db.save_settings(settings)?;
            }
            Some(s)
        } else {
            None
        };
        if let Some(window) = options.history {
            serde_json::to_writer(&mut out, &db.history(settings.scenario, t, window)?)?;
        } else if let Some(snapshot) = snapshot {
            serde_json::to_writer_pretty(&mut out, &snapshot)?;
        }
        writeln!(out)?;
        return Ok(());
    };
    if settings != saved {
        db.save_settings(settings)?;
    }
    let address = listener.local_addr()?;
    let store = Arc::new(api::Store::new(
        recorder.advance_to(latest),
        settings,
        db,
        options.mqtt.clone(),
    ));
    api::serve(listener, Arc::clone(&store))?;
    let _publisher = options
        .mqtt
        .map(|link| {
            let source = Arc::clone(&store);
            link.start(move || source.state.lock().unwrap().0)
        })
        .transpose()?;
    println!("http://{address}/v1/state");
    io::stdout().flush()?;
    let start = Instant::now();
    let tick = Duration::from_millis((100 / settings.speed).max(5));
    let mut retry = Duration::ZERO;
    loop {
        let elapsed = start.elapsed();
        let finished = options.duration.is_some_and(|end| elapsed >= end);
        let time = options.duration.map_or(elapsed, |end| elapsed.min(end));
        let snapshot = recorder.advance_to(latest + time.as_millis() as u64 * settings.speed);
        if recorder.has_pending() && (finished || elapsed >= retry) {
            if let Err(e) = recorder.flush(&mut store.db.lock().unwrap()) {
                if finished {
                    return Err(e.into());
                }
                air_journal::report!("history write failed, retrying in 5s: {e}");
                retry = elapsed + Duration::from_secs(5);
            }
        }
        *store.state.lock().unwrap() = (snapshot, recorder.has_pending());
        if finished {
            return Ok(());
        }
        thread::sleep(tick);
    }
}

/// The opt-in debug journal of a long-running process on the device.
fn journal(process: &'static str) {
    if cfg!(target_os = "linux") {
        air_journal::init(std::path::Path::new(device_paths::ROOT), process);
    }
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1).peekable();
    if args
        .peek()
        .is_some_and(|s| s == archive_backup::channel::FLAG)
    {
        return if args.count() == 1 && archive_backup::channel::serve().is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if args.peek().is_some_and(|s| s == "--device-layout") {
        println!("{}", device_paths::LAYOUT);
        return ExitCode::SUCCESS;
    }
    if args.peek().is_some_and(|s| s == "--help" || s == "-h") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args.peek().is_some_and(|s| {
        matches!(
            s.as_str(),
            "--setup-station"
                | "--station"
                | "--supervise"
                | "--appliance"
                | "--wifi-status"
                | "--appliance-pm25-off"
                | "--device-history"
        ) || DEV_TOOLS
            && matches!(
                s.as_str(),
                "--station-handoff"
                    | "--dev-handoff"
                    | "--battery-check"
                    | "--pm25-cleanup"
                    | "--observe"
                    | "--probe-co2"
                    | "--probe-co2-handoff"
                    | "--record-handoff"
            )
    }) {
        let args: Vec<_> = args.collect();
        let result = match args.as_slice() {
            [flag] if flag == "--setup-station" => air_service::live::setup(),
            [flag, w] if flag == "--device-history" && w == "24h" => {
                air_service::live::window(Window::Day)
            }
            [flag, w] if flag == "--device-history" && w == "30d" => {
                air_service::live::window(Window::Month)
            }
            [flag] if flag == "--device-history" => air_service::live::summary(),
            [flag] if flag == "--appliance" => {
                journal("supervisor");
                air_service::supervisor::appliance::run()
            }
            [flag] if flag == "--wifi-status" => air_service::supervisor::status(),
            [flag, args @ ..] if flag == "--supervise" => {
                if let Err(e) = physical::parse(args) {
                    air_journal::report!("station options: {e}");
                    return ExitCode::from(2);
                }
                journal("supervisor");
                air_service::supervisor::run(args)
            }
            [flag, opts @ ..] if flag == "--station" => {
                let (duration, opts) = match opts {
                    [key, secs, rest @ ..] if key == "--duration" => {
                        let Ok(seconds @ 60..=3600) = secs.parse::<u64>() else {
                            return ExitCode::from(2);
                        };
                        (Some(seconds), rest)
                    }
                    _ => (None, opts),
                };
                let opts = match physical::parse(opts) {
                    Ok(o) => o,
                    Err(e) => {
                        air_journal::report!("station options: {e}");
                        return ExitCode::from(2);
                    }
                };
                journal("station");
                physical::run(None, duration, opts, false)
            }
            [flag] if flag == "--appliance-pm25-off" => air_service::live::appliance_pm25_off(),
            _ if !DEV_TOOLS => return ExitCode::from(2),
            [flag] if flag == "--battery-check" => air_service::live::battery_preflight(),
            [flag, wd, wt, app, at, key, secs, opts @ ..]
                if matches!(flag.as_str(), "--record-handoff" | "--station-handoff")
                    && key == "--duration" =>
            {
                let Ok(duration @ 60..=3600) = secs.parse::<u64>() else {
                    return ExitCode::from(2);
                };
                let opts = match physical::parse(opts) {
                    Ok(o) => o,
                    Err(e) => {
                        air_journal::report!("station options: {e}");
                        return ExitCode::from(2);
                    }
                };
                physical::run(
                    Some([wd, wt, app, at]),
                    Some(duration),
                    opts,
                    flag == "--record-handoff",
                )
            }
            [flag, wd, wt, app, at] if flag == "--dev-handoff" => {
                let opts = physical::parse(&["--port".into(), "18787".into()])
                    .expect("fixed loopback options");
                physical::run(Some([wd, wt, app, at]), None, opts, false)
            }
            [flag, wd, wt, app, at] if flag == "--pm25-cleanup" => {
                air_service::live::pm25_cleanup([wd, wt, app, at])
            }
            [flag, wd, wd_start, app, app_start] if flag == "--probe-co2-handoff" => {
                air_service::live::probe_handoff(wd, wd_start, app, app_start)
            }
            [flag] if flag == "--probe-co2" => air_service::live::probe_co2(),
            [flag, duration, secs, db, path]
                if flag == "--observe"
                    && duration == "--duration"
                    && db == "--db"
                    && !path.starts_with("--") =>
            {
                let Ok(n) = secs.parse() else {
                    air_journal::report!("{HELP}");
                    return ExitCode::from(2);
                };
                air_service::live::observe(Duration::from_secs(n), path.into())
            }
            _ => {
                air_journal::report!("{HELP}");
                return ExitCode::from(2);
            }
        };
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                air_journal::report!("air-service: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if !DEV_TOOLS {
        eprintln!("{HELP}");
        return ExitCode::from(2);
    }
    let options = match parse(args) {
        Ok(o) => o,
        Err(e) => {
            air_journal::report!("{e}\n{HELP}");
            return ExitCode::from(2);
        }
    };
    if let Err(e) = run(options) {
        air_journal::report!("air-service: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
