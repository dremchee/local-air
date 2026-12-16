//! Keep the simulator bound to loopback and switch only its disposable
//! namespace between two Docker-internal networks.
use super::*;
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
        &format!("{}:/tmp/local-air", station.0),
    ])?;
    docker(&[
        "exec",
        "-d",
        &station.0,
        "sh",
        "-ec",
        "echo $$ >/tmp/worker
         exec /tmp/local-air --simulate --pm25-off --speed 120 --port 18787 \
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
    let recover = || -> Result<()> {
        let previous = num(&sample()?["sensors"]["co2"]["sampled_ms"])?;
        switch("connect", &a)?;
        until("MQTT recovery", 20, online)?;
        let message = parse(&broker.exec(&[
            "mosquitto_sub",
            "-W",
            "5",
            "-C",
            "1",
            "-t",
            "local-air/sim/local_air_sim_offline/co2/state",
        ])?)?;
        ensure!(
            message["simulated"] == true
                && num(&message["sampled_ms"])? >= previous
                && number(&message["value"])? == 747.
                && identity()? == first,
            "bad reading {message}, since {previous}, pid {first}"
        );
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
    println!("PASS LAN B without broker, continued polling and SQLite");
    switch("disconnect", &b)?;
    recover()?;
    println!("PASS returned to LAN A, same process and fresh CO2");
    Ok(())
}
