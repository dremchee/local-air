//! Offline forecast fixtures. The warm replay and its indoor readings are unchanged.
use air_service::simulation::{Scenario, Simulation};
use serde_json::{json, Value};
use std::{env, error::Error, fs, path::PathBuf};

const START: i64 = 1_797_411_600; // 2026-12-16 12:00 in Moscow
const HOUR: i64 = 3600;
const CASES: [(&str, u64); 6] = [
    ("ready", 0),
    ("offline", 600_000),
    ("error", 1_200_000),
    ("stale", 3_600_000),
    ("unsupported", 3_900_000),
    ("recovered", 4_200_000),
];

// Synthetic outdoor values. Extra hour for the next bulletin after recovery.
const HOURS: [(i16, &str, u16); 25] = [
    (-6, "sun", 43),
    (-5, "partly_cloudy", 48),
    (-4, "sun", 56),
    (-5, "cloud", 67),
    (-6, "snow", 74),
    (-7, "snow", 82),
    (-7, "cloud", 91),
    (-8, "cloud", 105),
    (-8, "moon", 111),
    (-9, "moon", 99),
    (-10, "cloud", 78),
    (-10, "moon", 61),
    (-11, "moon", 53),
    (-11, "cloud", 45),
    (-12, "snow", 38),
    (-12, "snow", 35),
    (-11, "cloud", 32),
    (-10, "cloud", 36),
    (-10, "moon", 45),
    (-9, "cloud", 55),
    (-8, "snow", 76),
    (-8, "snow", 89),
    (-7, "partly_cloudy", 81),
    (-6, "sun", 60),
    (-4, "partly_cloudy", 47),
];

const DAYS: [(i16, i16, &str, &str, u16, u16); 15] = [
    (-11, -4, "sun", "moon", 32, 111),
    (-12, -3, "snow", "cloud", 32, 89),
    (-8, -1, "partly_cloudy", "snow", 48, 73),
    (-3, 3, "rain", "rain", 24, 46),
    (-1, 4, "cloud", "cloud", 28, 59),
    (-6, 1, "snow", "snow", 61, 108),
    (-10, -5, "snow", "cloud", 74, 132),
    (-14, -8, "sun", "moon", 95, 155),
    (-16, -9, "partly_cloudy", "moon", 70, 127),
    (-13, -7, "cloud", "snow", 35, 83),
    (-9, -4, "snow", "cloud", 21, 44),
    (-6, 0, "partly_cloudy", "cloud", 25, 68),
    (-3, 2, "rain", "snow", 49, 90),
    (-8, -2, "cloud", "moon", 54, 105),
    (-12, -6, "sun", "moon", 38, 71),
];

fn snapshot(sim: &mut Simulation, case: &str, now_ms: u64) -> serde_json::Result<Value> {
    let mut snapshot = serde_json::to_value(sim.advance_to(now_ms))?;
    let clock_s = START + (now_ms / 1000) as i64;
    let mut forecast = json!({"source":"moscow_demo_v1", "clock_s":clock_s, "status":case});
    if matches!(case, "ready" | "stale" | "recovered") {
        // A stale snapshot still carries the old bulletin, testing expiry in the panel.
        let skip = usize::from(case == "recovered");
        forecast["status"] = json!("ready");
        forecast["issued_s"] = json!(START + skip as i64 * HOUR);
        forecast["uv"] = json!(1);
        forecast["hourly"] = HOURS
            .iter()
            .enumerate()
            .skip(skip)
            .take(24)
            .map(|(i, &(temp, sky, aqi))| {
                let at_s = START + i as i64 * HOUR;
                json!({ "at_s":at_s, "temp":temp, "sky":sky, "aqi":aqi })
            })
            .collect();
        forecast["daily"] = DAYS
            .iter()
            .enumerate()
            .map(|(i, &(low, high, day, night, aqi_min, aqi_max))| {
                let at_s = START - 12 * HOUR + i as i64 * 24 * HOUR;
                json!({"at_s":at_s, "low":low, "high":high, "day":day, "night":night,
                    "aqi_min":aqi_min, "aqi_max":aqi_max})
            })
            .collect();
    }
    snapshot["forecast"] = forecast;
    Ok(snapshot)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(dir), None) = (args.next(), args.next()) else {
        return Err("usage: forecast <NEW_DIRECTORY>".into());
    };
    let dir = PathBuf::from(dir);
    fs::create_dir(&dir)?;
    let mut sim = Simulation::new(Scenario::Warm, true);
    for (name, now_ms) in CASES {
        let state = snapshot(&mut sim, name, now_ms)?;
        fs::write(
            dir.join(format!("{name}.json")),
            serde_json::to_vec_pretty(&state)?,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixtures_only_extend_the_indoor_replay() {
        let mut sim = Simulation::new(Scenario::Warm, true);
        let mut original = Simulation::new(Scenario::Warm, true);
        for (case, now) in CASES {
            let mut s = snapshot(&mut sim, case, now).unwrap();
            let f = s.as_object_mut().unwrap().remove("forecast").unwrap();
            assert_eq!(s, serde_json::to_value(original.advance_to(now)).unwrap());
            assert_eq!(s["sensors"].as_object().unwrap().len(), 5);
            assert_eq!(s["indices"].as_object().unwrap().len(), 2);
            if matches!(case, "ready" | "stale" | "recovered") {
                assert_eq!(f["hourly"].as_array().unwrap().len(), 24);
                assert_eq!(f["daily"].as_array().unwrap().len(), 15);
                assert_eq!(f["hourly"][0]["at_s"], f["issued_s"]);
                assert_eq!(
                    f["hourly"][0]["aqi"],
                    if case == "recovered" { 48 } else { 43 }
                );
            } else {
                assert_eq!(f["status"], case);
                assert!(f.get("hourly").is_none() && f.get("daily").is_none());
            }
        }
    }
}
