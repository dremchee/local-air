//! Exercise the unmodified air-service executable with a private test broker.
use super::*;
use socket2::{Domain, Socket, Type};
const ROOT: &str = "local-air/sim/local_air_sim_lab";
const CONFIG: &str = "homeassistant/sensor/local_air_sim_lab";

struct Broker<'a> {
    docker: Option<&'a str>,
    cwd: &'a Path,
    native: Option<Worker>,
    reservation: Option<Socket>,
    port: u16,
    listener: Option<WorkerThread>,
}
struct WorkerThread(std::sync::mpsc::Sender<()>, Option<thread::JoinHandle<()>>);
impl Drop for WorkerThread {
    fn drop(&mut self) {
        let _ = self.0.send(());
        if let Some(t) = self.1.take() {
            let _ = t.join();
        }
    }
}
impl<'a> Broker<'a> {
    fn reserve(cwd: &'a Path, docker: Option<&'a str>) -> Result<Self> {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, None)?;
        socket.bind(&std::net::SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0).into())?;
        let port = socket
            .local_addr()?
            .as_socket_ipv4()
            .context("loopback")?
            .port();
        if docker.is_none() {
            for cmd in ["mosquitto", "mosquitto_pub", "mosquitto_sub"] {
                ensure!(
                    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                        .any(|p| p.join(cmd).is_file()),
                    "--native needs {cmd}"
                );
            }
            fs::write(
                cwd.join("mosquitto.conf"),
                format!("listener {port} 127.0.0.1\nallow_anonymous true\npersistence false\n"),
            )?;
        }
        Ok(Self {
            docker,
            cwd,
            native: None,
            reservation: Some(socket),
            port,
            listener: None,
        })
    }
    fn start(&mut self) -> Result<()> {
        if let Some(id) = self.docker {
            let Some(socket) = self.reservation.take() else {
                docker(&["start", id])?;
                return Ok(());
            };
            socket.listen(16)?;
            socket.set_nonblocking(true)?;
            let listener = TcpListener::from(socket);
            let (stop, rx) = std::sync::mpsc::channel();
            let id = id.to_owned();
            let handle = thread::spawn(move || {
                while rx.try_recv().is_err() {
                    if let Ok((client, _)) = listener.accept() {
                        let id = id.clone();
                        thread::spawn(move || {
                            let _ = bridge(client, &id);
                        });
                    } else {
                        sleep(Duration::from_millis(20));
                    }
                }
            });
            self.listener = Some(WorkerThread(stop, Some(handle)));
        } else {
            self.reservation.take();
            let log = fs::File::create(self.cwd.join("mosquitto.log"))?;
            let mut process = Worker(
                self.local("mosquitto")
                    .args(["-c", "mosquitto.conf"])
                    .stdout(log.try_clone()?)
                    .stderr(log)
                    .spawn()?,
            );
            until("Mosquitto startup", 5, || {
                ensure!(
                    process.0.try_wait()?.is_none(),
                    "broker exited: {}",
                    fs::read_to_string(self.cwd.join("mosquitto.log"))?
                );
                Ok(TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok())
            })?;
            self.native = Some(process);
        }
        Ok(())
    }
    fn local(&self, tool: &str) -> Command {
        let mut cmd = Command::new(tool);
        cmd.current_dir(self.cwd)
            .env("HOME", self.cwd)
            .env("XDG_CONFIG_HOME", self.cwd);
        cmd
    }
    fn stop(&mut self) -> Result<()> {
        if let Some(id) = self.docker {
            docker(&["stop", "-t", "1", id])?;
        }
        self.native.take();
        Ok(())
    }
    fn client(&self, tool: &str, params: &[&str]) -> Result<String> {
        let mut c = if let Some(id) = self.docker {
            let mut c = Command::new("docker");
            c.args(["exec", id, tool]);
            c
        } else {
            let mut c = self.local(tool);
            c.args(["-h", "127.0.0.1", "-p", &self.port.to_string()]);
            c
        };
        checked(c.args(params), 20)
    }
    fn sub(&self, suffix: &str) -> Result<String> {
        self.client(
            "mosquitto_sub",
            &["-W", "5", "-C", "1", "-t", &format!("{ROOT}/{suffix}")],
        )
    }
    fn configs(&self) -> Result<()> {
        let data = self.client(
            "mosquitto_sub",
            &[
                "-W",
                "5",
                "-C",
                "5",
                "-t",
                &format!("{CONFIG}/+/config"),
                "-v",
                "--retained-only",
            ],
        )?;
        let mut found = BTreeSet::new();
        for line in data.lines() {
            let (_, key, payload) = packet(line)?;
            let cfg = parse(payload)?;
            ensure!(
                cfg["unique_id"] == format!("local_air_sim_lab_{key}")
                    && cfg["device"]["identifiers"] == json!(["local_air_sim_lab"])
                    && cfg["state_topic"] == format!("{ROOT}/{key}/state")
                    && cfg["availability_mode"] == "all",
                "bad discovery data for {key}"
            );
            found.insert(key);
        }
        ensure!(found == CHANNELS.into_iter().collect());
        Ok(())
    }
    fn compare(&self, api: &Api) -> Result<()> {
        let mut readings = BTreeMap::new();
        let mut observe = || -> Result<()> {
            let state = api.get("v1/state")?;
            warm(&state)?;
            for key in CHANNELS {
                let s = &state["sensors"][key];
                if s["status"] == "collecting" {
                    readings.insert(
                        (key, num(&s["sampled_ms"])?),
                        (s["unit"].clone(), s["value"].clone()),
                    );
                }
            }
            Ok(())
        };
        observe()?;
        let data = thread::scope(|scope| -> Result<String> {
            let fetch = scope.spawn(|| {
                self.client(
                    "mosquitto_sub",
                    &["-W", "5", "-C", "8", "-t", &format!("{ROOT}/+/state"), "-v"],
                )
            });
            while !fetch.is_finished() {
                observe()?;
                sleep(Duration::from_millis(100));
            }
            fetch.join().unwrap()
        })?;
        observe()?;
        let mut latest = BTreeMap::new();
        ensure!(data.lines().count() == 8);
        for line in data.lines() {
            let (_, key, payload) = packet(line)?;
            let value = parse(payload)?;
            warm(&value)?;
            let stamp = num(&value["sampled_ms"])?;
            ensure!(latest.insert(key, stamp).is_none_or(|old| stamp > old));
            let (unit, v) = readings
                .get(&(key, stamp))
                .with_context(|| format!("no HTTP match for {line}"))?;
            ensure!(
                *unit == value["unit"] && *v == value["value"],
                "bad reading: {line}"
            );
        }
        ensure!(latest.len() == 5);
        println!("PASS live MQTT values, units and sample timestamps match HTTP");
        Ok(())
    }
}
fn warm(state: &Value) -> Result<()> {
    ensure!(state["simulated"] == true && state["scenario"] == "warm");
    Ok(())
}

