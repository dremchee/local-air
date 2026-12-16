//! CGS1 type 12 uplink only. Existing HA subscriptions own their discovery topics.
use super::{sample, Batch, Frame, Link, Sent, KEYS};
use rumqttc::{AsyncClient, ClientError, QoS};
use serde_json::{json, Value};
use std::path::Path;

impl Link {
    pub fn use_qingping(&mut self, address: &str) -> Result<(), &'static str> {
        let address = address.trim();
        if !self.physical
            || address.len() != 17
            || !address.bytes().enumerate().all(|(i, b)| {
                if i % 3 == 2 {
                    b == b':'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            return Err("invalid station MAC");
        }
        let mac = address.replace(':', "").to_ascii_uppercase();
        if mac == "000000000000" || u8::from_str_radix(&mac[..2], 16).unwrap() & 1 != 0 {
            return Err("invalid station MAC");
        }
        self.qingping = Some(mac);
        self.ha_discovery = false;
        Ok(())
    }
}

fn battery(dir: &Path) -> Option<Value> {
    let read = |key: &str| std::fs::read_to_string(dir.join(key)).ok();
    let value = read("capacity")?.trim().parse::<u8>().ok()?;
    if value > 100 || read("present")?.trim() != "1" {
        return None;
    }
    let status = match read("status")?.trim() {
        "Discharging" => 0,
        "Charging" => 1,
        "Full" => 2,
        _ => return None,
    };
    Some(json!({"value": value, "status": status}))
}

impl Sent {
    pub(super) fn publish_qingping(
        &mut self,
        mac: &str,
        client: &AsyncClient,
        frame: Frame,
        batch: Batch,
    ) -> Result<(usize, bool), ClientError> {
        let Some((payload, has_values)) = self.qingping_packet(mac, frame, batch, || {
            battery(Path::new("/sys/class/power_supply/battery"))
        }) else {
            return Ok((0, false));
        };
        client.try_publish(
            format!("qingping/{mac}/up"),
            QoS::AtLeastOnce,
            false,
            payload.to_string(),
        )?;
        Ok((1, has_values))
    }

    fn qingping_packet(
        &mut self,
        mac: &str,
        frame: Frame,
        batch: Batch,
        battery: impl FnOnce() -> Option<Value>,
    ) -> Option<(Value, bool)> {
        if frame.scenario.is_some() || frame.now_ms < 1000 {
            return None;
        }
        let s = frame.sensors;
        let readings =
            [s.co2, s.pm25, s.temperature, s.humidity, s.tvoc].map(|r| sample(frame.now_ms, r));
        let stamps = readings.map(|r| Some(r.map(|(at, _)| at)));
        if batch == Batch::Tick && self.0 == stamps {
            return None;
        }
        self.0 = stamps;
        let latest = readings.iter().flatten().map(|(at, _)| *at).max();
        let mut point = json!({"timestamp":{"value":latest.unwrap_or(frame.now_ms) / 1000},
                              "pm10":{"status":3,"value":99999}});
        // The type 12 HACS handler recognizes 99999 only for particle sensors.
        // On other channels it would import that number as a real measurement.
        for (key, reading) in KEYS.into_iter().zip(readings) {
            point[key] = match reading {
                Some((_, value)) => json!({"status":0,"value":value}),
                None if key == "pm25" => json!({"status":3,"value":99999}),
                None => json!({"status":3}),
            };
        }
        if let Some(power) = battery() {
            point["battery"] = power;
        }
        let payload = json!({
            "mac": mac, "type":"12", "timestamp":frame.now_ms / 1000,
            "third_state":1, "version":concat!("local-air/",env!("CARGO_PKG_VERSION")),
            "sensorData":[point]
        });
        Some((payload, latest.is_some()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        live::Feed,
        simulation::{Scenario, Status},
    };

    #[test]
    fn only_a_station_with_a_valid_unicast_address_can_use_qingping() {
        let address = "02:08:00:aa:cd:ef";
        assert!(Link::new(1883, "lab", false)
            .unwrap()
            .use_qingping(address)
            .is_err());
        let mut link =
            Link::station(std::net::Ipv4Addr::LOCALHOST, 1883, "lab", true, None).unwrap();
        for bad in [
            "",
            "00:00:00:00:00:00",
            "ff:ff:ff:ff:ff:ff",
            "01:12:34:56:78:90",
            "02:00:01:02:03:zz",
            "02:00:01:02:03:/+",
        ] {
            assert!(link.use_qingping(bad).is_err());
        }
        link.use_qingping(address).unwrap();
        assert_eq!(link.qingping.as_deref(), Some("020800AACDEF"));
        assert!(!link.ha_discovery);
        assert!(!link.health().to_string().contains("020800AACDEF"));
    }

    #[test]
    fn live_point_uses_sample_time_suppresses_repeats_and_marks_unavailable_channels() {
        const NOW: u64 = 1_797_336_004_000;
        let mut s = Feed::default().snapshot().sensors;
        for (r, value) in [
            (&mut s.co2, 617.),
            (&mut s.temperature, 22.5),
            (&mut s.humidity, 55.),
            (&mut s.pm25, 4.),
            (&mut s.tvoc, 321.),
        ] {
            r.status = Status::Collecting;
            r.powered = true;
            r.value = Some(value);
            r.sampled_ms = Some(NOW - 1000);
            r.age_ms = Some(1000);
            r.stale_after_ms = 3000;
        }
        let mut sent = Sent::default();
        let mut send = |sensors, now_ms, scenario, batch| {
            sent.qingping_packet(
                "020800AACDEF",
                Frame {
                    sensors,
                    now_ms,
                    scenario,
                },
                batch,
                || Some(json!({"value":99,"status":1})),
            )
        };
        assert!(send(s, NOW, Some(Scenario::Warm), Batch::Announce).is_none());
        assert!(send(s, 0, None, Batch::Announce).is_none());
        let (data, available) = send(s, NOW, None, Batch::Announce).unwrap();
        assert!(available);
        assert_eq!(data["type"], "12");
        assert_eq!(data["timestamp"], NOW / 1000);
        assert_eq!(
            data["sensorData"],
            json!([{
                "timestamp":{"value":NOW/1000-1},
                "co2":{"value":617.0,"status":0}, "temperature":{"value":22.5,"status":0},
                "humidity":{"value":55.0,"status":0}, "tvoc":{"value":321.0,"status":0},
                "pm25":{"value":4.0,"status":0}, "pm10":{"value":99999,"status":3},
                "battery":{"value":99,"status":1}
            }])
        );
        assert!(send(s, NOW + 100, None, Batch::Tick).is_none());
        let (manual, _) = send(s, NOW + 1000, None, Batch::Report).unwrap();
        assert_eq!(manual["sensorData"], data["sensorData"]);
        s.co2.value = Some(99999.);
        s.tvoc.status = Status::Preparing;
        s.pm25.age_ms = Some(3000);
        s.temperature.sampled_ms = Some(NOW + 100);
        s.humidity.powered = false;
        let (empty, has_values) = send(s, NOW, None, Batch::Tick).unwrap();
        assert!(!has_values);
        let point = &empty["sensorData"][0];
        assert_eq!(point["pm25"], json!({"status":3,"value":99999}));
        for key in ["co2", "tvoc", "temperature", "humidity"] {
            assert_eq!(point[key], json!({"status":3}));
        }
    }
}
