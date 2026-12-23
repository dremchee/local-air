use super::data::{valid_place_name, Hour, Report, Sky};
use crate::{
    location::Selection,
    weather_provider::{Config, Kind},
};
use serde_json::Value;

// https://www.weatherapi.com/docs/weather_conditions.json
fn weather_api_sky(current: &Value) -> Option<Sky> {
    let day = match current["is_day"].as_u64()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    Some(match current["condition"]["code"].as_u64()? {
        1000 if day => Sky::Sun,
        1000 => Sky::Moon,
        1003 if day => Sky::PartlyCloudy,
        1003 => Sky::PartlyCloudyNight,
        1006 | 1009 => Sky::Cloud,
        1030 | 1135 | 1147 => Sky::Fog,
        1069 | 1204 | 1207 | 1249 | 1252 => Sky::Sleet,
        1066 | 1114 | 1117 | 1210 | 1213 | 1216 | 1219 | 1222 | 1225 | 1237 | 1255 | 1258
        | 1261 | 1264 | 1279 | 1282 => Sky::Snow,
        1063 | 1072 | 1087 | 1150 | 1153 | 1168 | 1171 | 1180 | 1183 | 1186 | 1189 | 1192
        | 1195 | 1198 | 1201 | 1240 | 1243 | 1246 | 1273 | 1276 => Sky::Rain,
        _ => Sky::Unknown,
    })
}

// https://openweathermap.org/weather-conditions
fn open_weather_sky(icon: &str, id: Option<u64>) -> Sky {
    // OpenWeather uses the same icon for several different conditions.
    match id {
        Some(611..=616) => return Sky::Sleet,
        Some(701 | 741) => return Sky::Fog,
        Some(711 | 721 | 731 | 751 | 761 | 762) => return Sky::Haze,
        Some(771 | 781) => return Sky::Wind,
        _ => {}
    }
    match icon {
        "01d" => Sky::Sun,
        "01n" => Sky::Moon,
        "02d" => Sky::PartlyCloudy,
        "02n" => Sky::PartlyCloudyNight,
        "03d" | "03n" | "04d" | "04n" => Sky::Cloud,
        "50d" | "50n" => Sky::Fog,
        "09d" | "09n" | "10d" | "10n" | "11d" | "11n" => Sky::Rain,
        "13d" | "13n" => Sky::Snow,
        _ => Sky::Unknown,
    }
}

pub(super) fn met_sky(code: &str) -> Sky {
    let (kind, period) = code.split_once('_').unwrap_or((code, ""));
    let night = matches!(period, "night" | "polartwilight");
    match kind {
        "clearsky" if night => Sky::Moon,
        "clearsky" => Sky::Sun,
        "fair" | "partlycloudy" if night => Sky::PartlyCloudyNight,
        "fair" | "partlycloudy" => Sky::PartlyCloudy,
        "cloudy" => Sky::Cloud,
        "fog" => Sky::Fog,
        _ if kind.contains("sleet") => Sky::Sleet,
        _ if kind.contains("snow") => Sky::Snow,
        _ if kind.contains("rain") => Sky::Rain,
        _ => Sky::Unknown,
    }
}

fn met_hour(now: i64, data: &Value) -> Option<(f64, Sky)> {
    let t = time::OffsetDateTime::from_unix_timestamp(now).ok()?;
    let stamp = format!(
        "{:04}-{:02}-{:02}T{:02}:00:00Z",
        t.year(),
        t.month() as u8,
        t.day(),
        t.hour()
    );
    let series = data["properties"]["timeseries"].as_array()?;
    let hour = &series.iter().find(|row| row["time"] == stamp)?["data"];
    let temp = hour["instant"]["details"]["air_temperature"].as_f64()?;
    let symbol = hour["next_1_hours"]["summary"]["symbol_code"].as_str()?;
    Some((temp, met_sky(symbol)))
}

fn wttr_number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

fn wttr_sky(c: &Value) -> Sky {
    // The WWO condition code is shared between day and night. Only inspect
    // the icon name supplied in JSON, never request the icon itself.
    let icon = c["weatherIconUrl"][0]["value"].as_str().unwrap_or_default();
    let night = icon.contains("night") || icon.contains("moon");
    match wttr_number(&c["weatherCode"])
        .filter(|n| n.fract() == 0.)
        .map(|n| n as u16)
    {
        Some(113) if night => Sky::Moon,
        Some(113) => Sky::Sun,
        Some(116) if night => Sky::PartlyCloudyNight,
        Some(116) => Sky::PartlyCloudy,
        Some(119 | 122) => Sky::Cloud,
        Some(143 | 248 | 260) => Sky::Fog,
        Some(182 | 317 | 320 | 362 | 365) => Sky::Sleet,
        Some(
            179 | 227 | 230 | 323 | 326 | 329 | 332 | 335 | 338 | 350 | 368 | 371 | 374 | 377 | 392
            | 395,
        ) => Sky::Snow,
        Some(
            176 | 185 | 200 | 263 | 266 | 281 | 284 | 293 | 296 | 299 | 302 | 305 | 308 | 311 | 314
            | 353 | 356 | 359 | 386 | 389,
        ) => Sky::Rain,
        _ => Sky::Unknown,
    }
}

