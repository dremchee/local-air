use super::*;
const ROOT: &str = "local-air/device/local_air_lab";
const CONFIG: &str = "homeassistant/sensor/local_air_lab";
fn read(dir: &Path, file: &str) -> Result<Value> {
    parse(&fs::read_to_string(dir.join(format!("{file}.json")))?)
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs())
}
fn compare(dir: &Path) -> Result<()> {
    let db = readonly(&dir.join("samples.sqlite3"))?;
    let messages = fs::read_to_string(dir.join("messages.txt"))?;
    let mut configs = BTreeSet::new();
    let mut samples: BTreeMap<_, BTreeMap<i64, f64>> = BTreeMap::new();
    for line in messages.lines() {
        let (topic, key, data) = packet(line)?;
        ensure!(
            CHANNELS.contains(&key) || key == LIGHT || topic == format!("{ROOT}/availability"),
            "unexpected topic: {topic}"
        );
        if topic.ends_with("/config") {
            let config = parse(data)?;
            ensure!(
                topic == format!("{CONFIG}/{key}/config")
                    && config["state_topic"] == format!("{ROOT}/{key}/state")
                    && config["unique_id"] == format!("local_air_lab_{key}")
            );
            configs.insert(key);
        } else if topic.ends_with("/state") {
            let data = parse(data)?;
            ensure!(
                topic == format!("{ROOT}/{key}/state")
                    && data["simulated"] == false
                    && data.get("scenario").is_none()
            );
            let stamp = num(&data["sampled_ms"])?;
            // The light sensor is MQTT-only and has no SQLite observations.
            if key == LIGHT {
                ensure!(stamp > 0 && data["unit"] == "lx" && number(&data["value"])? >= 0.);
                continue;
            }
            let raw: f64 = db.query_row(
                "SELECT value FROM observations WHERE ready=1 AND sensor=? AND at_ms=?",
                rusqlite::params![key, stamp],
                |r| r.get(0),
            )?;
            let v = number(&data["value"])?;
            ensure!(close(v, raw), "sample mismatch {key} at {stamp}");
            samples.entry(key).or_default().insert(stamp, v);
        } else {
            ensure!(
                topic == format!("{ROOT}/availability")
                    || topic == format!("{ROOT}/{key}/availability")
            );
        }
    }
    // Also accept recordings from before the light channel was added.
    configs.remove(LIGHT);
    ensure!(configs == CHANNELS.into_iter().collect());
    ensure!(
        samples.keys().copied().collect::<BTreeSet<_>>() == CHANNELS[..4].iter().copied().collect()
    );
    for suffix in [
        "pm25/availability offline",
        "availability online",
        "availability offline",
    ] {
        ensure!(messages
            .lines()
            .any(|line| line == format!("{ROOT}/{suffix}")));
    }
    let state = read(dir, "state")?;
    ensure!(state["source"] == "direct" && state["sensors"]["pm25"]["status"] == "disabled");
    for (key, series) in samples {
        let reading = &state["sensors"][key];
        ensure!(
            series.get(&num(&reading["sampled_ms"])?).copied() == Some(number(&reading["value"])?)
        );
        println!(
            "{key} {} {} {}",
            series.len(),
            reading["value"],
            reading["unit"]
        );
    }
    println!("PASS USB, MQTT, Discovery, HTTP + SQLite");
    Ok(())
}
pub fn replay(dir: &Path, image: &str) -> Result<()> {
    compare(dir)?;
    let state = read(dir, "state")?;
    let mut expected = json!({});
    for k in &CHANNELS[..4] {
        expected[k] = state["sensors"][k]["value"].clone()
    }
    let mut saved = BTreeMap::new();
    let mut frame = BTreeMap::new();
    let data = fs::read_to_string(dir.join("messages.txt"))?;
    for line in data.lines() {
        let (topic, key, payload) = packet(line)?;
        if topic.ends_with("/config") || topic.ends_with("/availability") {
            if topic != format!("{ROOT}/availability") || payload == "online" {
                saved.insert(topic, payload);
            }
        } else if key == LIGHT && topic.ends_with("/state") {
            expected[key] = parse(payload)?["value"].clone();
            frame.insert(topic, payload);
        } else if topic.ends_with("/state")
            && parse(payload)?["sampled_ms"] == state["sensors"][key]["sampled_ms"]
        {
            frame.insert(topic, payload);
        }
    }
    let broker = Container::start(&["--network", "none", BROKER])?;
    let publish = |messages: &BTreeMap<&str, &str>, retain| -> Result<()> {
        for (&topic, &payload) in messages {
            let mut args = vec!["mosquitto_pub", "-t", topic, "-m", payload];
            if retain {
                args.push("-r");
            }
            broker.exec(&args)?;
        }
        Ok(())
    };
    publish(&saved, true)?;
    ha::probe(&broker.0, image, "off", Some(&expected), || {
        publish(&frame, false)
    })?;
    Ok(())
}

