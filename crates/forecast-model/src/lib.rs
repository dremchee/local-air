//! Shared Open-Meteo input validation and civil-day aggregation.
use serde_json::{json, Value};

pub const HOUR: i64 = 3600;
pub const WEATHER: &[(&str, &str)] = &[
    ("temperature_2m", "°C"),
    ("weather_code", "wmo code"),
    ("is_day", ""),
    ("uv_index", ""),
];
pub const AIR: &[(&str, &str)] = &[("us_aqi", "USAQI")];

pub struct Grid {
    first: i64,
    count: usize,
    rows: Value,
}

impl Grid {
    pub fn read(mut data: Value, fields: &[(&str, &str)]) -> Option<Self> {
        let units = &data["hourly_units"];
        if data["utc_offset_seconds"] != 0 || units["time"] != "unixtime" {
            return None;
        }
        let mut rows = data.get_mut("hourly")?.take();
        let times = rows["time"].as_array()?;
        let count = times.len();
        let first = times.first()?.as_i64()?;
        if count > 408
            || first % HOUR != 0
            || !(1_500_000_000..4_200_000_000).contains(&first)
            || !times
                .iter()
                .enumerate()
                .all(|(i, t)| t.as_i64() == Some(first + i as i64 * HOUR))
            || !fields.iter().all(|&(key, unit)| {
                data["hourly_units"][key] == unit
                    && rows[key].as_array().is_some_and(|v| v.len() == count)
            })
        {
            return None;
        }
        // The validated timestamps are fully described by first, count and HOUR.
        rows.as_object_mut()?.remove("time");
        Some(Self { first, count, rows })
    }

    fn index(&self, t: i64) -> Option<usize> {
        let index = usize::try_from(t.checked_sub(self.first)?.div_euclid(HOUR)).ok()?;
        (index < self.count).then_some(index)
    }

    pub fn uv_at(&self, t: i64) -> Option<i16> {
        number(&self.rows["uv_index"][self.index(t)?], 0., 30.)
    }
}

// Halves round away from zero, like the panel and the OEM Qt formatting.
fn number(v: &Value, min: f64, max: f64) -> Option<i16> {
    let n = v.as_f64()?;
    (min..=max).contains(&n).then(|| n.round() as i16)
}

// Higher indices take precedence in the daily icon, even for a single hour of snow.
pub const SKY: [&str; 8] = [
    "sun",
    "moon",
    "partly_cloudy",
    "partly_cloudy_night",
    "cloud",
    "fog",
    "rain",
    "snow",
];
fn sky(code: &Value, light: u64) -> Option<usize> {
    Some(match code.as_u64()? {
        0 | 1 => (1 - light) as usize,
        2 => (3 - light) as usize,
        3 => 4,
        45 | 48 => 5,
        51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80..=82 | 95 | 96 | 99 => 6,
        71 | 73 | 75 | 77 | 85 | 86 => 7,
        _ => return None,
    })
}

struct Hour {
    time: i64,
    temp: i16,
    light: u64,
    icon: usize,
    aqi: Option<i16>,
}

fn sample(weather: &Grid, air: Option<&Grid>, time: i64) -> Option<Hour> {
    let i = weather.index(time)?;
    let rows = &weather.rows;
    let light = rows["is_day"][i].as_u64().filter(|&v| v <= 1)?;
    Some(Hour {
        time,
        temp: number(&rows["temperature_2m"][i], -100., 70.)?,
        light,
        icon: sky(&rows["weather_code"][i], light)?,
        aqi: air.and_then(|a| number(&a.rows["us_aqi"][a.index(time)?], 0., 500.)),
    })
}

/// Keep the v1 relay compatible with displays that only understand seven icons.
pub fn summarize(
    issued: i64,
    weather: Grid,
    air: Option<Grid>,
    local_time: impl Fn(i64) -> time::OffsetDateTime,
) -> Option<Value> {
    aggregate(issued, weather, air, local_time, |index| match SKY[index] {
        "fog" => "cloud",
        name => name,
    })
}

pub fn summarize_for_display(
    issued: i64,
    weather: Grid,
    air: Option<Grid>,
    local_time: impl Fn(i64) -> time::OffsetDateTime,
) -> Option<Value> {
    aggregate(issued, weather, air, local_time, |index| SKY[index])
}

