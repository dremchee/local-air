use super::*;
use crate::input::geometry::point;
use crate::{locale::Locale, touch::Pointer, Preview};
use air_sensors::state::StationState;
use serde_json::json;
use std::time::Duration;

pub(crate) fn state() -> Value {
    let mut s = data::tests::snapshot();
    s["version"] = json!(1);
    s["sensors"] = json!({"pm25":{"status":"collecting","value":255}});
    s
}
fn touch(n: &mut App, x: f32, y: f32) {
    let pt = point(x, y);
    n.input(Pointer::Down(pt));
    assert!(n.input(Pointer::Up(pt)));
}

#[test]
fn forecast_scroll_and_legend_return_preserve_summary_and_indoor_selection() {
    let mut n = App::co2();
    let prefs = n.screen.prefs;
    n.forecast_update(&StationState::decode(&state()).unwrap());
    for view in [View::Weather, View::Aqi] {
        n.navigation.page = Page::Summary;
        n.navigation.remember(Page::Summary, 0., Page::Forecast);
        n.open_forecast(view);
        assert_eq!(n.navigation.page, Page::Forecast);
        assert_eq!(n.forecast.view, view);
        assert_eq!(n.navigation.scroll, 0.);
        assert!(!n.forecast.daily);
        assert_eq!(n.horizontal_limit(), 2314.);
        n.input_at(Pointer::Down(point(500., 337.)), Duration::from_millis(100));
        n.input_at(Pointer::Move(point(300., 337.)), Duration::from_millis(165));
        n.input_at(Pointer::Up(point(240., 337.)), Duration::from_millis(185));
        assert_eq!(n.navigation.scroll, 260.);
        n.tick_ui(Duration::from_millis(265));
        assert!(n.navigation.scroll > 260.);
        n.tick_ui(Duration::from_secs(2));
        let hours = n.navigation.scroll;
        touch(&mut n, 490., 660.);
        assert!(n.forecast.daily);
        assert_eq!(n.navigation.scroll, 0.);
        assert_eq!(n.horizontal_limit(), 1198.);
        for _ in 0..3 {
            n.input(Pointer::Down(point(630., 340.)));
            n.input(Pointer::Up(point(90., 340.)));
        }
        assert_eq!(n.navigation.scroll, 1198.);
        if view == View::Aqi {
            touch(&mut n, 665., 60.);
            assert_eq!(n.forecast.view, View::About);
            touch(&mut n, 60., 60.);
            assert_eq!(n.forecast.view, View::Aqi);
            assert!(n.forecast.daily);
            assert_eq!(n.navigation.scroll, 1198.);
        }
        touch(&mut n, 180., 660.);
        assert_eq!(n.navigation.scroll, hours);
        touch(&mut n, 490., 660.);
        assert_eq!(n.navigation.scroll, 1198.);
        touch(&mut n, 60., 60.);
        assert_eq!(n.navigation.page, Page::Summary);
    }
    assert_eq!(n.screen.prefs, prefs);
    assert_eq!(n.navigation.selected, 2);
}

#[test]
fn short_forecast_clamps_daily_position_even_under_legend_or_other_segment() {
    for behind_legend in [false, true] {
        let mut n = App::co2();
        let mut f = live();
        n.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
        n.sync_display_time(f["issued_s"].as_i64());
        n.outdoor_update(Some(Ok(&f)));
        n.open_forecast(View::Aqi);
        n.navigation.scroll = 500.;
        touch(&mut n, 490., 660.);
        n.navigation.scroll = 1198.;
        if behind_legend {
            touch(&mut n, 665., 60.);
        } else {
            touch(&mut n, 180., 660.);
        }
        f["daily"].as_array_mut().unwrap().truncate(7);
        n.outdoor_update(Some(Ok(&f)));
        assert!(n.outdoor_ready());
        if behind_legend {
            touch(&mut n, 60., 60.);
        } else {
            touch(&mut n, 490., 660.);
        }
        assert_eq!(n.forecast.view, View::Aqi);
        assert_eq!(n.navigation.scroll, 206.);
        touch(&mut n, 180., 660.);
        assert_eq!(n.navigation.scroll, 500.);
        n.outdoor_update(Some(Err(())));
        n.outdoor_update(Some(Ok(&f)));
        assert_eq!(n.navigation.scroll, 0.);
        touch(&mut n, 490., 660.);
        assert_eq!(n.navigation.scroll, 0.);
    }
}

