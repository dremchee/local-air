use super::*;
use crate::provider::{places, Source};
use crate::relay::{route, Relay, Route};
use forecast_model::{summarize, Grid, AIR, HOUR, WEATHER};
use serde_json::{json, Value};

fn parse(s: &str) -> Result<(Place, Option<SocketAddrV4>)> {
    args(&s.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
}

#[test]
fn addresses() {
    assert_eq!(
        wlan("wlan0:\n inet 192.168.5.115/24 brd 192.168.5.255\n inet6 ::1/128")
            .unwrap()
            .octets(),
        [192, 168, 5, 115]
    );
    for line in [
        "",
        "inet 10.0.0.1/8\ninet 10.0.0.2/8",
        "inet 127.0.0.1/8",
        "inet 8.8.8.8/32",
    ] {
        assert!(wlan(line).is_err());
    }
    for host in [
        "8.8.8.8:80",
        "0.0.0.0:8080",
        "10.0.0.1:0",
        "localhost:5",
        "172.32.1.1:99",
    ] {
        assert!(parse(&format!("--city Europe/Moscow --serve {host}")).is_err());
    }
    assert!(parse("--city Europe/Moscow --coordinates 54.62696 39.70415 --name Рязань --serve 127.0.0.1:18088").is_ok());
}

#[test]
fn catalogue_tracks_panel() {
    let lcd = include_str!("../../../panel/src/app/settings/datetime/mod.rs");
    let keys: Vec<_> = lcd
        .split_once("zones! {")
        .unwrap()
        .1
        .split_once('}')
        .unwrap()
        .0
        .split('"')
        .skip(1)
        .step_by(2)
        .collect();
    assert_eq!(keys, ZONES.lines().collect::<Vec<_>>());
    for key in keys {
        assert!(Place::new(key, 0., 0., None).is_ok(), "{key}");
    }
}

#[test]
fn custom_places() {
    for name in [
        "A",
        "Санкт‑Петербург",
        "St. John's 2",
        "L’Haÿ-les-Roses",
        &"A".repeat(48),
    ] {
        let p = Place::catalogue("Europe/Moscow", Some((55., 49.)), Some(name.into())).unwrap();
        assert_eq!((p.name.as_deref(), p.lat, p.lon), (Some(name), 55., 49.));
    }
    for name in [
        "",
        " Paris",
        "Paris ",
        "A\nB",
        "A\tB",
        "A\u{a0}B",
        "A２",
        "A💙",
        "A_B",
        "A/B",
        "2.-",
        "A\u{0301}",
        &"A".repeat(49),
    ] {
        assert!(
            Place::catalogue("Europe/Moscow", Some((0., 0.)), Some(name.into())).is_err(),
            "{name}"
        );
    }
    let p = Place::catalogue(
        "Europe/Moscow",
        Some((54.62696, 39.70415)),
        Some("Рязань".into()),
    )
    .unwrap();
    assert_eq!(p.key, "Europe/Moscow");
    assert_eq!(Source::Fixture.forecast(&p, None)["place_name"], "Рязань");
}

#[test]
fn reject_ambiguous_or_invalid_cities() {
    for options in [
        "Europe/London",
        "Europe/London --coordinates 1",
        "Europe/London --coordinates 91 0",
        "Europe/London --coordinates 1 -181",
        "Europe/London --coordinates nan 0",
        "Europe/London --coordinates 0 inf",
        "Europe/London --coordinates 0 0 --city Europe/Amsterdam",
        "Europe/London --coordinates 0 0 --coordinates 1 1",
        "Europe/Moscow --coordinates 1 1",
        "Europe/Paris --coordinates 1 1",
        "Asia/Kathmandu --coordinates 1 1",
        "../UTC --coordinates 1 1",
        "Europe/Moscow --name Kazan",
        "Europe/Moscow --coordinates 0 0 --name A --name B",
        "Рязань",
        "Рязань --name Kazan",
    ] {
        assert!(parse(&format!("--city {options}")).is_err(), "{options}");
    }
}

fn epoch(s: &str) -> i64 {
    format!("2026-{s}:00Z")
        .parse::<Timestamp>()
        .unwrap()
        .as_second()
}

#[test]
fn local_days_including_dst_and_fractional_offsets() {
    for (key, issued, first, noon, hours) in [
        (
            "Australia/Adelaide",
            "10-04T00:00",
            "10-03T15:00",
            "10-04T01:30",
            23,
        ),
        (
            "Australia/Adelaide",
            "04-05T00:00",
            "04-04T14:00",
            "04-05T02:30",
            25,
        ),
        (
            "America/New_York",
            "03-08T06:00",
            "03-08T05:00",
            "03-08T16:00",
            23,
        ),
        (
            "America/New_York",
            "11-01T06:00",
            "11-01T04:00",
            "11-01T17:00",
            25,
        ),
        (
            "Asia/Katmandu",
            "12-15T18:20",
            "12-15T19:00",
            "12-16T06:15",
            24,
        ),
        (
            "Europe/Moscow",
            "12-16T00:00",
            "12-15T21:00",
            "12-16T09:00",
            24,
        ),
    ] {
        let place = Place::new(key, 0., 0., None).unwrap();
        let t = epoch(issued);
        let mut air = smoke::grid(&place, true, t);
        let i = ((epoch(first) - air["hourly"]["time"][0].as_i64().unwrap()) / HOUR) as usize;
        let aqi = &mut air["hourly"]["us_aqi"];
        aqi[i - 1] = Value::Null;
        aqi[i + hours] = Value::Null;
        aqi[i] = json!(10);
        aqi[i + hours - 1] = json!(100);
        let report = summarize(
            t,
            Grid::read(smoke::grid(&place, false, t), WEATHER).unwrap(),
            Grid::read(air, AIR),
            |t| place.local(t),
        )
        .unwrap();
        assert_eq!(report["hourly"].as_array().unwrap().len(), 24);
        assert_eq!(report["daily"].as_array().unwrap().len(), 15);
        let day = &report["daily"][0];
        assert_eq!(day["at_s"], epoch(noon), "{key}");
        assert_eq!(day["aqi_min"], 10);
        assert_eq!(day["aqi_max"], 100);
        assert!(report["daily"][1]["aqi_min"].is_null());
    }
}

#[test]
fn darkness_and_missing_air_preserve_temperature() {
    let p = Place::new("America/Godthab", 0., 0., None).unwrap();
    let t = epoch("12-16T00:00");
    let grid = Grid::read(smoke::grid(&p, false, t), WEATHER).unwrap();
    let r = summarize(t, grid, None, |t| p.local(t)).unwrap();
    assert_eq!(r["daily"][0]["high"], -3);
    assert!(r["daily"][0]["day"].is_null());
    assert_eq!(r["daily"][0]["night"], "moon");
    assert!(r["hourly"][0]["aqi"].is_null());
}

#[test]
fn bad_grid_and_incomplete_horizon() {
    let p = Place::catalogue("Europe/Moscow", None, None).unwrap();
    let t = epoch("12-16T00:00");
    let data = smoke::grid(&p, false, t);
    for (path, v) in [
        ("/hourly_units/temperature_2m", json!("K")),
        ("/utc_offset_seconds", json!(1)),
        ("/hourly/time/2", json!(0)),
        ("/hourly/uv_index", json!([])),
    ] {
        let mut broken = data.clone();
        *broken.pointer_mut(path).unwrap() = v;
        assert!(Grid::read(broken, WEATHER).is_none());
    }
    let mut short = data;
    for items in short["hourly"].as_object_mut().unwrap().values_mut() {
        items.as_array_mut().unwrap().truncate(47);
    }
    assert!(summarize(t, Grid::read(short, WEATHER).unwrap(), None, |s| p.local(s)).is_none());
}

#[test]
fn geocoding_filters_unsafe_or_malformed_records() {
    let city = smoke::geocode("/get?id=2988507").unwrap();
    let mut rows = vec![city.clone()];
    for (k, v) in [
        ("name", json!("A\u{202e}B")),
        ("latitude", json!(false)),
        ("longitude", json!(181)),
        ("id", json!(true)),
        ("country_code", json!("Rus")),
    ] {
        let mut bad = city.clone();
        bad[k] = v;
        rows.push(bad);
    }
    for zone in [
        "Etc/UTC",
        "UTC",
        "posix/Europe/Paris",
        "right/Europe/Paris",
        "Europe/../Europe/Paris",
        "Europe//Paris",
        "Europe/paris",
        "Europe/Unknown",
        " Europe/Paris",
        "Europe/Paris\0",
    ] {
        let mut bad = city.clone();
        bad["timezone"] = json!(zone);
        rows.push(bad);
    }
    for chunk in rows[1..].chunks(10) {
        assert_eq!(
            places(&json!({"results":chunk})).unwrap()["places"],
            json!([])
        );
    }
    let valid = places(&json!({"results":vec![city;12]})).unwrap();
    assert_eq!(valid["places"].as_array().unwrap().len(), 10);
    assert_eq!(valid["places"][0]["zone"], "Europe/Paris");
    assert!(places(&json!({"results":null})).is_err());
}

#[test]
fn strict_request_routes() {
    for path in [
        "forecast?id=0",
        "forecast?id=4294967296",
        "forecast?id=1&id=2",
        "forecast?id=-2",
        "places?language=ru&name=%FF",
        "places?language=xx&name=A",
        "places?language=en&name=A%00B",
        &format!("places?language=en&name={}", "a".repeat(49)),
    ] {
        assert!(route(&format!("/v1/{path}")).is_none());
    }
    for lang in ["ru", "en", "de", "fr", "es", "pt", "it", "zh"] {
        assert_eq!(
            route(&format!("/v1/places?language={lang}&name=%D0%A0%D1%8F")),
            Some(Route::Search("Ря".into(), lang.into()))
        );
    }
}

#[test]
fn independent_catalogue_id_and_default_entries() {
    let relay = Relay::new(
        Place::catalogue("Europe/Moscow", None, None).unwrap(),
        Source::Fixture,
    );
    let report = |id, point| -> Result<Value> {
        Ok(serde_json::from_slice(
            &relay.response(Route::Forecast(id), point)?,
        )?)
    };
    let base = report(None, None).unwrap();
    assert_eq!(base["city"], "Europe/Moscow");
    assert_eq!(
        report(None, Some("America/New_York,40.71,-74.01")).unwrap()["city"],
        "America/New_York"
    );
    let paris = report(Some(2988507), None).unwrap();
    assert_eq!(paris["place_id"], 2988507);
    assert_eq!(paris["source"], "open_meteo_geo_v1");
    assert_eq!(paris["city"], "Europe/Paris");
    assert!(report(Some(1), None).is_err());
    for point in [
        "X,10,20",
        "Europe/Moscow,nan,0",
        "Europe/Moscow,0,181",
        "Europe/Paris,48.86,2.35",
        "invalid",
    ] {
        assert!(report(None, Some(point)).is_err());
    }
    assert_eq!(report(None, None).unwrap()["city"], base["city"]);
}

#[test]
fn distinguish_unavailable_service_and_malformed_json() {
    let p = Place::catalogue("Europe/Moscow", None, None).unwrap();
    let down = Source::Mock(|_| Err(std::io::Error::from(std::io::ErrorKind::TimedOut).into()));
    assert_eq!(down.forecast(&p, None)["status"], "offline");
    let bad = Source::Mock(|_| Ok(json!({})));
    assert_eq!(bad.forecast(&p, None)["status"], "error");
    let partial = Source::Mock(|url| {
        ensure!(url.starts_with("https://api.open-meteo.com/v1/forecast?"));
        let place = Place::catalogue("Europe/Moscow", None, None)?;
        Ok(smoke::grid(&place, false, provider::now()))
    });
    let report = partial.forecast(&p, None);
    assert_eq!(report["status"], "ready");
    assert!(report["hourly"][0]["aqi"].is_null());
}

#[test]
fn geocode_request_and_mismatched_id() {
    let provider = Source::Mock(|url| {
        let paris = smoke::geocode("/get?id=2988507")?;
        if url.ends_with("/get?id=123") {
            return Ok(paris);
        }
        assert!(url.ends_with("/search?name=%D0%A0%D1%8F&language=ru&count=10"));
        Ok(json!({"results":[paris]}))
    });
    assert!(provider.by_id(123).is_err());
    assert_eq!(
        provider.search("Ря", "ru").unwrap()["places"][0]["country"],
        "FR"
    );
}