pub(super) fn current(
    config: &Config,
    city: Selection,
    selected_name: Option<&str>,
    now: i64,
    data: &Value,
) -> Option<Report> {
    let label = (!config.label.is_empty()).then_some(config.label.as_str());
    let (name, temp, sky, uv) = match config.kind {
        Kind::MetNorway => {
            let (temp, sky) = met_hour(now, data)?;
            (label, temp, sky, None)
        }
        Kind::Wttr => {
            let c = &data["current_condition"][0];
            let nearest = data["nearest_area"][0]["areaName"][0]["value"]
                .as_str()
                .filter(|s| valid_place_name(s));
            let entered = config
                .query
                .split(',')
                .next()
                .filter(|s| valid_place_name(s));
            let uv = wttr_number(&c["uvIndex"])
                .filter(|n| (0.0..=30.0).contains(n))
                .map(|n| n.round() as u8);
            (
                label.or(nearest).or(entered),
                wttr_number(&c["temp_C"])?,
                wttr_sky(c),
                uv,
            )
        }
        Kind::WeatherApi if data.get("error").is_none() => {
            let c = &data["current"];
            let uv = match &c["uv"] {
                Value::Null => None,
                v => {
                    let n = v.as_f64()?;
                    if !(0.0..=30.0).contains(&n) {
                        return None;
                    }
                    Some(n.round() as u8)
                }
            };
            (
                // An unusual provider name hides the label, not the report.
                selected_name.or_else(|| {
                    data["location"]["name"]
                        .as_str()
                        .filter(|s| valid_place_name(s))
                }),
                c["temp_c"].as_f64()?,
                weather_api_sky(c)?,
                uv,
            )
        }
        Kind::OpenWeather if data["cod"] == 200 || data["cod"] == "200" => (
            selected_name.or_else(|| data["name"].as_str().filter(|s| valid_place_name(s))),
            data["main"]["temp"].as_f64()?,
            open_weather_sky(
                data["weather"][0]["icon"].as_str()?,
                data["weather"][0]["id"].as_u64(),
            ),
            None,
        ),
        _ => return None,
    };
    if (selected_name.is_none() && name.is_some_and(|s| !valid_place_name(s)))
        || !(-100.0..=70.0).contains(&temp)
    {
        return None;
    }
    Some(Report {
        city,
        place_name: selected_name.or(name).map(str::to_owned),
        issued_s: now,
        clock_s: now,
        hourly: vec![Hour {
            at_s: now,
            temp: temp.round() as i16,
            sky,
            // Provider air quality categories are not US AQI measurements.
            aqi: None,
        }],
        daily: vec![],
        uv,
        next_uv: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_codes_disambiguate_shared_icons() {
        assert_eq!(open_weather_sky("50d", Some(741)), Sky::Fog);
        assert_eq!(open_weather_sky("50d", Some(721)), Sky::Haze);
        assert_eq!(open_weather_sky("50n", Some(771)), Sky::Wind);
        assert_eq!(open_weather_sky("13n", Some(615)), Sky::Sleet);
        assert_eq!(open_weather_sky("13n", None), Sky::Snow);
        assert_eq!(met_sky("lightsleetshowers_night"), Sky::Sleet);
        assert_eq!(met_sky("fog"), Sky::Fog);
        assert_eq!(wttr_sky(&json!({"weatherCode": "320"})), Sky::Sleet);
        assert_eq!(
            weather_api_sky(&json!({"is_day":1,"condition":{"code":1135}})),
            Some(Sky::Fog)
        );
    }

    fn parse(kind: Kind, data: &Value) -> Option<Report> {
        current(
            &Config {
                kind,
                ..Config::default()
            },
            Selection::default(),
            None,
            1_800_000_000,
            data,
        )
    }

    #[test]
    fn weather_api_uses_location_and_ignores_epa_category() {
        let mut data = json!({"location":{"name":"Рязань"}, "current":{
            "temp_c":-3.6, "uv":1.5, "condition":{"code":1003}, "is_day":0,
            "air_quality":{"us-epa-index":3}
        }});
        let report = parse(Kind::WeatherApi, &data).unwrap();
        assert_eq!(report.place_name.as_deref(), Some("Рязань"));
        assert_eq!(report.uv, Some(2));
        assert_eq!(report.hourly[0].aqi, None);
        assert_eq!(report.hourly[0].temp, -4);
        assert_eq!(report.hourly[0].sky, Sky::PartlyCloudyNight);
        data["current"]["is_day"] = json!(1);
        assert_eq!(
            parse(Kind::WeatherApi, &data).unwrap().hourly[0].sky,
            Sky::PartlyCloudy
        );
        data["location"]["name"] = json!("Halle (Saale)");
        let report = parse(Kind::WeatherApi, &data).unwrap();
        assert_eq!(report.place_name, None);
        data["location"] = Value::Null;
        assert!(parse(Kind::WeatherApi, &data).unwrap().place_name.is_none());
        data["current"]["uv"] = json!(-1);
        assert!(parse(Kind::WeatherApi, &data).is_none());
    }

    #[test]
    fn open_weather_uses_primary_icon_and_checks_status() {
        let mut data = json!({"cod":200, "name":"Ryazan", "main":{"temp":5.3, "aqi":2},
            "weather":[{"icon":"01n"},{"icon":"10d"}]});
        let report = parse(Kind::OpenWeather, &data).unwrap();
        assert_eq!(report.place_name.as_deref(), Some("Ryazan"));
        assert_eq!(report.hourly[0].sky, Sky::Moon);
        assert_eq!(report.hourly[0].aqi, None);
        assert_eq!(report.uv, None);
        assert!(report.daily.is_empty());
        data["weather"][0]["icon"] = json!("01d");
        assert_eq!(
            parse(Kind::OpenWeather, &data).unwrap().hourly[0].sky,
            Sky::Sun
        );
        data["name"] = json!("Halle (Saale)");
        assert_eq!(parse(Kind::OpenWeather, &data).unwrap().place_name, None);
        data["cod"] = json!(401);
        assert!(parse(Kind::OpenWeather, &data).is_none());
        data["cod"] = json!(200);
        data["main"]["temp"] = json!(278.45);
        assert!(parse(Kind::OpenWeather, &data).is_none());
    }

    #[test]
    fn compact_requires_exact_utc_hour_without_guessing_a_city() {
        let data = json!({"properties":{"timeseries":[
            {"time":"2026-12-16T08:00:00Z","data":{}},
            {"time":"2026-12-16T09:00:00Z","data":{
                "instant":{"details":{"air_temperature":-7.6}},
                "next_1_hours":{"summary":{"symbol_code":"partlycloudy_night"}}
            }}
        ]}});
        let mut c = Config {
            kind: Kind::MetNorway,
            ..Config::default()
        };
        let now = 1_797_411_600 + 3599;
        let city = Selection::from_key("Europe/Moscow");
        let r = current(&c, city, None, now, &data).unwrap();
        assert_eq!(r.place_name, None);
        assert_eq!(r.hourly[0].temp, -8);
        assert_eq!(r.hourly[0].sky, Sky::PartlyCloudyNight);
        assert!(current(&c, city, None, now + 1, &data).is_none());
        c.label = "Рязань".into();
        assert_eq!(
            current(&c, city, None, now, &data).unwrap().place_name,
            Some("Рязань".into())
        );
        assert_eq!(met_sky("clearsky_day"), Sky::Sun);
        assert_eq!(met_sky("heavysnowshowersandthunder_day"), Sky::Snow);
    }

    #[test]
    fn wttr_j2_uses_nearest_area_unless_overridden() {
        let mut data = json!({"nearest_area":[{"areaName":[{"value":"Канищево"}]}],
            "current_condition":[{"temp_C":"-8","uvIndex":"0","weatherCode":"116",
            "weatherIconUrl":[{"value":"wsymbol_0002_sunny_intervals.png"}]}]});
        let r = parse(Kind::Wttr, &data).unwrap();
        assert_eq!(r.place_name.as_deref(), Some("Канищево"));
        assert_eq!(r.hourly[0].sky, Sky::PartlyCloudy);
        assert_eq!(r.hourly[0].temp, -8);
        assert_eq!(r.uv, Some(0));
        let mut c = Config {
            kind: Kind::Wttr,
            ..Config::default()
        };
        c.label = "Рязань".into();
        data["current_condition"][0]["weatherIconUrl"][0]["value"] =
            json!("wsymbol_0008_clear_sky_night.png");
        let r = current(&c, Selection::default(), None, 1_800_000_000, &data).unwrap();
        assert_eq!(r.place_name.as_deref(), Some("Рязань"));
        assert_eq!(r.hourly[0].sky, Sky::PartlyCloudyNight);
        data["nearest_area"] = Value::Null;
        c.label.clear();
        c.query = "Рязань,RU".into();
        let r = current(&c, Selection::default(), None, 1_800_000_000, &data).unwrap();
        assert_eq!(r.place_name.as_deref(), Some("Рязань"));
        c.query = "54.62696,39.70415".into();
        let r = current(&c, Selection::default(), None, 1_800_000_000, &data).unwrap();
        assert!(r.place_name.is_none());
        data["current_condition"][0]["temp_C"] = json!("NaN");
        assert!(parse(Kind::Wttr, &data).is_none());
    }
}