#[test]
fn losing_the_chart_during_a_drag_does_not_turn_it_into_back() {
    let mut n = App::co2();
    n.forecast_update(&StationState::decode(&state()).unwrap());
    n.open_forecast(View::Weather);
    n.input(Pointer::Down(point(150., 330.)));
    n.set_forecast(Some(State::Offline));
    assert!(!n.touching());
    n.input(Pointer::Up(point(500., 330.)));
    assert_eq!(n.navigation.page, Page::Forecast);
}

#[test]
fn a_shorter_forecast_while_in_settings_clamps_both_periods_on_return() {
    let mut n = App::co2();
    let mut f = live();
    n.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    n.sync_display_time(f["issued_s"].as_i64());
    n.outdoor_update(Some(Ok(&f)));
    n.open_forecast(View::Weather);
    n.navigation.scroll = 500.;
    touch(&mut n, 490., 660.);
    n.navigation.scroll = 1198.;
    touch(&mut n, 600., 50.);
    assert!(matches!(n.navigation.page, Page::Weather(_)));
    f["daily"].as_array_mut().unwrap().truncate(7);
    n.outdoor_update(Some(Ok(&f)));
    touch(&mut n, 60., 60.);
    assert_eq!(n.navigation.page, Page::Forecast);
    assert_eq!(n.navigation.scroll, 206.);
    touch(&mut n, 180., 660.);
    assert_eq!(n.navigation.scroll, 500.);
}

#[test]
fn losing_a_bulletin_discards_data_and_cancels_the_active_gesture() {
    let mut ui = Preview::new().unwrap();
    let mut s = state();
    ui.app.observe(&s).unwrap();
    ui.app.open_forecast(View::Aqi);
    ui.app.input(Pointer::Down(point(490., 660.)));
    s["forecast"]["status"] = json!("offline");
    ui.app.observe(&s).unwrap();
    assert_eq!(ui.app.forecast.state, Some(State::Offline));
    assert!(!ui.app.touching());
    assert_eq!(ui.app.horizontal_limit(), 0.);
    s["forecast"]["status"] = json!("ready");
    ui.app.observe(&s).unwrap();
    assert!(!ui.app.input(Pointer::Up(point(490., 660.))));
    assert!(!ui.app.forecast.daily);
    assert_eq!(ui.app.forecast.view, View::Aqi);
    s["simulated"] = json!(false);
    ui.app.observe(&s).unwrap();
    assert_eq!(ui.app.navigation.page, Page::Sensors);
    assert!(!ui.app.forecast.available());
    assert_eq!(ui.app.station.values[0].value, Some(255.));
}

#[test]
fn outdoor_pixels_do_not_depend_on_the_indoor_pm_value_or_clock_zone() {
    let mut ui = Preview::new().unwrap();
    let mut s = state();
    ui.app.observe(&s).unwrap();
    ui.app.open_forecast(View::Weather);
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut frame).unwrap();
    let before = frame.clone();
    s["sensors"]["pm25"]["value"] = json!(1);
    ui.app.observe(&s).unwrap();
    ui.app.screen.prefs.clock =
        crate::datetime::Clock::from_vendor("[datetime]\ntimezone=Europe/Amsterdam");
    ui.render(&mut frame).unwrap();
    assert_eq!(frame.iter().zip(&before).filter(|(a, b)| a != b).count(), 0);
    for locale in Locale::ALL {
        ui.app.screen.prefs.locale = locale;
        ui.app.screen.prefs.clock.h24 = false;
        ui.app.screen.prefs.units.fahrenheit = true;
        for view in [View::Aqi, View::Weather, View::About] {
            ui.app.forecast.view = view;
            ui.render(&mut frame).unwrap();
        }
    }
}