fn compare_observed(messages: &[String], output: &[String], ha: &Value) -> Result<()> {
    let packets = messages
        .iter()
        .map(|s| s.split_once(' ').context("bad packet"))
        .collect::<Result<Vec<_>>>()?;
    let birth = packets
        .iter()
        .position(|&p| p == ("homeassistant/status", "online"))
        .context("missing HA birth")?;
    let availability = format!("{ROOT}/availability");
    let online = (availability.as_str(), "online");
    ensure!(packets[..birth].contains(&online) && packets[birth..].contains(&online));
    ensure!(packets[..birth].contains(&(format!("{CONFIG}/co2/config").as_str(), "(null)")));
    ensure!(packets
        .iter()
        .rev()
        .find(|(t, _)| *t == availability)
        .is_some_and(|(_, p)| *p == "offline"));
    let samples = output
        .iter()
        .filter_map(|line| line.strip_prefix("SAMPLE "))
        .map(parse)
        .collect::<Result<Vec<_>>>()?;
    ensure!(!samples.is_empty() && output.last().is_some_and(|v| v == "STOPPED"));
    channels(ha, true)?;
    ensure!(
        ha["pm25"] == "unavailable"
            && !packets
                .iter()
                .any(|(t, _)| *t == format!("{ROOT}/pm25/state"))
    );
    for key in CHANNELS.into_iter().chain([LIGHT]) {
        let topic = format!("{CONFIG}/{key}/config");
        let config = parse(
            packets[..birth]
                .iter()
                .find(|(t, v)| *t == topic && *v != "(null)")
                .context("missing discovery")?
                .1,
        )?;
        ensure!(packets[birth..]
            .iter()
            .any(|(t, v)| *t == topic && parse(v).is_ok_and(|value| value == config)));
        ensure!(
            config["unique_id"] == format!("local_air_lab_{key}")
                && config["device"]["identifiers"] == json!(["local_air_lab"])
        );
        ensure!(
            config["state_topic"] == format!("{ROOT}/{key}/state")
                && if key == LIGHT {
                    config["unit_of_measurement"] == "lx" && config["device_class"] == LIGHT
                } else {
                    config["unit_of_measurement"] == samples[0][key]["unit"]
                }
        );
        let availability = format!("{ROOT}/{key}/availability");
        let seen = packets
            .iter()
            .filter_map(|(t, p)| (*t == availability).then_some(*p))
            .collect::<BTreeSet<_>>();
        ensure!(seen == BTreeSet::from([if key == "pm25" { "offline" } else { "online" }]));
        if key == "pm25" {
            continue;
        }
        let observed = strval(&ha[key])?.parse::<f64>()?;
        let mut stamps = BTreeSet::new();
        let mut matched = false;
        for (idx, (t, payload)) in packets.iter().enumerate() {
            if config["state_topic"] != *t {
                continue;
            }
            let data = parse(payload)?;
            ensure!(
                data["simulated"] == false
                    && data.get("scenario").is_none()
                    && data["unit"] == config["unit_of_measurement"]
            );
            let value = number(&data["value"])?;
            if key == LIGHT {
                ensure!(value >= 0. && num(&data["sampled_ms"])? > 0);
            } else {
                let expected = samples
                    .iter()
                    .find(|s| s[key]["sampled_ms"] == data["sampled_ms"])
                    .context("no matching sample")?;
                ensure!(close(value, number(&expected[key]["value"])?));
            }
            stamps.insert(num(&data["sampled_ms"])?);
            matched |= idx > birth && (value - observed).abs() <= 0.001;
        }
        ensure!(
            stamps.len() >= 2 && matched,
            "insufficient matched readings for {key}"
        );
        println!("{key}: {} distinct samples", stamps.len());
    }
    println!("PASS direct API → ARM MQTT → USB → Mosquitto → HA, rediscovery and offline");
    Ok(())
}

