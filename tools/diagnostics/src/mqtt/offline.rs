//! Keep the simulator bound to loopback and switch only its disposable
//! namespace between two Docker-internal networks.
use super::*;

const ROOT: &str = "local-air/sim/local_air_sim_offline";

fn check_readings(messages: &str, before: &Value, after: &Value) -> Result<()> {
    let mut fresh = BTreeSet::new();
    for line in messages.lines() {
        let (topic, key, payload) = packet(line)?;
        ensure!(
            CHANNELS.contains(&key) && key != "pm25" && topic == format!("{ROOT}/{key}/state"),
            "unexpected reading on {topic}"
        );
        let data = parse(payload)?;
        let reading = &after["sensors"][key];
        let previous = num(&before["sensors"][key]["sampled_ms"])?;
        let stamp = num(&data["sampled_ms"])?;
        let value = number(&data["value"])?;
        ensure!(
            data["simulated"] == true
                && strval(&data["unit"])? == strval(&reading["unit"])?
                && stamp >= previous
                && stamp <= num(&reading["sampled_ms"])?
                && (key != "co2" || value == 747.),
            "unexpected {key} reading after reconnect: {data}"
        );
        if stamp > previous {
            fresh.insert(key);
        }
    }
    ensure!(
        fresh.len() == CHANNELS.len() - 1,
        "incomplete fresh readings: {fresh:?}"
    );
    Ok(())
}

