//! Disposable broker and API clients shared by the simulator and USB checks.
mod ha;
mod offline;
mod simulator;
mod stream;

use crate::{
    compare::readonly,
    process::{checked, Worker},
    station,
};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::{self, sleep},
    time::{Duration, Instant},
};

const BROKER: &str = "eclipse-mosquitto:2";
const ASSISTANT: &str = "ghcr.io/home-assistant/home-assistant:2026.12.2";
const CHANNELS: [&str; 5] = ["co2", "temperature", "humidity", "tvoc", "pm25"];
fn parse(data: &str) -> Result<Value> {
    Ok(serde_json::from_str(data)?)
}
fn num(v: &Value) -> Result<i64> {
    v.as_i64().context("expected integer")
}
fn number(v: &Value) -> Result<f64> {
    v.as_f64().context("expected number")
}
fn strval(v: &Value) -> Result<&str> {
    v.as_str().context("expected string")
}
const LIGHT: &str = "illuminance";

fn channels(map: &Value, light: bool) -> Result<()> {
    ensure!(
        map.as_object()
            .is_some_and(|o| o.len() == CHANNELS.len() + usize::from(light)
                && CHANNELS.iter().all(|k| o.contains_key(*k))
                && o.contains_key(LIGHT) == light),
        "unexpected CGS1 sensor channels"
    );
    Ok(())
}
fn packet(line: &str) -> Result<(&str, &str, &str)> {
    let (topic, data) = line.split_once(' ').context("bad packet")?;
    Ok((topic, topic.rsplit('/').nth(1).context("bad topic")?, data))
}
fn until(label: &str, seconds: u64, mut check: impl FnMut() -> Result<bool>) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if check()? {
            return Ok(());
        }
        sleep(Duration::from_millis(145));
    }
    bail!("timeout waiting for {label}")
}
fn docker(args: &[&str]) -> Result<String> {
    checked(Command::new("docker").args(args), 20)
}
fn exec(container: &str, args: &[&str]) -> Result<String> {
    checked(
        Command::new("docker").args(["exec", container]).args(args),
        20,
    )
}
struct Container(String);
impl Container {
    fn start(params: &[&str]) -> Result<Self> {
        let id = checked(
            Command::new("docker")
                .args(["run", "--pull=never", "-d"])
                .args(params),
            25,
        )?;
        ensure!(
            id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()),
            "invalid container id"
        );
        Ok(Self(id))
    }
    fn exec(&self, args: &[&str]) -> Result<String> {
        exec(&self.0, args)
    }
}
impl Drop for Container {
    fn drop(&mut self) {
        let _ = docker(&["rm", "-fv", &self.0]);
    }
}
struct Network(String);
impl Network {
    fn create() -> Result<Self> {
        let name = format!(
            "local-air-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        );
        docker(&["network", "create", "--internal", &name])?;
        Ok(Self(name))
    }
}
impl Drop for Network {
    fn drop(&mut self) {
        let _ = docker(&["network", "rm", &self.0]);
    }
}
fn bridge(stream: TcpStream, broker: &str) -> Result<()> {
    use std::os::fd::OwnedFd;
    let tx = OwnedFd::from(stream.try_clone()?);
    let rx = OwnedFd::from(stream);
    let mut link = Worker(
        Command::new("docker")
            .args(["exec", "-i", broker, "nc", "127.0.0.1", "1883"])
            .stdin(rx)
            .stdout(tx)
            .stderr(Stdio::null())
            .spawn()?,
    );
    ensure!(link.wait(140)?.success(), "broker relay disconnected");
    Ok(())
}

fn option(args: &mut Vec<String>, key: &str) -> Result<Option<String>> {
    if let Some(i) = args.iter().position(|s| s == key) {
        args.remove(i);
        ensure!(
            args.get(i).is_some_and(|v| !v.starts_with('-')),
            "{key} needs a value"
        );
        Ok(Some(args.remove(i)))
    } else {
        Ok(None)
    }
}
fn flag(args: &mut Vec<String>, key: &str) -> bool {
    if let Some(i) = args.iter().position(|s| s == key) {
        args.remove(i);
        true
    } else {
        false
    }
}
pub fn run(name: &str, mut args: Vec<String>) -> Result<()> {
    if flag(&mut args, "--help") || flag(&mut args, "-h") {
        println!(
            "check-mqtt [--binary PATH] [--native | --ha IMAGE]
check-offline --binary ARM_PATH [--image LINUX_IMAGE]
  The offline test uses a local Linux image with socat, sh, awk and wget.
check-stream [--replay DIR | --observe | --live] [--ha-image IMAGE]
  --replay validates a recording without USB. Other modes use ADB.
  --live interrupts SnowApp for a 90-second guarded trial.
ha-probe off|on|observe [EXPECTED_JSON] < states.json"
        );
        return Ok(());
    }
    match name {
        "check-mqtt" => {
            let native = flag(&mut args, "--native");
            let ha = option(&mut args, "--ha")?;
            let bin = option(&mut args, "--binary")?
                .map(PathBuf::from)
                .unwrap_or_else(|| station().join("../target/debug/air-service"));
            ensure!(
                !(native && ha.is_some()) && args.is_empty(),
                "invalid or conflicting options"
            );
            simulator::run(&bin.canonicalize()?, native, ha.as_deref())?;
        }
        "check-offline" => {
            let bin = option(&mut args, "--binary")?.context("--binary is required")?;
            let image = option(&mut args, "--image")?;
            ensure!(args.is_empty(), "unexpected arguments");
            offline::run(
                &Path::new(&bin).canonicalize()?,
                image.as_deref().unwrap_or(ASSISTANT),
            )?;
        }
        "check-stream" => {
            let replay = option(&mut args, "--replay")?;
            let observe = flag(&mut args, "--observe");
            let live = flag(&mut args, "--live");
            let image = option(&mut args, "--ha-image")?;
            ensure!(
                args.is_empty()
                    && [live, observe, replay.is_some()]
                        .into_iter()
                        .filter(|v| *v)
                        .count()
                        <= 1,
                "invalid or conflicting options"
            );
            if let Some(out) = replay {
                const STABLE: &str = "ghcr.io/home-assistant/home-assistant:stable";
                let image = image.as_deref().unwrap_or_else(|| {
                    if docker(&["image", "inspect", STABLE]).is_ok() {
                        STABLE
                    } else {
                        ASSISTANT
                    }
                });
                stream::replay(Path::new(&out), image)?;
            } else {
                stream::usb(live, observe.then(|| image.as_deref().unwrap_or(ASSISTANT)))?;
            }
        }
        "ha-probe" => ha::validate_cli(args)?,
        _ => bail!("unknown command"),
    }
    Ok(())
}
