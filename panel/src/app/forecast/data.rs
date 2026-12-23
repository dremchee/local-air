//! Keep fixtures and opt-in LAN reports on separate clocks and input paths.
use super::clock::ForecastClock;
use crate::location::Selection;
use serde::Deserialize;
use serde_json::Value;

const START: i64 = 1_797_411_600; // 2026-12-16 12:00 Moscow, at virtual t=0
const END: i64 = 1_798_750_800; // 2027-01-01 00:00 Moscow
const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
const MOSCOW: i64 = 3 * HOUR;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Ready(Box<Report>),
    Loading,
    NoClock,
    NoCity,
    Offline,
    Error,
    Stale,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Report {
    #[serde(skip)]
    pub city: Selection,
    #[serde(skip)]
    pub place_name: Option<String>,
    pub issued_s: i64,
    #[serde(default)]
    pub clock_s: i64,
    pub hourly: Vec<Hour>,
    pub daily: Vec<Day>,
    pub uv: Option<u8>,
    pub next_uv: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Hour {
    pub at_s: i64,
    pub temp: i16,
    pub sky: Sky,
    pub aqi: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Day {
    pub at_s: i64,
    pub low: i16,
    pub high: i16,
    // A polar day or night can omit one icon. Both fields must be explicit.
    #[serde(deserialize_with = "Option::deserialize")]
    pub day: Option<Sky>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub night: Option<Sky>,
    pub aqi_min: Option<u16>,
    pub aqi_max: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sky {
    #[serde(skip)]
    Unknown,
    Sun,
    Moon,
    Cloud,
    Fog,
    Haze,
    Wind,
    Sleet,
    Rain,
    Snow,
    PartlyCloudy,
    PartlyCloudyNight,
}

impl State {
    #[cfg(test)]
    pub(super) fn read(s: &Value) -> Option<Self> {
        if s.get("simulated")? != true {
            return None;
        }
        let forecast = s.get("forecast")?;
        Some(Self::read_replay(forecast, s["now_ms"].as_u64()))
    }

    pub(super) fn read_replay(forecast: &Value, now_ms: Option<u64>) -> Self {
        Self::parse(forecast, now_ms).unwrap_or(Self::Error)
    }

    pub(super) fn demo_time(f: &Value, now_ms: Option<u64>) -> Option<i64> {
        let clock = f.get("clock_s")?.as_i64()?;
        if f.get("source")? != "moscow_demo_v1"
            || !(START..END).contains(&clock)
            || clock != START + (now_ms? / 1000) as i64
        {
            return None;
        }
        Some(clock)
    }

    fn parse(f: &Value, now_ms: Option<u64>) -> Option<Self> {
        let clock = Self::demo_time(f, now_ms)?;
        match f.get("status")?.as_str()? {
            "offline" => return Some(Self::Offline),
            "unsupported" => return Some(Self::Unsupported),
            "ready" => {}
            _ => return Some(Self::Error),
        }

        let issued = f.get("issued_s")?.as_i64()?;
        if !(START..=clock).contains(&issued) {
            return None;
        }
        let mut report = Report::deserialize(f).ok()?;
        report.city = Selection::from_key("Europe/Moscow");
        let first = issued / HOUR * HOUR;
        let midnight = (issued + MOSCOW) / DAY * DAY - MOSCOW;
        if !matches!(report.uv, Some(0..=20))
            || report.hourly.len() != 24
            || report.daily.len() != 15
            || !report.hourly.iter().enumerate().all(|(i, h)| {
                h.at_s == first + i as i64 * HOUR
                    && (-100..=70).contains(&h.temp)
                    && matches!(h.aqi, Some(0..=500))
            })
            || !report.daily.iter().enumerate().all(|(i, d)| {
                d.at_s == midnight + i as i64 * DAY
                    && -100 <= d.low
                    && d.low <= d.high
                    && d.high <= 70
                    && d.day.is_some()
                    && d.night.is_some()
                    && d.aqi_min.is_some()
                    && d.aqi_min <= d.aqi_max
                    && matches!(d.aqi_max, Some(0..=500))
            })
        {
            return None;
        }
        // The summary displays the first hour as current. Expire the entire
        // bulletin at the next hour, even if later slots are still in the future.
        if clock >= first + HOUR {
            Some(Self::Stale)
        } else {
            Some(Self::Ready(Box::new(report)))
        }
    }
}

pub(super) fn valid_place_name(name: &str) -> bool {
    name.trim() == name
        && name.chars().count() <= 48
        && name.chars().any(char::is_alphabetic)
        && name
            .chars()
            .all(|c| c.is_alphabetic() || c.is_ascii_digit() || " -.'’‑".contains(c))
}

impl State {
    pub(super) fn from_feed(
        city: Selection,
        now: Option<i64>,
        message: Option<std::result::Result<&Value, ()>>,
    ) -> Self {
        let Some(clock) = ForecastClock::for_city(city) else {
            return Self::NoCity;
        };
        let Some(now) = now.filter(|s| (1_577_836_800..4_102_444_800).contains(s)) else {
            return Self::NoClock;
        };
        let f = match message {
            None => return Self::Loading,
            Some(Err(())) => return Self::Offline,
            Some(Ok(f)) => f,
        };
        // Older panels must never label a nearby town's forecast as the zone capital.
        let place_name = if let Some(id) = city.place_id() {
            if f["source"] != "open_meteo_geo_v1" || f["place_id"].as_u64() != Some(u64::from(id)) {
                return Self::Unsupported;
            }
            None
        } else {
            match (f["source"].as_str(), f.get("place_name")) {
                (Some("open_meteo_v1"), None) => None,
                (Some("open_meteo_place_v1"), Some(Value::String(name)))
                    if valid_place_name(name) =>
                {
                    Some(name.clone())
                }
                _ => return Self::Error,
            }
        };
        if f["city"].as_str() != city.key() {
            return Self::Unsupported;
        }
        let Some(issued) = f["issued_s"].as_i64() else {
            return Self::Error;
        };
        if issued > now || issued < 1_577_836_800 {
            return Self::Error;
        }
        if issued / HOUR != now / HOUR || clock.local(issued).date() != clock.local(now).date() {
            return Self::Stale;
        }
        match f["status"].as_str() {
            Some("ready") => (),
            Some("offline") => return Self::Offline,
            Some("unsupported") => return Self::Unsupported,
            _ => return Self::Error,
        }
        let Ok(mut r) = Report::deserialize(f) else {
            return Self::Error;
        };
        let now_date = clock.local(now).date();
        if r.hourly.len() != 24
            || r.uv.is_some_and(|uv| uv > 30)
            || r.next_uv.is_some_and(|uv| uv > 30)
            || !(1..=15).contains(&r.daily.len())
            || !r.hourly.iter().enumerate().all(|(i, h)| {
                h.at_s == (now / HOUR + i as i64) * HOUR
                    && (-100..=70).contains(&h.temp)
                    && h.aqi.is_none_or(|a| a <= 500)
            })
            || !r.daily.iter().enumerate().all(|(i, d)| {
                // Check local calendar days. There may be 23 or 25 hours between noons.
                let at = clock.local(d.at_s);
                let aqi = match (d.aqi_min, d.aqi_max) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a <= b && b <= 500,
                    _ => false,
                };
                at.date().to_julian_day() == now_date.to_julian_day() + i as i32
                    && at.to_hms() == (12, 0, 0)
                    && -100 <= d.low
                    && d.low <= d.high
                    && d.high <= 70
                    && (d.day.is_some() || d.night.is_some())
                    && aqi
            })
        {
            return Self::Error;
        }
        r.city = city;
        r.place_name = place_name;
        r.clock_s = now;
        Self::Ready(Box::new(r))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn snapshot() -> Value {
        let hourly: Vec<_> = (0..24)
            .map(|i| {
                json!({
                    "at_s": START + i * HOUR, "temp": -6, "sky": "sun", "aqi": 43
                })
            })
            .collect();
        let daily: Vec<_> = (0..15)
            .map(|i| {
                json!({
                    "at_s": START - 12 * HOUR + i * DAY, "low": -11, "high": -4,
                    "day": "partly_cloudy", "night":"moon", "aqi_min": 32, "aqi_max": 111
                })
            })
            .collect();
        json!({"version":1,"sensors":{},"simulated":true,"now_ms":0,"forecast":{
            "source":"moscow_demo_v1","status":"ready","clock_s":START,
            "issued_s":START,"uv":1,"hourly":hourly,"daily":daily
        }})
    }

    #[test]
    fn real_snapshots_are_excluded_and_indoor_pm_is_irrelevant() {
        let mut s = snapshot();
        let Some(State::Ready(ready)) = State::read(&s) else {
            panic!()
        };
        assert_eq!(ready.hourly[0].aqi, Some(43));
        assert_eq!(ready.hourly[0].sky, Sky::Sun);
        assert_eq!(ready.daily[0].day, Some(Sky::PartlyCloudy));
        s["sensors"] = json!({"pm25":{"value":999}});
        assert_eq!(State::read(&s), Some(State::Ready(ready)));
        s["simulated"] = json!(false);
        assert_eq!(State::read(&s), None);
        assert_eq!(State::read(&json!({"simulated":true})), None);
        assert_eq!(
            State::read(&json!({"simulated":true,"forecast":null})),
            Some(State::Error)
        );
    }

    #[test]
    fn failed_requests_never_expose_cached_values() {
        let mut s = snapshot();
        for (status, expected) in [
            ("offline", State::Offline),
            ("error", State::Error),
            ("unsupported", State::Unsupported),
            ("unknown", State::Error),
        ] {
            s["forecast"]["status"] = json!(status);
            assert_eq!(State::read(&s), Some(expected));
        }
    }

    #[test]
    fn expiry_and_recovery_follow_the_virtual_clock() {
        let mut s = snapshot();
        s["now_ms"] = json!(3_599_999);
        s["forecast"]["clock_s"] = json!(START + HOUR - 1);
        assert!(matches!(State::read(&s), Some(State::Ready(_))));
        s["now_ms"] = json!(3_600_000);
        s["forecast"]["clock_s"] = json!(START + HOUR);
        assert_eq!(State::read(&s), Some(State::Stale));
        s["forecast"]["issued_s"] = json!(START + HOUR);
        // Moving the issue date alone cannot revive the old series.
        assert_eq!(State::read(&s), Some(State::Error));
        for (i, h) in s["forecast"]["hourly"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            h["at_s"] = json!(START + (i as i64 + 1) * HOUR);
        }
        assert!(matches!(State::read(&s), Some(State::Ready(_))));
    }

    #[test]
    fn malformed_bulletins_are_rejected_in_full() {
        for (path, bad) in [
            ("/now_ms", json!(-1)),
            ("/forecast/source", json!("other")),
            ("/forecast/clock_s", json!(START + 1)),
            ("/forecast/issued_s", json!(START + 1)),
            ("/forecast/issued_s", json!(i64::MIN)),
            ("/forecast/uv", json!(255)),
            ("/forecast/hourly", json!([])),
            ("/forecast/hourly/1/at_s", json!(START)),
            ("/forecast/hourly/5/sky", json!("unknown")),
            ("/forecast/hourly/23/temp", json!(-101)),
            ("/forecast/hourly/23/aqi", json!(501)),
            ("/forecast/daily/14/at_s", json!(i64::MAX)),
            ("/forecast/daily/1/low", json!(0)),
            ("/forecast/daily/0/aqi_min", json!(112)),
            ("/forecast/daily/6/night", Value::Null),
        ] {
            let mut s = snapshot();
            *s.pointer_mut(path).unwrap() = bad;
            assert_eq!(State::read(&s), Some(State::Error), "{path}");
        }
    }
}
