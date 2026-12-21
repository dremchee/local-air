use super::*;
use crate::app::forecast::data::State;

const NOON: i64 = 1_797_411_600;

fn grid(start: i64, count: usize, air: bool) -> Value {
    let mut units = json!({"time":"unixtime"});
    let mut rows = json!({"time":(0..count).map(|i|start + i as i64 * HOUR).collect::<Vec<_>>()});
    for &(key, unit) in if air { AIR } else { WEATHER } {
        units[key] = unit.into();
        rows[key] = match key {
            "temperature_2m" => json!(vec![-2.5; count]),
            "is_day" => json!(vec![1; count]),
            "weather_code" => json!(vec![0; count]),
            "uv_index" => json!(vec![2.5; count]),
            _ => json!(vec![41; count]),
        };
    }
    json!({"utc_offset_seconds":0, "hourly_units":units,"hourly":rows})
}

#[test]
fn direct_uses_only_coordinates_and_joins_aqi_by_time() {
    let city = Selection::named("Europe/Moscow", 500096, "Рязань")
        .unwrap()
        .with_coordinates(54.63, 39.71)
        .unwrap();
    let mut calls = 0;
    let data = load(city, NOON, |url| {
        calls += 1;
        assert!(url.contains("latitude=54.63&longitude=39.71&timezone=GMT&timeformat=unixtime"));
        assert!(!url.contains("500096") && !url.contains("Рязань"));
        if calls == 1 {
            assert!(url.starts_with("https://api.open-meteo.com/v1/forecast?"));
            let mut g = grid(NOON - 24 * HOUR, 408, false);
            g["hourly"]["weather_code"][27] = json!(75);
            g["hourly"]["weather_code"][28] = json!(61);
            g["hourly"]["temperature_2m"][25] = json!(4.9);
            g["hourly"]["uv_index"][25] = json!(0);
            Ok(g)
        } else {
            assert!(url.starts_with("https://air-quality-api.open-meteo.com/v1/air-quality?"));
            let mut a = grid(NOON - 12 * HOUR, 192, true);
            a["hourly"]["us_aqi"][12] = json!(150);
            a["hourly"]["us_aqi"][25] = Value::Null;
            Ok(a)
        }
    })
    .unwrap();
    assert_eq!(calls, 2);
    let State::Ready(report) = State::from_feed(city, Some(NOON), Some(Ok(&data))) else {
        panic!()
    };
    assert_eq!(report.hourly.len(), 24);
    assert_eq!(report.daily.len(), 15);
    assert_eq!(report.hourly[0].aqi, Some(150));
    // Halves round away from zero, as in the OEM Qt formatting.
    assert_eq!(report.uv, Some(3));
    assert_eq!(report.next_uv, Some(0));
    assert_eq!((report.daily[0].low, report.daily[0].high), (-3, 5));
    assert_eq!(data["daily"][0]["day"], "snow");
    assert!(data["daily"][0]["night"].is_null());
    assert_eq!(report.daily[0].aqi_max, Some(150));
    assert_eq!(report.daily[1].aqi_min, None);
    assert_eq!(report.daily[1].aqi_max, None);
    assert!(matches!(
        State::from_feed(
            Selection::from_key("Europe/Moscow"),
            Some(NOON),
            Some(Ok(&data))
        ),
        State::Error
    ));
}

#[test]
fn local_days_use_all_hours_across_folds_gaps_and_half_hour_midnight() {
    for (zone, issued, first, hours, noon) in [
        ("America/New_York", 1_772_953_200, -2, 23, 9),
        ("America/New_York", 1_793_512_800, -2, 25, 11),
        ("Asia/Kathmandu", 1_797_445_500, 1, 24, 12),
    ] {
        let city = Selection::named(zone, 1, "City")
            .unwrap()
            .with_coordinates(0., 0.)
            .unwrap();
        let base = issued / HOUR * HOUR;
        let mut weather = grid(base - 30 * HOUR, 100, false);
        for (offset, value) in [
            (first - 1, -90),
            (first, -12),
            (first + hours - 1, 33),
            (first + hours, 65),
        ] {
            weather["hourly"]["temperature_2m"][(30 + offset) as usize] = json!(value);
        }
        let report = summarize(city, issued, Grid::read(weather, WEATHER).unwrap(), None).unwrap();
        let State::Ready(state) = State::from_feed(city, Some(issued), Some(Ok(&report))) else {
            panic!("{zone}")
        };
        assert_eq!(state.daily[0].low, -12);
        assert_eq!(state.daily[0].high, 33);
        assert_eq!(
            state.daily[0].at_s,
            base + noon * HOUR + if zone == "Asia/Kathmandu" { 900 } else { 0 }
        );
    }
}

#[test]
fn optional_air_missing_or_malformed_and_bad_weather() {
    let city = Selection::from_key("Europe/Moscow");
    for air in [Err(()), Ok(json!({}))] {
        let report = load(city, NOON, |url| {
            if url.contains("air-quality") {
                air.clone()
            } else {
                Ok(grid(NOON - 24 * HOUR, 408, false))
            }
        })
        .unwrap();
        assert!(report["hourly"][0]["aqi"].is_null());
        assert!(report["daily"][0]["aqi_max"].is_null());
        assert!(matches!(
            State::from_feed(city, Some(NOON), Some(Ok(&report))),
            State::Ready(_)
        ));
    }
    for (path, value) in [
        ("/hourly_units/temperature_2m", json!("°F")),
        ("/utc_offset_seconds", json!(3600)),
        ("/hourly/time/0", json!(i64::MAX)),
        ("/hourly/time/1", json!(NOON)),
        ("/hourly/temperature_2m/24", Value::Null),
        ("/hourly/is_day/24", json!(2)),
        ("/hourly/weather_code/24", json!(100)),
        ("/hourly/uv_index", json!([])),
    ] {
        let mut g = grid(NOON - 24 * HOUR, 408, false);
        *g.pointer_mut(path).unwrap() = value;
        assert!(load(city, NOON, |_| Ok(g.clone())).is_err(), "{path}");
    }
    assert!(load(Selection::default(), NOON, |_| panic!(
        "no network without coordinates"
    ))
    .is_err());
}
