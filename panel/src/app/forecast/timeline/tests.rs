use super::*;
use crate::{app::App, weather_provider::Config};
use serde_json::json;

const START: i64 = 1_797_411_600; // 12:00 Moscow
const MIDNIGHT: i64 = START - 12 * HOUR;

fn moscow() -> Selection {
    Selection::from_key("Europe/Moscow")
}

fn pirate() -> Value {
    let hours: Vec<_> = (0..48)
        .map(|i| {
            json!({
                "time":START+i*HOUR, "temperature":-3.6, "icon":"partly-cloudy-night", "uvIndex":i,
            })
        })
        .collect();
    let days: Vec<_> = (0..8).map(|i|json!({
        "time":MIDNIGHT+i*24*HOUR, "temperatureMin":-11.1, "temperatureMax":1.8, "icon":"snow"
    })).collect();
    json!({"hourly":{"data":hours},"daily":{"data":days}})
}

fn visual() -> Value {
    let days: Vec<_> = (0..15)
        .map(|i| {
            let start = MIDNIGHT + i * 24 * HOUR;
            let hours: Vec<_> = (0..24)
                .map(|j| {
                    json!({
                        "datetimeEpoch":start+j*HOUR, "temp":j, "uvindex":1.6,
                        "icon":if j == 0 {"clear-night"} else {"clear-day"}
                    })
                })
                .collect();
            json!({"datetimeEpoch":start,"hours":hours,"tempmin":0,"tempmax":23,"icon":"clear-day"})
        })
        .collect();
    json!({"days":days})
}

#[test]
fn keyed_forecasts_drive_the_existing_charts_and_do_not_poll_for_missing_aqi() {
    for (kind, data, count) in [
        (Kind::PirateWeather, pirate(), 8),
        (Kind::VisualCrossing, visual(), 15),
    ] {
        let mut nav = App::co2();
        nav.screen.prefs.location = moscow();
        nav.sync_display_time(Some(START + 10));
        let config = Config {
            kind,
            api_key: "test".into(),
            ..Default::default()
        };
        assert!(nav.check_weather(&config, &data));
        nav.editors.weather.load(config);
        nav.outdoor_update(Some(Ok(&data)));
        assert!(nav.outdoor_ready() && !nav.outdoor_partial());
        let r = nav.forecast.home_report(&nav.screen).unwrap();
        assert_eq!((r.hourly.len(), r.daily.len()), (24, count));
        assert_eq!(r.hourly[23].at_s, START + 23 * HOUR);
        assert!(r.hourly.iter().all(|h| h.aqi.is_none()));
        assert_eq!(r.daily[0].at_s, START);
        if kind == Kind::VisualCrossing {
            assert_eq!(r.hourly[0].temp, 12);
            assert_eq!(r.hourly[12].temp, 0);
            assert_eq!(r.daily[1].night, Some(Sky::Moon));
            assert_eq!(r.uv, Some(2));
        } else {
            assert_eq!((r.daily[0].low, r.daily[0].high), (-11, 2));
            assert_eq!(r.daily[0].day, Some(Sky::Snow));
            assert_eq!(r.hourly[0].temp, -4);
            assert_eq!((r.uv, r.next_uv), (Some(0), Some(1)));
        }
        nav.sync_display_time(Some(START + HOUR));
        assert!(nav.retain_forecast());
        assert_eq!(
            nav.forecast.home_report(&nav.screen).unwrap().hourly[0].at_s,
            START + HOUR
        );
    }
}

#[test]
fn reject_errors_gaps_out_of_range_temperatures_and_wrong_dates() {
    let check = |data: Value| assert!(parse(Kind::PirateWeather, moscow(), START, &data).is_none());
    check(json!({"error":"bad key"}));
    let mut data = pirate();
    data["hourly"]["data"][2]["time"] = json!(START + 3 * HOUR);
    check(data);
    let mut data = pirate();
    data["daily"]["data"][1]["temperatureMin"] = json!(31);
    check(data);
    let mut data = pirate();
    data["hourly"]["data"][3]["temperature"] = json!(-999);
    check(data);
    let mut data = visual();
    data["days"][1]["datetimeEpoch"] = json!(MIDNIGHT);
    assert!(parse(Kind::VisualCrossing, moscow(), START, &data).is_none());
}

#[test]
fn met_combines_hourly_and_six_hour_steps_and_observes_dst() {
    // 2026-03-28 00:00 UTC. The following Berlin Sunday has only 23 hours.
    let start = 1_774_656_000;
    let city = Selection::named("Europe/Berlin", 2950159, "Berlin").unwrap();
    let rows: Vec<_> = (0..48)
        .chain((48..96).step_by(6))
        .map(|i| {
            let t = jiff::Timestamp::from_second(start + i * HOUR).unwrap();
            let period = if i < 48 {
                "next_1_hours"
            } else {
                "next_6_hours"
            };
            json!({"time":t.to_string(),"data":{
                "instant":{"details":{"air_temperature":if i%24 == 12 {5} else {-2}}},
                (period):{"summary":{"symbol_code":if i%24 == 12 {"rain"} else {"clearsky_night"}}}
            }})
        })
        .collect();
    let mut data = json!({"properties":{"timeseries":rows}});
    let r = parse(Kind::MetNorway, city, start, &data).unwrap();
    assert_eq!(r.daily.len(), 4);
    assert_eq!(r.daily[1].at_s - r.daily[0].at_s, 23 * HOUR);
    assert_eq!((r.daily[2].low, r.daily[2].high), (-2, 5));
    assert_eq!(r.daily[2].day, Some(Sky::Rain));
    assert_eq!(r.daily[2].night, Some(Sky::Moon));
    data["properties"]["timeseries"][3]["time"] = Value::Null;
    assert!(parse(Kind::MetNorway, city, start, &data).is_none());
}

#[test]
fn atmospheric_conditions_and_sleet_keep_their_own_icons() {
    for (name, sky) in [
        ("wind", Sky::Wind),
        ("fog", Sky::Fog),
        ("smoke", Sky::Haze),
        ("haze", Sky::Haze),
        ("sleet", Sky::Sleet),
    ] {
        assert_eq!(icon(&json!(name)), Some(sky));
    }
}