struct Api {
    port: u16,
    child: Worker,
}
impl Api {
    fn get(&self, path: &str) -> Result<Value> {
        let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))?;
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        write!(
            socket,
            "GET /{path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            self.port
        )?;
        let mut text = String::new();
        socket.read_to_string(&mut text)?;
        let (header, body) = text
            .split_once("\r\n\r\n")
            .context("malformed HTTP response")?;
        ensure!(
            header.starts_with("HTTP/1.1 200"),
            "invalid response: {header}"
        );
        parse(body)
    }
    fn online(&self) -> Result<bool> {
        self.get("health")?["mqtt"]["connected"]
            .as_bool()
            .context("missing MQTT status")
    }
    fn history(&self) -> Result<Value> {
        self.get("v1/history/24h")
    }
    fn now(&self) -> Result<i64> {
        num(&self.get("v1/state")?["now_ms"])
    }
    fn start(binary: &Path, db: &Path, port: u16, options: &[&str]) -> Result<Self> {
        let mut child = Worker(
            Command::new(binary)
                .args([
                    "--simulate",
                    "--port",
                    "0",
                    "--mqtt-id",
                    "lab",
                    "--ha-discovery",
                    "--mqtt-port",
                    &port.to_string(),
                    "--db",
                ])
                .arg(db)
                .args(options)
                .stdout(Stdio::piped())
                .spawn()?,
        );
        let url = BufReader::new(child.0.stdout.take().unwrap())
            .lines()
            .next()
            .context("no HTTP endpoint")??;
        let port = url
            .strip_prefix("http://127.0.0.1:")
            .context("unexpected HTTP host")?
            .trim_end_matches("/v1/state")
            .parse()?;
        Ok(Self { port, child })
    }
}