pub(crate) fn live() -> Value {
    let mut f = state()["forecast"].take();
    f["source"] = json!("open_meteo_v1");
    f["city"] = json!("Europe/Moscow");
    f.as_object_mut().unwrap().remove("clock_s");
    for day in f["daily"].as_array_mut().unwrap() {
        day["at_s"] = json!(day["at_s"].as_i64().unwrap() + 12 * 3600);
    }
    f
}

#[test]
fn only_named_place_reports_can_override_the_city_label() {
    let mut feed = live();
    let city = crate::location::Selection::from_key("Europe/Moscow");
    let t = feed["issued_s"].as_i64();
    let parse = |f: &Value| State::from_feed(city, t, Some(Ok(f)));
    feed["place_name"] = json!("Рязань");
    assert_eq!(parse(&feed), State::Error);
    feed["source"] = json!("open_meteo_place_v1");
    for bad in [
        "",
        " ",
        " Рязань",
        "Рязань\n",
        "A\u{202e}B",
        "1.5",
        "A/B",
        &"а".repeat(49),
    ] {
        feed["place_name"] = json!(bad);
        assert_eq!(parse(&feed), State::Error);
    }
    for name in [
        "Рязань",
        "Ростов-на-Дону",
        "St. John's",
        "L’Haÿ-les-Roses",
        "東京",
    ] {
        feed["place_name"] = json!(name);
        assert!(matches!(parse(&feed), State::Ready(_)));
    }
    feed.as_object_mut().unwrap().remove("place_name");
    assert_eq!(parse(&feed), State::Error);
}

#[test]
fn outdoor_feed_is_opt_in_and_tracks_selected_city_not_station_zone() {
    use crate::location::Selection;
    let mut nav = App::co2();
    nav.navigation.page = Page::Summary;
    let f = live();
    let t = f["issued_s"].as_i64().unwrap();
    nav.forecast_update(&StationState {
        simulated: Some(false),
        forecast: Some(f.clone()),
        ..Default::default()
    });
    assert!(!nav.forecast.available());
    nav.screen.prefs.location = Selection::default();
    assert!(nav.outdoor_update(Some(Ok(&f))));
    assert_eq!(nav.forecast.state, Some(State::NoCity));
    nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
    nav.sync_display_time(None);
    assert!(nav.outdoor_key().is_none());
    nav.outdoor_update(Some(Ok(&f)));
    assert_eq!(nav.forecast.state, Some(State::NoClock));
    nav.screen.prefs.clock =
        crate::datetime::Clock::from_vendor("[datetime]\ntimezone=America/New_York");
    nav.screen.prefs.clock.automatic = false;
    nav.screen.prefs.correction = 86400;
    nav.sync_display_time(Some(t));
    assert_ne!(nav.screen.unix, t);
    nav.outdoor_update(None);
    assert_eq!(nav.forecast.state, Some(State::Loading));
    assert!(nav.outdoor_update(Some(Ok(&f))));
    assert!(nav.outdoor_ready());
    nav.forecast_update(&StationState {
        simulated: Some(false),
        ..Default::default()
    });
    assert!(nav.outdoor_ready());
    nav.open_forecast(View::Aqi);
    nav.navigation.scroll = 500.;
    let prior = nav.outdoor_key();
    nav.screen.prefs.location = Selection::from_key("America/New_York");
    assert_ne!(nav.outdoor_key(), prior);
    nav.outdoor_update(Some(Ok(&f)));
    assert_eq!(nav.forecast.state, Some(State::Unsupported));
    assert_eq!(nav.navigation.scroll, 0.);
    nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
    nav.outdoor_update(Some(Err(())));
    assert_eq!(nav.forecast.state, Some(State::Offline));
    nav.sync_display_time(Some(t - 1));
    nav.outdoor_update(Some(Ok(&f)));
    assert_eq!(nav.forecast.state, Some(State::Error));
    nav.sync_display_time(Some(t + 3599));
    nav.outdoor_update(Some(Ok(&f)));
    assert!(nav.outdoor_ready());
    nav.sync_display_time(Some(t + 3600));
    nav.outdoor_update(Some(Ok(&f)));
    assert_eq!(nav.forecast.state, Some(State::Stale));
}