fn adb(args: &[&str]) -> Result<String> {
    checked(Command::new("adb").arg("-d").args(args), 10)
}
struct Remote(String);
impl Remote {
    fn new() -> Result<Self> {
        let dir = adb(&["shell", "umask 077; mktemp -d /tmp/air-mqtt.XXXXXX"])?;
        ensure!(
            dir.strip_prefix("/tmp/air-mqtt.")
                .is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_alphanumeric())),
            "invalid relay folder"
        );
        let folder = Self(dir);
        let binary =
            station().join("../target/armv7-unknown-linux-musleabihf/release/examples/mqtt-usb");
        adb(&[
            "push",
            binary.to_str().context("binary path")?,
            &format!("{}/", folder.0),
        ])?;
        Ok(folder)
    }
    fn start(&self, mode: &str) -> Result<Capture> {
        Capture::start(Command::new("adb").args([
            "-d",
            "shell",
            &format!(
                "cd {} && chmod 700 mqtt-usb && exec ./mqtt-usb {mode}",
                self.0
            ),
        ]))
    }
}
impl Drop for Remote {
    fn drop(&mut self) {
        let _ = adb(&[
            "shell",
            &format!("cd {} && rm -f mqtt-usb stop && rmdir {}", self.0, self.0),
        ]);
    }
}
struct Forward(u16);
impl Forward {
    fn open(port: u16) -> Result<Self> {
        let host = adb(&["forward", "--no-rebind", "tcp:0", &format!("tcp:{port}")])?.parse()?;
        ensure!(host != 0);
        Ok(Self(host))
    }
}
impl Drop for Forward {
    fn drop(&mut self) {
        let _ = adb(&["forward", "--remove", &format!("tcp:{}", self.0)]);
    }
}
fn tunnel(port: u16, id: &str) -> Result<()> {
    let mut stream =
        TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(140)))?;
    let mut prefix = [0; 1];
    stream.read_exact(&mut prefix)?;
    ensure!(prefix == *b"+", "USB relay disconnected");
    stream.set_read_timeout(None)?;
    bridge(stream, id)
}

struct Capture {
    child: Worker,
    lines: Vec<String>,
    rx: std::sync::mpsc::Receiver<String>,
}
impl Capture {
    fn start(cmd: &mut Command) -> Result<Self> {
        let mut child = Worker(cmd.stdout(Stdio::piped()).spawn()?);
        let stdout = child.0.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            lines: Vec::new(),
            rx,
        })
    }
    fn listen(broker: &Container, observe: bool) -> Result<Self> {
        let mut cmd = Command::new("docker");
        cmd.args([
            "exec",
            &broker.0,
            "mosquitto_sub",
            "-W",
            if observe { "75" } else { "120" },
            "-v",
            "-t",
            &format!("{ROOT}/#"),
            "-t",
            &format!("{CONFIG}/#"),
        ]);
        if observe {
            cmd.args(["-t", "homeassistant/status", "-t", "$SYS/broker/version"]);
        }
        Self::start(&mut cmd)
    }
    fn next(&mut self) -> Result<String> {
        let line = self.rx.recv_timeout(Duration::from_secs(10))?;
        self.lines.push(line.clone());
        Ok(line)
    }
    fn wait_for(&mut self, line: &str) -> Result<()> {
        let until = Instant::now() + Duration::from_secs(6);
        while !self.lines.iter().any(|s| s == line) {
            self.lines.push(
                self.rx
                    .recv_timeout(until.saturating_duration_since(Instant::now()))
                    .with_context(|| format!("waiting for {line}"))?,
            );
        }
        Ok(())
    }
    fn finish(&mut self, seconds: u64) -> Result<()> {
        let status = self.child.wait(seconds)?;
        self.lines.extend(self.rx.iter());
        ensure!(status.success(), "stream worker {status}");
        Ok(())
    }
}