type History = BTreeMap<i64, Vec<Option<f64>>>;
fn verify(path: &Path, history: &Value) -> Result<History> {
    let step = num(&history["step_ms"])?;
    let end = num(&history["end_ms"])?;
    ensure!(step == 900_000 && end >= 2 * step && end % step == 0);
    let db = readonly(path)?;
    let mut query=db.prepare("SELECT at_ms,co2,temperature,humidity,tvoc,pm25 FROM quarters WHERE scenario='warm' AND at_ms<=?")?;
    let rows = query
        .query_map([end], |r| {
            Ok((
                r.get(0)?,
                (1..=5)
                    .map(|i| r.get(i))
                    .collect::<rusqlite::Result<Vec<_>>>()?,
            ))
        })?
        .collect::<rusqlite::Result<History>>()?;
    ensure!(rows.keys().copied().eq((1..=end / step).map(|i| i * step)));
    for (idx, key) in CHANNELS.iter().enumerate() {
        let values = history["sensors"][key].as_array().context("no history")?;
        ensure!(values.len() == 96);
        for (n, v) in values.iter().rev().enumerate() {
            let at = end - n as i64 * step;
            ensure!(
                v.as_f64() == rows.get(&at).and_then(|r| r[idx])
                    && v.is_null() == (at <= 0 || *key == "pm25"),
                "history mismatch: {key} at {at}"
            );
        }
    }
    Ok(rows)
}

