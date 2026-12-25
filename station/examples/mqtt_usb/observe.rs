//! Exercise the real publisher without taking ownership of the sensors or profile.
use air_service::{
    live::Feed,
    model::Status,
    mqtt::{Frame, Link},
};
use serde_json::Value;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

fn frame(state: &Value) -> Option<Frame> {
    if state["version"] != 1
        || state["source"] != "direct"
        || state["simulated"] != false
        || state["clock_trusted"] != true
        || state["clock_available"] != true
    {
        return None;
    }
    let now_ms = state["now_ms"].as_u64()?;
    let mut sensors = Feed::default().snapshot().sensors;
    let pm = &state["sensors"]["pm25"];
    if pm["status"] != "disabled"
        || pm["powered"] != false
        || pm["unit"] != sensors.pm25.unit
        || pm.get("value")? != &Value::Null
        || pm.get("sampled_ms")? != &Value::Null
    {
        return None;
    }
    for (key, r) in [
        ("co2", &mut sensors.co2),
        ("temperature", &mut sensors.temperature),
        ("humidity", &mut sensors.humidity),
        ("tvoc", &mut sensors.tvoc),
    ] {
        let data = &state["sensors"][key];
        let stamp = data["sampled_ms"].as_u64()?;
        let age = data["age_ms"].as_u64()?;
        let value = data["value"].as_f64()? as f32;
        r.stale_after_ms = data["stale_after_ms"].as_u64()?;
        r.polls = data["polls"].as_u64()?;
        if data["status"] != "collecting"
            || data["powered"] != true
            || data["unit"] != r.unit
            || stamp > now_ms
            || age >= r.stale_after_ms
            || r.polls == 0
            || !value.is_finite()
        {
            return None;
        }
        r.status = Status::Collecting;
        r.powered = true;
        r.sampled_ms = Some(stamp);
        r.age_ms = Some(age);
        r.value = Some(value);
    }
    Some(Frame {
        now_ms,
        sensors,
        clock_trusted: true,
        scenario: None,
    })
}

fn read_state() -> io::Result<Frame> {
    let timeout = Duration::from_secs(2);
    let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, 18787).into(), timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.write_all(b"GET /v1/state HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.take(16384).read_to_string(&mut response)?;
    let (_, body) = response
        .split_once("\r\n\r\n")
        .filter(|(headers, _)| headers.starts_with("HTTP/1.1 200 "))
        .ok_or_else(|| io::Error::other("station API unavailable"))?;
    let state: Value = serde_json::from_str(body)?;
    let sample = frame(&state).ok_or_else(|| {
        io::Error::other("need fresh direct readings, trusted time and PM2.5 off")
    })?;
    println!("SAMPLE {}", state["sensors"]);
    Ok(sample)
}

pub(super) fn run() -> io::Result<()> {
    let mqtt = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let usb = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let link = Link::station(
        Ipv4Addr::LOCALHOST,
        mqtt.local_addr()?.port(),
        "lab",
        true,
        None,
    )
    .map_err(io::Error::other)?;
    println!("OBSERVE {}", usb.local_addr()?.port());
    let latest = Arc::new(Mutex::new(read_state()?));
    let source = latest.clone();
    let worker = Arc::new(link).start(move || {
        let sample = source.lock().unwrap();
        Frame {
            now_ms: sample.now_ms,
            sensors: sample.sensors,
            clock_trusted: true,
            scenario: None,
        }
    })?;
    let client = mqtt.accept()?.0;
    let bridge = thread::spawn(move || super::bridge(client, &usb));
    let deadline = Instant::now() + Duration::from_secs(60);
    while !Path::new("stop").exists() {
        if Instant::now() >= deadline || bridge.is_finished() {
            return Err(io::Error::other("USB observation interrupted"));
        }
        thread::sleep(Duration::from_millis(500));
        let sample = read_state()?;
        *latest.lock().unwrap() = sample;
    }
    drop(worker);
    bridge.join().unwrap()?;
    println!("STOPPED");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_fresh_direct_samples_with_particles_off() {
        let mut state = serde_json::to_value(Feed::default().snapshot()).unwrap();
        state["now_ms"] = json!(1000);
        state["clock_available"] = json!(true);
        state["clock_trusted"] = json!(true);
        for key in ["co2", "humidity", "temperature", "tvoc"] {
            let r = &mut state["sensors"][key];
            r["powered"] = json!(true);
            r["status"] = json!("collecting");
            r["value"] = json!(24.1);
            r["sampled_ms"] = json!(900);
            r["age_ms"] = json!(100);
            r["polls"] = json!(1);
        }
        let sample = frame(&state).unwrap();
        assert_eq!(sample.sensors.temperature.value, Some(24.1));
        assert_eq!(sample.sensors.co2.sampled_ms, Some(900));
        assert_eq!(sample.sensors.pm25.status, Status::Disabled);
        assert!(sample.scenario.is_none());
        for (path, value) in [
            ("/simulated", json!(true)),
            ("/clock_trusted", json!(false)),
            ("/sensors/pm25/powered", json!(true)),
            ("/sensors/co2/age_ms", json!(6000)),
            ("/sensors/tvoc/sampled_ms", json!(1001)),
            ("/sensors/humidity/unit", json!("ppm")),
        ] {
            let mut invalid = state.clone();
            *invalid.pointer_mut(path).unwrap() = value;
            assert!(frame(&invalid).is_none(), "{path}");
        }
    }
}