pub fn run(binary: &Path, image: &str) -> Result<()> {
    let a = Network::create()?;
    let b = Network::create()?;
    let broker = Container::start(&[
        "--network",
        &a.0,
        "--entrypoint",
        "sh",
        BROKER,
        "-ec",
        "printf 'listener 1883\\nallow_anonymous true\\n' >/tmp/lab.conf
         exec mosquitto -c /tmp/lab.conf",
    ])?;
    let inspect = parse(&docker(&["inspect", &broker.0])?)?;
    let address = strval(&inspect[0]["NetworkSettings"]["Networks"][&a.0]["IPAddress"])?
        .parse::<Ipv4Addr>()?;
    let station = Container::start(&[
        "--network",
        &a.0,
        "--entrypoint",
        "socat",
        image,
        "TCP4-LISTEN:18883,bind=127.0.0.1,fork,reuseaddr",
        &format!("TCP4:{address}:1883,connect-timeout=2"),
    ])?;
    let switch = |action: &str, lan: &Network| docker(&["network", action, &lan.0, &station.0]);
    switch("disconnect", &a)?;
    let get = |path: &str| {
        parse(&station.exec(&[
            "wget",
            "-qO-",
            "-T",
            "2",
            &format!("http://127.0.0.1:18787/{path}"),
        ])?)
    };
    let online = || {
        get("health")?["mqtt"]["connected"]
            .as_bool()
            .context("no MQTT status")
    };
    let sample = || get("v1/state");
    let history = || get("v1/history/24h");
    let identity = || {
        station.exec(&[
            "sh",
            "-c",
            "awk '{print $1, $22}' \"/proc/$(cat /tmp/worker)/stat\"",
        ])
    };
    ensure!(station.exec(&["ls", "/sys/class/net"])? == "lo");
    docker(&[
        "cp",
        binary.to_str().context("binary path")?,
        &format!("{}:/tmp/air-service", station.0),
    ])?;
    docker(&[
        "exec",
        "-d",
        &station.0,
        "sh",
        "-ec",
        "echo $$ >/tmp/worker
         exec /tmp/air-service --simulate --pm25-off --speed 120 --port 18787 \
         --mqtt-port 18883 --mqtt-id offline --db /tmp/lab.sqlite3 --duration 150",
    ])?;
    until("HTTP startup", 20, || Ok(get("health").is_ok()))?;
    let first = identity()?;
    let quarter = || -> Result<()> {
        ensure!(!online()?);
        let before = sample()?;
        let slot = num(&history()?["end_ms"])?;
        until("offline quarter", 20, || {
            Ok(num(&history()?["end_ms"])? > slot)
        })?;
        let after = sample()?;
        let series = history()?;
        for key in CHANNELS {
            let polls = num(&after["sensors"][key]["polls"])?;
            let val = series["sensors"][key]
                .as_array()
                .and_then(|a| a.last())
                .context("missing history")?;
            if key == "pm25" {
                ensure!(polls == 0 && val.is_null())
            } else {
                ensure!(polls > num(&before["sensors"][key]["polls"])? && !val.is_null())
            }
        }
        ensure!(!online()? && identity()? == first);
        Ok(())
    };
    let availability = || {
        broker.exec(&[
            "mosquitto_sub",
            "-W",
            "3",
            "-C",
            "1",
            "-t",
            &format!("{ROOT}/availability"),
        ])
    };
    let recover = || -> Result<()> {
        let before = sample()?;
        switch("connect", &a)?;
        until("MQTT recovery", 20, online)?;
        until("broker online", 10, || Ok(availability()? == "online"))?;
        let statuses = broker.exec(&[
            "mosquitto_sub",
            "-v",
            "-W",
            "5",
            "-C",
            "5",
            "-t",
            &format!("{ROOT}/+/availability"),
        ])?;
        for key in CHANNELS {
            let expected = if key == "pm25" { "offline" } else { "online" };
            let line = format!("{ROOT}/{key}/availability {expected}");
            ensure!(statuses.lines().any(|s| s == line), "missing {line}");
        }
        let messages = broker.exec(&[
            "mosquitto_sub",
            "-v",
            "-W",
            "5",
            "-C",
            "16",
            "-t",
            &format!("{ROOT}/+/state"),
        ])?;
        check_readings(&messages, &before, &sample()?)?;
        ensure!(identity()? == first, "collector restarted");
        Ok(())
    };
    quarter()?;
    println!("PASS loopback-only startup, four sensors, SQLite, HTTP");
    recover()?;
    println!("PASS connected to isolated LAN A");
    switch("disconnect", &a)?;
    switch("connect", &b)?;
    until("LAN B disconnect", 25, || Ok(!online()?))?;
    quarter()?;
    until("broker Last Will", 25, || Ok(availability()? == "offline"))?;
    println!("PASS LAN B without broker, continued polling and SQLite, broker reports offline");
    switch("disconnect", &b)?;
    recover()?;
    println!("PASS returned to LAN A, same process, four fresh channels and PM2.5 offline");
    Ok(())
}

#[test]
fn recovery_needs_fresh_samples_from_every_enabled_channel() -> Result<()> {
    let snapshot = |stamp| {
        let mut state = json!({"sensors":{}});
        for key in CHANNELS {
            state["sensors"][key] = json!({"sampled_ms":stamp, "unit":key});
        }
        state
    };
    let check = |messages: &str| check_readings(messages, &snapshot(10), &snapshot(20));
    let message = |key: &str, stamp| {
        let data = json!({"unit":key,"value":747,"sampled_ms":stamp,"simulated":true});
        format!("{ROOT}/{key}/state {data}\n")
    };
    let first = ["co2", "temperature", "humidity"]
        .map(|key| message(key, 15))
        .concat();
    assert!(check(&first).is_err());
    for stamp in [9, 10, 21] {
        assert!(check(&format!("{first}{}", message("tvoc", stamp))).is_err());
    }
    let complete = first + &message("tvoc", 20);
    check(&complete)?;
    assert!(check(&(complete.clone() + &message("pm25", 15))).is_err());
    assert!(check(&complete.replace("747", "748")).is_err());
    assert!(check(&complete.replace("true", "false")).is_err());
    assert!(check(&complete.replace("\"unit\":\"temperature\"", "\"unit\":\"wrong\"")).is_err());
    Ok(())
}
