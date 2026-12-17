//! Local Open-Meteo relay and offline panel checks.
mod provider;
mod relay;
mod smoke;
#[cfg(test)]
mod tests;
use anyhow::{bail, ensure, Context, Result};
use jiff::{tz::TimeZone, Timestamp};
use std::{
    env,
    net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use time::{OffsetDateTime, UtcOffset};
const ZONES: &str = include_str!("zones.txt");
const PORT: u16 = 18088;
const USAGE: &str =
    "weather --city KEY [--coordinates LAT LON] [--name NAME] [--serve IPv4:PORT]\nserve-device\ncheck-forecast PANEL [--out DIRECTORY]";
#[derive(Clone)]
struct Place {
    key: String,
    zone: TimeZone,
    lat: f64,
    lon: f64,
    name: Option<String>,
}
impl Place {
    fn new(key: &str, lat: f64, lon: f64, name: Option<String>) -> Result<Self> {
        ensure!(
            (-90.0..=90.).contains(&lat) && (-180.0..=180.).contains(&lon),
            "invalid coordinates"
        );
        let (actual, bytes) = jiff_tzdb::get(key).context("unknown time zone")?;
        ensure!(
            actual == key
                && matches!(
                    key.split('/').next(),
                    Some(
                        "Africa"
                            | "America"
                            | "Antarctica"
                            | "Arctic"
                            | "Asia"
                            | "Atlantic"
                            | "Australia"
                            | "Europe"
                            | "Indian"
                            | "Pacific"
                    )
                ),
            "expected an exact geographic time zone"
        );
        let zone = TimeZone::tzif(key, bytes).map_err(|_| anyhow::anyhow!("invalid zone data"))?;
        Ok(Self {
            key: key.into(),
            lat,
            lon,
            name,
            zone,
        })
    }
    fn catalogue(key: &str, coords: Option<(f64, f64)>, name: Option<String>) -> Result<Self> {
        if key == "Рязань" {
            ensure!(
                coords.is_none() && name.is_none(),
                "preset already has a name and coordinates"
            );
            return Self::new("Europe/Moscow", 54.62696, 39.70415, Some(key.into()));
        }
        ensure!(
            ZONES.lines().any(|s| s == key),
            "use the exact city key from the display"
        );
        let fixed = match key {
            "Europe/Moscow" => Some((55.75, 37.62)),
            "America/New_York" => Some((40.71, -74.01)),
            "Asia/Katmandu" => Some((27.72, 85.32)),
            _ => None,
        };
        let (lat, lon) = if let Some(ref n) = name {
            ensure!(
                provider::label(n)
                    && n.chars()
                        .all(|c| c.is_alphabetic() || c.is_ascii_digit() || " -.'’‑".contains(c)),
                "invalid name"
            );
            coords.context("custom name requires --coordinates LAT LON")?
        } else if let Some(point) = fixed {
            ensure!(coords.is_none(), "city already has fixed coordinates");
            point
        } else {
            coords.context("city requires --coordinates LAT LON")?
        };
        Self::new(key, lat, lon, name)
    }
    fn local(&self, t: i64) -> OffsetDateTime {
        let stamp = Timestamp::from_second(t).expect("validated forecast timestamp");
        let offset = UtcOffset::from_whole_seconds(self.zone.to_offset(stamp).seconds()).unwrap();
        OffsetDateTime::from_unix_timestamp(t)
            .unwrap()
            .to_offset(offset)
    }
}
fn args(values: &[String]) -> Result<(Place, Option<SocketAddrV4>)> {
    let mut it = values.iter().map(String::as_str);
    let (mut city, mut coords, mut name, mut address) = (None, None, None, None);
    while let Some(flag) = it.next() {
        let v = it.next().context(USAGE)?;
        match flag {
            "--city" if city.is_none() => city = Some(v),
            "--coordinates" if coords.is_none() => {
                coords = Some((v.parse()?, it.next().context(USAGE)?.parse()?))
            }
            "--name" if name.is_none() => name = Some(v.into()),
            "--serve" if address.is_none() => {
                let a: SocketAddrV4 = v.parse()?;
                ensure!(
                    a.port() > 0 && (a.ip().is_private() || a.ip().is_loopback()),
                    "use a loopback or private LAN address"
                );
                address = Some(a);
            }
            _ => bail!(USAGE),
        }
    }
    Ok((
        Place::catalogue(city.context(USAGE)?, coords, name)?,
        address,
    ))
}
fn configured() -> Result<Place> {
    let city = env::var("WEATHER_CITY").unwrap_or_else(|_| "Europe/Moscow".into());
    let name = env::var("WEATHER_NAME").ok();
    let coords = env::var("WEATHER_COORDINATES")
        .ok()
        .map(|s| -> Result<_> {
            let numbers = s.split_whitespace().collect::<Vec<_>>();
            ensure!(numbers.len() == 2, "expected WEATHER_COORDINATES='LAT LON'");
            Ok((numbers[0].parse()?, numbers[1].parse()?))
        })
        .transpose()?;
    ensure!(
        coords.is_some() == name.is_some(),
        "specify both WEATHER_NAME and WEATHER_COORDINATES"
    );
    Place::catalogue(&city, coords, name)
}
fn lan(raw: &str) -> Result<Ipv4Addr> {
    let ip: Ipv4Addr = raw.parse()?;
    ensure!(ip.is_private(), "expected a private LAN address");
    Ok(ip)
}
fn wlan(output: &str) -> Result<Ipv4Addr> {
    let ips = output
        .lines()
        .filter_map(|line| {
            let mut it = line.split_whitespace();
            if it.next()? != "inet" {
                return None;
            }
            Some(it.next()?.split_once('/')?.0)
        })
        .collect::<Vec<_>>();
    ensure!(ips.len() == 1, "expected one Wi-Fi address for CGS1");
    lan(ips[0])
}
fn run(cmd: &mut Command, timeout: u64) -> Result<Vec<u8>> {
    use std::io::{Read, Seek};
    // Drain output even when the preview produces more than a pipe can hold.
    let mut out = tempfile::tempfile()?;
    let mut process = cmd.stdout(out.try_clone()?).stdin(Stdio::null()).spawn()?;
    let deadline = Instant::now() + Duration::from_secs(timeout);
    while process.try_wait()?.is_none() {
        if Instant::now() >= deadline {
            let _ = process.kill();
            let _ = process.wait();
            bail!("command timed out")
        }
        thread::sleep(Duration::from_millis(20));
    }
    let status = process.wait()?;
    ensure!(status.success(), "command failed: {status}");
    out.rewind()?;
    let mut bytes = Vec::new();
    out.read_to_end(&mut bytes)?;
    Ok(bytes)
}
fn device() -> Result<Ipv4Addr> {
    if let Ok(ip) = env::var("LOCAL_AIR_IP") {
        return lan(&ip);
    }
    wlan(&String::from_utf8(run(
        Command::new("adb").args(["-d", "shell", "ip -4 addr show dev wlan0"]),
        5,
    )?)?)
}
fn main() -> Result<()> {
    let argv = env::args().skip(1).collect::<Vec<_>>();
    let Some((cmd, rest)) = argv.split_first() else {
        bail!(USAGE)
    };
    if rest.iter().any(|s| s == "--help" || s == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let (place, address, peer) = match cmd.as_str() {
        "check-forecast" => return smoke::check(rest),
        "weather" => {
            let (p, a) = args(rest)?;
            (p, a, None)
        }
        "serve-device" if rest.is_empty() => {
            let place = configured()?;
            let ip = device()?;
            let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
            route.connect((ip, PORT))?;
            let addr = SocketAddrV4::new(lan(&route.local_addr()?.ip().to_string())?, PORT);
            (place, Some(addr), Some(ip))
        }
        _ => bail!(USAGE),
    };
    let source = provider::Source::live();
    if let Some(addr) = address {
        let socket = TcpListener::bind(addr)?;
        if let Some(ip) = peer {
            println!(
                "{} · http://{addr}/v1/forecast · CGS1 {ip}",
                place.name.as_ref().unwrap_or(&place.key)
            );
        }
        relay::serve(socket, relay::Relay::new(place, source), peer)
    } else {
        println!("{}", source.forecast(&place, None));
        Ok(())
    }
}