#[test]
fn missing_indices_are_distinct_from_zero_and_invalid_ranges_are_rejected() {
    let mut f = live();
    let t = f["issued_s"].as_i64();
    let place = crate::location::Selection::from_key("Europe/Moscow");
    let parse = |f: &Value| State::from_feed(place, t, Some(Ok(f)));
    f["hourly"][0]["aqi"] = Value::Null;
    f["hourly"][1]["aqi"] = json!(0);
    f["hourly"][0]["sky"] = json!("partly_cloudy_night");
    f["daily"][4]["aqi_min"] = Value::Null;
    f["daily"][4]["aqi_max"] = Value::Null;
    f["uv"] = Value::Null;
    let State::Ready(r) = parse(&f) else { panic!() };
    assert_eq!(
        (r.hourly[0].aqi, r.hourly[1].aqi, r.uv),
        (None, Some(0), None)
    );
    assert_eq!(r.hourly[0].sky, data::Sky::PartlyCloudyNight);
    for (field, bad) in [
        ("/daily/4/aqi_min", json!(0)),
        ("/daily/1/aqi_max", json!(501)),
        ("/hourly/0/aqi", json!(-1)),
        ("/hourly/23/temp", json!(99)),
        ("/hourly/0/at_s", json!(i64::MAX)),
        ("/daily/3/at_s", json!(i64::MIN)),
        ("/uv", json!(31)),
        ("/daily", json!([])),
        ("/source", json!("moscow_demo_v1")),
    ] {
        let mut candidate = f.clone();
        *candidate.pointer_mut(field).unwrap() = bad;
        assert_eq!(parse(&candidate), State::Error, "{field}");
    }
}

#[test]
fn date_change_in_a_fractional_zone_retires_the_same_utc_hour() {
    let mut nav = App::co2();
    nav.screen.prefs.location = crate::location::Selection::from_key("Asia/Katmandu");
    let mut f = live();
    f["city"] = json!("Asia/Katmandu");
    let t = 1797357600i64; // 2026-12-15 18:00 UTC
    f["issued_s"] = json!(t);
    for (i, h) in f["hourly"].as_array_mut().unwrap().iter_mut().enumerate() {
        h["at_s"] = json!(t + 3600 * i as i64);
    }
    f["daily"].as_array_mut().unwrap().truncate(1);
    f["daily"][0]["at_s"] = json!(t - 11 * 3600 - 45 * 60);
    nav.sync_display_time(Some(t + 899));
    let before = nav.outdoor_key();
    nav.outdoor_update(Some(Ok(&f)));
    assert!(nav.outdoor_ready());
    nav.sync_display_time(Some(t + 900));
    assert_ne!(before, nav.outdoor_key());
    nav.outdoor_update(Some(Ok(&f)));
    assert_eq!(nav.forecast.state, Some(State::Stale));
}