fn observe(broker: &Container, folder: &Remote, image: &str) -> Result<()> {
    let mut sub = Capture::listen(broker, true)?;
    ensure!(sub.next()?.starts_with("$SYS/broker/version "));
    let mut relay = folder.start("--observe")?;
    let ready = relay.next()?;
    let port = ready
        .strip_prefix("OBSERVE ")
        .context("rebuild mqtt-usb with --observe")?
        .parse()?;
    let forward = Forward::open(port)?;
    let id = broker.0.clone();
    let port = forward.0;
    let link = thread::spawn(move || tunnel(port, &id));
    sub.wait_for(&format!("{ROOT}/availability online"))?;
    broker.exec(&[
        "mosquitto_pub",
        "-t",
        &format!("{CONFIG}/co2/config"),
        "-r",
        "-n",
    ])?;
    sub.wait_for(&format!("{CONFIG}/co2/config (null)"))?;
    let result = ha::probe(&broker.0, image, "observe", None, || Ok(()));
    adb(&["shell", &format!("touch {}/stop", folder.0)])?;
    let observed = result?;
    relay.finish(6)?;
    link.join().map_err(|_| anyhow!("USB tunnel failed"))??;
    sub.wait_for(&format!("{ROOT}/availability offline"))?;
    compare_observed(&sub.lines, &relay.lines, &observed)
}
fn get(endpoint: &str) -> Result<Value> {
    parse(&adb(&[
        "shell",
        &format!("curl --noproxy '*' -m 3 -fsS http://127.0.0.1:18787/{endpoint}"),
    ])?)
}
fn live_test(broker: &Container, port: u16) -> Result<()> {
    let mut sub = Capture::listen(broker, false)?;
    let id = broker.0.clone();
    let _link = thread::spawn(move || tunnel(port, &id));
    sleep(Duration::from_secs(1));
    ensure!(sub.child.0.try_wait()?.is_none());
    let mut trial = Capture::start(Command::new("sh").current_dir(station()).args([
        "scripts/dev/run-co2-trial.sh",
        "stream",
        "90",
    ]))?;
    let first = trial.next()?;
    println!("{first}");
    let folder = first
        .split_whitespace()
        .nth(1)
        .context("trial output folder")?;
    ensure!(folder
        .strip_prefix("recordings/")
        .is_some_and(|n| !n.starts_with('.') && !n.contains('/')));
    let out = station().join(folder);
    sleep(Duration::from_secs(12));
    if trial.child.0.try_wait()?.is_none() {
        if let Ok(health) = get("health") {
            println!("{health}")
        }
        sleep(Duration::from_secs(38));
        for endpoint in [
            "health",
            "v1/state",
            "v1/history/24h",
            "v1/history/30d",
            "v1/settings",
        ] {
            if let Ok(data) = get(endpoint) {
                let file = endpoint.rsplit('/').next().unwrap();
                fs::write(out.join(format!("{file}.json")), data.to_string())?;
            }
        }
    }
    let outcome = trial.finish(150);
    for l in &trial.lines[1..] {
        println!("{l}")
    }
    sleep(Duration::from_secs(1));
    sub.lines.extend(sub.rx.try_iter());
    fs::write(out.join("messages.txt"), sub.lines.join("\n") + "\n")?;
    outcome?;
    for name in ["health", "state", "24h", "30d", "settings"] {
        let data = read(&out, name)?;
        ensure!(data["simulated"] == false);
        if name == "health" {
            ensure!(data["mqtt"]["connected"] == true && data["status"] == "ok");
        }
    }
    compare(&out)
}
pub fn usb(live: bool, observation: Option<&str>) -> Result<()> {
    rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o077));
    let broker = Container::start(&["--network", "none", BROKER])?;
    let dir = Remote::new()?;
    if let Some(image) = observation {
        return observe(&broker, &dir, image);
    }
    let forward = Forward::open(18884)?;
    let mut relay = dir.start(if live { "" } else { "--handshake" })?;
    ensure!(relay.next()? == "READY");
    tunnel(forward.0, &broker.0)?;
    ensure!(relay.next()? == "BROKER_OK");
    println!("Broker handshake verified");
    if live {
        live_test(&broker, forward.0)?
    }
    Ok(())
}

#[test]
fn observed_discovery_and_samples() {
    let mut packets = vec![format!("{ROOT}/availability online")];
    let mut frames = [json!({}), json!({})];
    let mut values = json!({"pm25":"unavailable"});
    let mut configs = Vec::new();
    for key in CHANNELS.into_iter().chain([LIGHT]) {
        let unit = if key == LIGHT { "lx" } else { "unit" };
        let config = json!({
            "unique_id":format!("local_air_lab_{key}"),
            "device":{"identifiers":["local_air_lab"]},
            "state_topic": format!("{ROOT}/{key}/state"),
            "unit_of_measurement":unit, "device_class":key
        });
        configs.push(format!("{CONFIG}/{key}/config {config}"));
        for (i, frame) in frames.iter_mut().enumerate() {
            frame[key] = json!({"unit":unit,"value":i,"sampled_ms":1000+i,"simulated":false});
        }
        let enabled = key != "pm25";
        let status = if enabled { "online" } else { "offline" };
        packets.push(format!("{ROOT}/{key}/availability {status}"));
        if enabled {
            values[key] = json!("1");
        }
    }
    packets.extend(configs.iter().cloned());
    packets.extend([
        format!("{CONFIG}/co2/config (null)"),
        "homeassistant/status online".into(),
        format!("{ROOT}/availability online"),
    ]);
    packets.extend(configs);
    let mut relay = vec![];
    for frame in frames {
        relay.push(format!("SAMPLE {frame}"));
        for key in CHANNELS[..4].iter().copied().chain([LIGHT]) {
            packets.push(format!("{ROOT}/{key}/state {}", frame[key]));
        }
    }
    relay.push("STOPPED".into());
    packets.push(format!("{ROOT}/availability offline"));
    compare_observed(&packets, &relay, &values).unwrap();
    values["co2"] = json!("20");
    assert!(compare_observed(&packets, &relay, &values).is_err());
    values["co2"] = json!("1");
    packets.pop();
    assert!(compare_observed(&packets, &relay, &values).is_err());
}
