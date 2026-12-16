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
        let rows = data.get_mut("hourly")?.take();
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
        Some(Self { first, count, rows })
    }

    fn index(&self, t: i64) -> Option<usize> {
        let index = usize::try_from((t - self.first).div_euclid(HOUR)).ok()?;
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
pub const SKY: [&str; 7] = [
    "sun",
    "moon",
    "partly_cloudy",
    "partly_cloudy_night",
    "cloud",
    "rain",
    "snow",
];
fn sky(code: &Value, light: u64) -> Option<usize> {
    Some(match code.as_u64()? {
        0 | 1 => (1 - light) as usize,
        2 => (3 - light) as usize,
        3 | 45 | 48 => 4,
        51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80..=82 | 95 | 96 | 99 => 5,
        71 | 73 | 75 | 77 | 85 | 86 => 6,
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

pub fn summarize(
    issued: i64,
    weather: Grid,
    air: Option<Grid>,
    local_time: impl Fn(i64) -> time::OffsetDateTime,
) -> Option<Value> {
    let start = issued.div_euclid(HOUR) * HOUR;
    let at = |t| sample(&weather, air.as_ref(), t);
    let mut hourly = Vec::with_capacity(24);
    for i in 0..24 {
        let h = at(start + i * HOUR)?;
        hourly.push(json!({"at_s": h.time, "temp": h.temp, "sky": SKY[h.icon], "aqi": h.aqi}));
    }
    let uv = weather.uv_at(start);
    // A fractional-hour zone may already be on the next date at issue time.
    let mut date = local_time(issued).date();
    let mut t = start;
    while local_time(t).date() < date {
        t += HOUR;
    }
    while local_time(t - HOUR).date() == date {
        t -= HOUR;
    }
    let mut daily = Vec::with_capacity(15);
    'days: for _ in 0..15 {
        let mut hours = Vec::with_capacity(25);
        let mut noon = None;
        while local_time(t).date() == date {
            let Some(h) = at(t) else {
                break 'days;
            };
            let local = local_time(t);
            if local.hour() == 12 {
                noon = Some(t - i64::from(local.minute()) * 60 - i64::from(local.second()));
            }
            hours.push(h);
            t += HOUR;
        }
        let Some(noon) = noon else {
            break;
        };
        let icon = |light| {
            hours
                .iter()
                .filter(|h| h.light == light)
                .map(|h| h.icon)
                .max()
                .map(|index| SKY[index])
        };
        let complete = hours.iter().all(|h| h.aqi.is_some());
        let indices = hours.iter().filter_map(|h| h.aqi);
        daily.push(json!({
            "at_s": noon, "day": icon(1), "night": icon(0),
            "low": hours.iter().map(|h| h.temp).min()?, "high": hours.iter().map(|h| h.temp).max()?,
            "aqi_min": if complete {indices.clone().min()} else {None},
            "aqi_max": if complete {indices.max()} else {None},
        }));
        date = date.next_day()?;
    }
    if daily.is_empty() {
        return None;
    }
    Some(json!({"issued_s":issued,"status":"ready","hourly":hourly,"daily":daily,"uv":uv}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_round_away_from_zero() {
        for (v, expected) in [(2.5, 3), (-0.5, -1), (-3.5, -4), (98.5, 99), (1.4, 1)] {
            assert_eq!(number(&json!(v), -100., 100.), Some(expected));
        }
        assert_eq!(number(&json!(100.5), -100., 100.), None);
    }
}