fn aggregate(
    issued: i64,
    weather: Grid,
    air: Option<Grid>,
    local_time: impl Fn(i64) -> time::OffsetDateTime,
    icon_name: impl Fn(usize) -> &'static str,
) -> Option<Value> {
    let start = weather.first + weather.index(issued)? as i64 * HOUR;
    let at = |t| sample(&weather, air.as_ref(), t);
    let mut hourly = Vec::with_capacity(24);
    for i in 0..24 {
        let h = at(start + i * HOUR)?;
        hourly
            .push(json!({"at_s": h.time, "temp": h.temp, "sky": icon_name(h.icon), "aqi": h.aqi}));
    }
    let uv = weather.uv_at(start);
    // A fractional-hour zone may already be on the next date at issue time.
    let mut date = local_time(issued).date();
    let mut t = start;
    let mut local = local_time(t);
    while local.date() < date {
        t += HOUR;
        weather.index(t)?;
        local = local_time(t);
    }
    loop {
        let previous = local_time(t - HOUR);
        if previous.date() != date {
            break;
        }
        t -= HOUR;
        weather.index(t)?;
        local = previous;
    }
    let mut daily = Vec::with_capacity(15);
    'days: for _ in 0..15 {
        let mut low = i16::MAX;
        let mut high = i16::MIN;
        let mut icons = [None; 2];
        let mut air_range = Some((i16::MAX, i16::MIN));
        let mut noon = None;
        while local.date() == date {
            let Some(h) = at(t) else {
                break 'days;
            };
            if local.hour() == 12 {
                noon = Some(t - i64::from(local.minute()) * 60 - i64::from(local.second()));
            }
            low = low.min(h.temp);
            high = high.max(h.temp);
            let icon = &mut icons[h.light as usize];
            *icon = (*icon).max(Some(h.icon));
            // A single missing hour invalidates both daily AQI extrema.
            air_range = air_range
                .zip(h.aqi)
                .map(|((min, max), value)| (min.min(value), max.max(value)));
            t += HOUR;
            local = local_time(t);
        }
        let Some(noon) = noon else {
            break;
        };
        let [night, day] = icons.map(|i| i.map(&icon_name));
        daily.push(json!({
            "at_s": noon, "day": day, "night": night,
            "low": low, "high": high,
            "aqi_min": air_range.map(|(min, _)| min),
            "aqi_max": air_range.map(|(_, max)| max),
        }));
        date = date.next_day()?;
    }
    if daily.is_empty() {
        return None;
    }
    let mut report = json!({"issued_s":issued,"status":"ready","uv":uv});
    report["hourly"] = Value::Array(hourly);
    report["daily"] = Value::Array(daily);
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use time::OffsetDateTime;

    const START: i64 = 20_000 * 86_400;

    fn grid() -> Grid {
        let times = (0..408).map(|i| START + i * HOUR).collect::<Vec<_>>();
        let mut units = json!({"time": "unixtime"});
        let mut rows = json!({"time": times});
        for &(name, unit) in WEATHER {
            units[name] = json!(unit);
            rows[name] = json!(vec![0; 408]);
        }
        Grid::read(
            json!({"utc_offset_seconds":0, "hourly_units":units, "hourly":rows}),
            WEATHER,
        )
        .unwrap()
    }

    #[test]
    fn out_of_range_timestamps_are_rejected_before_calendar_conversion() {
        for t in [i64::MIN, i64::MAX, START - 1] {
            assert_eq!(grid().uv_at(t), None);
            assert!(
                summarize(t, grid(), None, |_| panic!("unexpected local conversion")).is_none()
            );
        }
    }

    #[test]
    fn fog_reaches_the_display_without_changing_the_v1_relay() {
        let weather = || {
            let mut weather = grid();
            weather.rows["weather_code"][0] = json!(45);
            weather.rows["weather_code"][1] = json!(48);
            weather
        };
        let local = |t| OffsetDateTime::from_unix_timestamp(t).unwrap();
        let display = summarize_for_display(START, weather(), None, local).unwrap();
        let relay = summarize(START, weather(), None, local).unwrap();
        assert_eq!(display["hourly"][0]["sky"], "fog");
        assert_eq!(display["daily"][0]["night"], "fog");
        assert_eq!(relay["hourly"][1]["sky"], "cloud");
        assert_eq!(relay["daily"][0]["night"], "cloud");
    }

    #[test]
    fn complete_forecast_converts_each_hour_once_during_aggregation() {
        let calls = Cell::new(0);
        let mut weather = grid();
        weather.rows["weather_code"][2] = json!(71);
        weather.rows["temperature_2m"][0] = json!(-10);
        weather.rows["temperature_2m"][23] = json!(12);
        let result = summarize(START, weather, None, |t| {
            calls.set(calls.get() + 1);
            OffsetDateTime::from_unix_timestamp(t).unwrap()
        })
        .unwrap();
        let first = &result["daily"][0];
        assert_eq!(first["low"], -10);
        assert_eq!(first["high"], 12);
        assert_eq!(first["night"], "snow");
        assert_eq!(first["day"], Value::Null);
        assert_eq!(result["daily"].as_array().unwrap().len(), 15);
        // Include issue time, the previous date and the final day boundary.
        assert!(
            calls.get() <= 15 * 24 + 3,
            "{} local conversions",
            calls.get()
        );
    }

    #[test]
    fn calendar_search_stops_at_the_grid_boundary() {
        let calls = Cell::new(0);
        assert!(summarize(START, grid(), None, |_| {
            calls.set(calls.get() + 1);
            assert!(calls.get() <= 410);
            OffsetDateTime::UNIX_EPOCH
        })
        .is_none());
    }

    #[test]
    fn halves_round_away_from_zero() {
        for (v, expected) in [(2.5, 3), (-0.5, -1), (-3.5, -4), (98.5, 99), (1.4, 1)] {
            assert_eq!(number(&json!(v), -100., 100.), Some(expected));
        }
        assert_eq!(number(&json!(100.5), -100., 100.), None);
    }
}