#[test]
fn savers_remove_outdoor_values_on_loss_of_time_or_feed() {
    use crate::{location::Selection, screen::Mode};
    let mut ui = Preview::new().unwrap();
    ui.app.screen.mode = Mode::Saver;
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    let f = live();
    let t = f["issued_s"].as_i64().unwrap();
    ui.app.sync_display_time(Some(t));
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    for kind in 0..=2 {
        ui.app.screen.prefs.saver = kind;
        ui.app.outdoor_update(None);
        ui.render(&mut pixels).unwrap();
        let original = pixels.clone();
        assert!(ui.app.outdoor_update(Some(Ok(&f))));
        ui.render(&mut pixels).unwrap();
        let changes = |start: usize, end: usize| {
            pixels[start * SIDE..end * SIDE]
                .iter()
                .zip(&original[start * SIDE..end * SIDE])
                .filter(|(a, b)| a != b)
                .count()
        };
        assert!(changes(0, 175) > 1000);
        if kind != 0 {
            assert_eq!(changes(180, SIDE), 0);
        }
        assert!(ui.app.outdoor_update(Some(Err(()))));
        ui.render(&mut pixels).unwrap();
        assert!(pixels == original);
        ui.app.outdoor_update(Some(Ok(&f)));
        ui.app.sync_display_time(None);
        ui.app.outdoor_update(Some(Ok(&f)));
        assert!(!ui.app.outdoor_ready());
        ui.app.sync_display_time(Some(t));
    }
}

#[test]
fn outdoor_forecast_uses_exact_display_keys_and_adelaide_dst() {
    use crate::{datetime::ZONES, location::Selection};
    for (index, &(key, _, _)) in ZONES.iter().enumerate() {
        let ForecastClock::Device(clock) =
            ForecastClock::for_city(Selection::from_key(key)).unwrap()
        else {
            panic!("unexpected rules for {key}")
        };
        assert_eq!(clock.zone as usize, index);
        assert!(clock.valid());
    }

    let city = Selection::from_key("Australia/Adelaide");
    let mut f = live();
    f["city"] = json!(city);
    let issued = 1_790_992_800i64; // Oct 3, 2026 02:00 UTC
    f["issued_s"] = json!(issued);
    for (i, h) in f["hourly"].as_array_mut().unwrap().iter_mut().enumerate() {
        h["at_s"] = json!(issued + 3600 * i as i64);
    }
    // Local noon moves from 02:30 UTC to 01:30 UTC overnight.
    f["daily"].as_array_mut().unwrap().truncate(2);
    f["daily"][0]["at_s"] = json!(1_790_994_600);
    f["daily"][1]["at_s"] = json!(1_791_077_400);
    let parse = |f: &Value| State::from_feed(city, Some(issued), Some(Ok(f)));
    assert!(matches!(parse(&f), State::Ready(_)));
    for key in ["Australia/Darwin", "Australia/Unknown"] {
        f["city"] = json!(key);
        assert_eq!(parse(&f), State::Unsupported);
    }
    f["city"] = json!(city);
    f["daily"][1]["at_s"] = json!(1_791_081_000);
    assert_eq!(parse(&f), State::Error);
}

#[test]
fn daily_chart_handles_a_missing_day_or_night_but_rejects_broken_payloads() {
    use crate::location::Selection;
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.app.navigation.page = Page::Forecast;
    ui.app.forecast.view = View::Weather;
    ui.app.forecast.daily = true;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut f = live();
    ui.app.sync_display_time(f["issued_s"].as_i64());
    for absent in ["day", "night"] {
        f = live();
        f["daily"][0][absent] = Value::Null;
        ui.app.outdoor_update(Some(Ok(&f)));
        assert!(ui.app.outdoor_ready());
        ui.render(&mut frame).unwrap();
    }
    f["daily"][0]["day"] = Value::Null;
    ui.app.outdoor_update(Some(Ok(&f)));
    assert_eq!(ui.app.forecast.state, Some(State::Error));
    f = live();
    f["daily"][0].as_object_mut().unwrap().remove("night");
    ui.app.outdoor_update(Some(Ok(&f)));
    assert_eq!(ui.app.forecast.state, Some(State::Error));
}