pub fn run(binary: &Path, native: bool, image: Option<&str>) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = tmp.path().join("lab.sqlite3");
    let network = (!native).then(Network::create).transpose()?;
    let container = network
        .as_ref()
        .map(|lan| Container::start(&["--network", &lan.0, BROKER, "mosquitto", "-p", "1883"]))
        .transpose()?;
    let id = container.as_ref().map(|c| c.0.as_str());
    let mut b = Broker::reserve(tmp.path(), id)?;
    let probe = |mode: &str| -> Result<()> {
        if let Some(image) = image {
            ha::probe(id.context("Docker required")?, image, mode, None, || Ok(()))?;
        }
        Ok(())
    };
    let mut api = Api::start(
        binary,
        &db,
        b.port,
        &["--speed", "120", "--pm25-off", "--duration", "125"],
    )?;
    let initial = api.get("v1/state")?;
    ensure!(!api.online()?);
    until("first quarter", 14, || {
        Ok(num(&api.history()?["end_ms"])? >= 900_000)
    })?;
    let history = api.history()?;
    let before = api.get("v1/state")?;
    for key in CHANNELS {
        let latest = history["sensors"][key]
            .as_array()
            .and_then(|a| a.last())
            .context("missing history")?;
        ensure!(latest.is_null() == (key == "pm25"));
        if key != "pm25" {
            ensure!(
                num(&before["sensors"][key]["polls"])? > num(&initial["sensors"][key]["polls"])?
            );
        }
    }
    ensure!(!api.online()? && api.child.0.try_wait()?.is_none());
    println!("PASS cold start without broker, HTTP and first SQLite quarter");
    b.start()?;
    until("initial connection", 16, || api.online())?;
    b.configs()?;
    ensure!(
        b.sub("availability")? == "online"
            && b.sub("pm25/availability")? == "offline"
            && b.sub("temperature/availability")? == "online"
    );
    let data = parse(&b.sub("co2/state")?)?;
    ensure!(
        data["simulated"] == true
            && number(&data["value"])? == 747.
            && num(&data["sampled_ms"])? >= num(&before["sensors"]["co2"]["sampled_ms"])?
    );
    println!("PASS discovery configs, PM2.5 offline, live CO2");
    b.client(
        "mosquitto_pub",
        &["-t", &format!("{CONFIG}/co2/config"), "-r", "-n"],
    )?;
    b.client(
        "mosquitto_pub",
        &["-t", "homeassistant/status", "-m", "online"],
    )?;
    sleep(Duration::from_millis(550));
    b.configs()?;
    println!("PASS HA birth restores discovery");
    b.stop()?;
    until("disconnect", 12, || Ok(!api.online()?))?;
    let before = api.now()?;
    until("offline quarter", 12, || {
        Ok(num(&api.history()?["end_ms"])? > before)
    })?;
    ensure!(api.history()?["sensors"]["co2"][95].as_f64() == Some(747.));
    let resumed = api.now()?;
    b.start()?;
    until("reconnect", 16, || api.online())?;
    b.configs()?;
    ensure!(
        num(&parse(&b.sub("co2/state")?)?["sampled_ms"])? >= resumed - 2100
            && b.sub("pm25/availability")? == "offline"
    );
    println!("PASS offline SQLite and reconnect");
    probe("off")?;
    let previous = verify(&db, &api.history()?)?;
    api.child.0.kill()?;
    api.child.wait(3)?;
    until("last will", 12, || Ok(b.sub("availability")? == "offline"))?;
    println!("PASS Last Will after abrupt exit");
    b.stop()?;
    let mut restarted = Api::start(binary, &db, b.port, &["--duration", "10"])?;
    ensure!(
        restarted.get("v1/settings")?["settings"]
            == json!({"scenario":"warm","speed":120,"pm25_enabled":false})
    );
    ensure!(!restarted.online()?);
    let restored = num(&restarted.history()?["end_ms"])?;
    ensure!(Some(&restored) >= previous.keys().next_back());
    until("offline restart", 9, || {
        Ok(num(&restarted.history()?["end_ms"])? > restored)
    })?;
    ensure!(!restarted.online()?);
    let after = verify(&db, &restarted.history()?)?;
    ensure!(
        previous.iter().all(|(k, v)| after.get(k) == Some(v)) && restarted.child.wait(6)?.success()
    );
    println!("PASS offline restart, preferences and 480 HTTP/SQLite slots");
    b.start()?;
    let mut normal = Api::start(
        binary,
        &db,
        b.port,
        &[
            "--pm25-on",
            "--speed",
            "1",
            "--duration",
            if image.is_some() { "45" } else { "12" },
        ],
    )?;
    until("normal connection", 12, || normal.online())?;
    ensure!(verify(&db, &normal.history()?)? == after);
    b.configs()?;
    until(
        "availability",
        12,
        || Ok(b.sub("availability")? == "online"),
    )?;
    ensure!(
        b.sub("pm25/availability")? == "online"
            && number(&parse(&b.sub("pm25/state")?)?["value"])? > 0.
    );
    b.compare(&normal)?;
    probe("on")?;
    ensure!(normal.child.wait(48)?.success());
    until("graceful shutdown", 12, || {
        Ok(b.sub("availability")? == "offline")
    })?;
    println!("PASS PM2.5 enabled, graceful offline");
    Ok(())
}