#[test]
fn online_city_zone_uses_local_noons_across_dst_without_changing_the_station() {
    use crate::location::Selection;
    let mut nav = App::co2();
    let station_clock = nav.screen.prefs.clock;
    let zone = "Europe/Paris";
    assert_eq!(Selection::from_key(zone), Selection::default());
    let city = Selection::named(zone, 2988507, "Paris")
        .unwrap()
        .with_coordinates(48.85, 2.35)
        .unwrap();
    nav.screen.prefs.location = city;
    let saved = serde_json::to_string(&nav.screen.prefs).unwrap();
    let restored: crate::screen::Preferences = serde_json::from_str(&saved).unwrap();
    assert_eq!(restored.location, city);
    assert_eq!(restored.clock, station_clock);
    let mut f = live();
    f["city"] = json!(zone);
    f["source"] = json!("open_meteo_geo_v1");
    f["place_id"] = json!(city.place_id());
    // 28 March 2026 11:00 UTC, then 29 March 10:00 UTC.
    let t = 1_774_695_600_i64;
    f["issued_s"] = json!(t);
    for (i, h) in f["hourly"].as_array_mut().unwrap().iter_mut().enumerate() {
        h["at_s"] = json!(t + i as i64 * 3600);
    }
    f["daily"].as_array_mut().unwrap().truncate(2);
    f["daily"][0]["at_s"] = json!(t);
    f["daily"][1]["at_s"] = json!(t + 23 * 3600);
    nav.sync_display_time(Some(t));
    assert_eq!(nav.outdoor_key().unwrap().3, city.place_id());
    nav.outdoor_update(Some(Ok(&f)));
    assert!(nav.outdoor_ready());
    assert_eq!(nav.screen.prefs.clock, station_clock);
    f["daily"][1]["at_s"] = json!(t + 24 * 3600);
    nav.outdoor_update(Some(Ok(&f)));
    assert_eq!(nav.forecast.state, Some(State::Error));
}

#[test]
fn an_empty_forecast_opens_the_missing_setting_and_back_returns() {
    let tap = |nav: &mut App, p: Point| {
        nav.input(Pointer::Down(p));
        nav.input(Pointer::Up(p))
    };
    let mut nav = App::co2();
    nav.navigation.page = Page::Summary;
    nav.navigation.remember(Page::Summary, 0., Page::Forecast);
    nav.open_forecast(View::Weather);
    for (state, page) in [
        (None, Page::Weather(crate::settings::weather::View::Kind)),
        (
            Some(State::NoCity),
            Page::Location(crate::location::View::Main),
        ),
        (Some(State::Offline), Page::Wifi(crate::wifi::View::List)),
    ] {
        nav.forecast.state = state;
        assert!(tap(&mut nav, settings::FOOTER.center().into()));
        assert_eq!(nav.navigation.page, page);
        assert!(tap(&mut nav, point(60., 60.)));
        assert_eq!(nav.navigation.page, Page::Forecast);
    }
    nav.forecast.state = Some(State::Loading);
    assert!(nav.forecast_fix().is_none());
    assert!(!tap(&mut nav, settings::FOOTER.center().into()));
    // The forecast still returns to the page that opened it.
    assert!(tap(&mut nav, point(60., 60.)));
    assert_eq!(nav.navigation.page, Page::Summary);
}

#[test]
fn the_source_in_the_header_opens_its_settings_and_back_returns() {
    let mut n = App::co2();
    let f = live();
    n.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    n.sync_display_time(f["issued_s"].as_i64());
    n.outdoor_update(Some(Ok(&f)));
    for view in [View::Weather, View::Aqi] {
        n.navigation.page = Page::Summary;
        n.navigation.remember(Page::Summary, 0., Page::Forecast);
        n.open_forecast(view);
        assert!(n.forecast.live());
        touch(&mut n, 600., 50.);
        assert!(matches!(n.navigation.page, Page::Weather(_)), "{view:?}");
        touch(&mut n, 60., 60.);
        assert_eq!(n.navigation.page, Page::Forecast);
        assert_eq!(n.forecast.view, view);
    }
    // The AQI help button keeps its own corner.
    touch(&mut n, 665., 60.);
    assert_eq!(
        (n.navigation.page, n.forecast.view),
        (Page::Forecast, View::About)
    );
}
