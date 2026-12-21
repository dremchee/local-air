use super::*;
use crate::input::geometry::point;
use crate::{location::Selection, touch::Pointer};
use std::time::Duration;

const UTC: i64 = 1_797_411_600;

fn swipe(n: &mut App, from: f32, to: f32) {
    n.input(Pointer::button(from, 400., true));
    assert!(n.input(Pointer::button(to, 400., false)));
}

fn tap(n: &mut App, x: f32, y: f32) {
    n.input(Pointer::button(x, y, true));
    assert!(n.input(Pointer::button(x, y, false)));
}

fn render(ui: &mut Preview) -> Vec<Pixel> {
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut frame).unwrap();
    frame
}

#[test]
fn initialized_time_adds_one_page_without_moving_quick_or_requiring_network() {
    let mut n = App::co2();
    n.sync_display_time(None);
    swipe(&mut n, 80., 620.);
    assert_eq!(n.navigation.page, Page::Sensors);
    n.sync_display_time(Some(UTC));
    assert!(n.has_summary());
    for (a, b, expected) in [
        (620., 80., Page::Quick),
        (80., 620., Page::Sensors),
        (80., 620., Page::Summary),
        (80., 620., Page::Summary),
        (620., 80., Page::Sensors),
    ] {
        swipe(&mut n, a, b);
        assert_eq!(n.navigation.page, expected);
        assert_eq!(n.navigation.selected, 2);
    }
    assert!(n.connectivity.wifi.take_request().is_none());
    assert!(!n.connectivity.mqtt.refresh);
    assert!(!n.forecast.available());
}

#[test]
fn direct_weather_and_aqi_return_to_summary_with_the_same_card() {
    let mut ui = Preview::new().unwrap();
    ui.app
        .observe(&crate::app::forecast::tests::state())
        .unwrap();
    let n = &mut ui.app;
    n.navigation.selected = 4;
    n.navigation.scroll = 193.;
    swipe(n, 60., 630.);
    assert_eq!(n.navigation.page, Page::Summary);
    for (x, y, view) in [(360., 430., View::Weather), (156., 580., View::Aqi)] {
        tap(n, x, y);
        assert_eq!(n.navigation.page, Page::Forecast);
        assert_eq!(n.forecast.view, view);
        assert_eq!(n.navigation.scroll, 0.);
        tap(n, 520., 660.);
        if view == View::Aqi {
            tap(n, 660., 60.);
            assert_eq!(n.forecast.view, View::About);
            tap(n, 60., 60.);
            assert_eq!(n.forecast.view, View::Aqi);
        }
        tap(n, 60., 60.);
        assert_eq!(n.navigation.page, Page::Summary);
        assert_eq!(n.navigation.scroll, 193.);
        assert_eq!(n.navigation.selected, 4);
        assert!(!n.is_summary_chart());
    }
    swipe(n, 630., 60.);
    assert_eq!(n.navigation.page, Page::Sensors);
    assert_eq!(n.navigation.selected, 4);
}

#[test]
fn lost_time_closes_the_chart_and_invalidates_an_in_progress_drag() {
    let mut n = App::co2();
    n.sync_display_time(Some(UTC));
    n.forecast_update(&air_sensors::state::StationState::decode(&data::tests::snapshot()).unwrap());
    swipe(&mut n, 60., 640.);
    tap(&mut n, 156., 580.);
    assert_eq!(n.navigation.page, Page::Forecast);
    n.sync_display_time(None);
    assert_eq!(n.navigation.page, Page::Sensors);
    assert!(!n.is_summary_chart());
    n.sync_display_time(Some(UTC));
    n.input_at(Pointer::Down(point(40., 380.)), Duration::from_secs(2));
    n.input_at(
        Pointer::Move(point(380., 380.)),
        Duration::from_millis(2100),
    );
    assert!(n.navigation.motion.position(0_i8) < 0.);
    n.sync_display_time(None);
    assert_eq!(n.navigation.motion.position(0_i8), 0.);
    assert!(!n.touching());
    n.input_at(Pointer::Up(point(620., 380.)), Duration::from_millis(2120));
    assert_eq!(n.navigation.page, Page::Sensors);
}

#[test]
fn reusing_the_neighbor_surface_preserves_every_moving_pixel() {
    let mut ui = Preview::new().unwrap();
    ui.app.sync_display_time(Some(UTC));
    let sensors = render(&mut ui);
    ui.app.navigation.page = Page::Quick;
    let quick = render(&mut ui);
    ui.app.navigation.page = Page::Summary;
    let summary = render(&mut ui);
    assert_ne!(quick, summary);
    for (frame, x) in [(&sensors, 360), (&quick, 378), (&summary, 342)] {
        let dots = &frame[36 * SIDE..37 * SIDE];
        for i in [342, 360, 378] {
            assert_ne!(dots[i], dots[0]);
            if i != x {
                assert!(dots[i][0] < dots[x][0]);
            }
        }
    }
    ui.app.navigation.page = Page::Sensors;
    ui.app
        .input_at(Pointer::Down(point(360., 350.)), Duration::from_secs(1));
    for (i, dx) in [300_i32, -300, 70, -190, 10, -10, 0]
        .into_iter()
        .enumerate()
    {
        ui.app.input_at(
            Pointer::Move(point((360 + dx) as f32, 350.)),
            Duration::from_millis(1020 + i as u64 * 40),
        );
        let moving = render(&mut ui);
        for y in 80..SIDE {
            let at = y * SIDE;
            let row = &moving[at..at + SIDE];
            let d = dx.unsigned_abs() as usize;
            if dx >= 0 {
                assert!(
                    row[..d] == summary[at + SIDE - d..at + SIDE],
                    "summary y={y}, dx={dx}"
                );
                assert!(
                    row[d..] == sensors[at..at + SIDE - d],
                    "sensors y={y}, dx={dx}"
                );
            } else {
                assert!(row[..SIDE - d] == sensors[at + d..at + SIDE]);
                assert!(row[SIDE - d..] == quick[at..at + d]);
            }
        }
    }
    ui.app.input(Pointer::Cancel);
    ui.app.navigation.page = Page::Summary;
    ui.app
        .input_at(Pointer::Down(point(60., 350.)), Duration::from_secs(3));
    ui.app.input_at(
        Pointer::Move(point(600., 350.)),
        Duration::from_millis(3080),
    );
    let moved = render(&mut ui);
    let extra = (-720. * ui.app.navigation.motion.position(-1_i8)).round() as usize - SIDE;
    assert!((1..540).contains(&extra));
    for y in 80..SIDE {
        let at = y * SIDE;
        assert!(moved[at..at + extra]
            .iter()
            .all(|p| *p == crate::ui::PANEL_BACKGROUND));
        assert!(moved[at + extra..at + SIDE] == summary[at..at + SIDE - extra]);
    }
}

#[test]
fn clock_manual_year_changes_neither_summary_access_nor_the_outdoor_bulletin() {
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.app.screen.prefs.clock.automatic = false;
    ui.app.sync_display_time(Some(UTC));
    ui.app.navigation.page = Page::Summary;
    let key = ui.app.outdoor_key().unwrap();
    let f = crate::app::forecast::tests::live();
    assert!(ui.app.outdoor_update(Some(Ok(&f))));
    let original = render(&mut ui);
    for (date, zone, year) in [
        (946_684_800, "America/New_York", 1999),
        (1_546_300_800, "Europe/Moscow", 2019),
        (4_102_441_200, "Asia/Tokyo", 2100),
    ] {
        ui.app.screen.prefs.clock = crate::datetime::Clock::from_vendor(&format!(
            "[datetime]\nis_automatically=0\ntimezone={zone}"
        ));
        ui.app.editors.datetime.pending = Some(date);
        ui.app.sync_display_time(Some(UTC));
        let screen = &ui.app.screen;
        assert_eq!(screen.prefs.clock.local(screen.unix).year(), year);
        assert_eq!(ui.app.navigation.page, Page::Summary);
        assert_eq!(ui.app.outdoor_key(), Some(key));
        let adjusted = render(&mut ui);
        assert!(adjusted[350 * SIDE..] == original[350 * SIDE..], "{year}");
        assert!(adjusted[100 * SIDE..350 * SIDE] != original[100 * SIDE..350 * SIDE]);
        swipe(&mut ui.app, 630., 60.);
        swipe(&mut ui.app, 60., 630.);
        assert_eq!(ui.app.navigation.page, Page::Summary);
    }
    ui.app.sync_display_time(None);
    assert_eq!(ui.app.navigation.page, Page::Sensors);
    assert_eq!(ui.app.outdoor_key(), None);
}

#[test]
fn clock_display_correction_cannot_create_a_real_date_at_startup() {
    let mut n = App::co2();
    n.screen.prefs.clock.automatic = false;
    n.screen.prefs.correction = UTC;
    n.sync_display_time(Some(0));
    assert!(!n.has_summary());
    swipe(&mut n, 80., 620.);
    assert_eq!(n.navigation.page, Page::Sensors);
    assert!(n.outdoor_key().is_none());
}

#[test]
fn summary_cache_expires_by_minute_and_drops_stale_data_even_before_poll() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Summary;
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.app.sync_display_time(Some(UTC));
    let blank = render(&mut ui);
    let f = crate::app::forecast::tests::live();
    assert!(ui.app.outdoor_update(Some(Ok(&f))));
    let fresh = render(&mut ui);
    assert!(fresh[350 * SIDE..] != blank[350 * SIDE..]);
    ui.app.sync_display_time(Some(UTC + 55));
    assert_eq!(render(&mut ui), fresh);
    ui.app.sync_display_time(Some(UTC + 60));
    let next = render(&mut ui);
    assert!(next[..350 * SIDE] != fresh[..350 * SIDE]);
    assert!(next[350 * SIDE..] == fresh[350 * SIDE..]);
    ui.app.sync_display_time(Some(UTC + 3600));
    let stale = render(&mut ui);
    assert!(stale[350 * SIDE..] == blank[350 * SIDE..]);
    assert!(!ui
        .app
        .open_summary_chart(point(156., 580.), point(156., 580.)));
}

#[test]
fn custom_place_replaces_only_the_name_when_the_report_changes() {
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.app.screen.prefs.clock =
        crate::datetime::Clock::from_vendor("[datetime]\ntimezone=Asia/Tokyo");
    let clock = ui.app.screen.prefs.clock;
    ui.app.sync_display_time(Some(UTC));
    ui.app.navigation.page = Page::Summary;
    let mut feed = crate::app::forecast::tests::live();
    assert!(ui.app.outdoor_update(Some(Ok(&feed))));
    let standard = render(&mut ui);
    feed["source"] = "open_meteo_place_v1".into();
    feed["place_name"] = "Рязань".into();
    assert!(ui.app.outdoor_update(Some(Ok(&feed))));
    assert!(ui.app.outdoor_ready());
    let ryazan = render(&mut ui);
    assert!(standard[..375 * SIDE] == ryazan[..375 * SIDE]);
    assert!(standard[375 * SIDE..430 * SIDE] != ryazan[375 * SIDE..430 * SIDE]);
    assert!(standard[430 * SIDE..] == ryazan[430 * SIDE..]);
    feed["place_name"] = "Касимов".into();
    assert!(ui.app.outdoor_update(Some(Ok(&feed))));
    assert!(render(&mut ui) != ryazan);
    assert_eq!(ui.app.screen.prefs.clock, clock);
    ui.app.screen.prefs.location = Selection::from_key("Asia/Tokyo");
    assert!(ui.app.forecast.home_report(&ui.app.screen).is_none());
    assert!(ui.app.outdoor_update(Some(Ok(&feed))));
    assert_eq!(ui.app.forecast.state, Some(State::Unsupported));
}

#[test]
fn returning_from_weather_shows_the_new_temperature_on_the_first_frame() {
    let mut ui = Preview::new().unwrap();
    let mut state = serde_json::json!({
        "version": 1, "simulated": false, "now_ms": UTC * 1000,
        "sensors": {"temperature": {"status": "collecting", "value": 21.0}}
    });
    ui.app.observe(&state).unwrap();
    tap(&mut ui.app, 180., 635.);
    let old = render(&mut ui);
    swipe(&mut ui.app, 80., 630.);
    tap(&mut ui.app, 360., 430.);
    assert_eq!(ui.app.navigation.page, Page::Forecast);
    state["now_ms"] = ((UTC + 2) * 1000).into();
    state["sensors"]["temperature"]["value"] = 24.5.into();
    ui.app.observe(&state).unwrap();
    tap(&mut ui.app, 60., 60.);
    assert_eq!(ui.app.navigation.page, Page::Summary);
    swipe(&mut ui.app, 630., 80.);
    assert_eq!(
        (ui.app.navigation.page, ui.app.navigation.selected),
        (Page::Sensors, 4)
    );
    let first = render(&mut ui);

    // Compare the main reading with a fresh panel that never saw the old sample.
    let mut fresh = Preview::new().unwrap();
    fresh.app.observe(&state).unwrap();
    tap(&mut fresh.app, 180., 635.);
    let expected = render(&mut fresh);
    let reading = 160 * SIDE..330 * SIDE;
    assert!(old[reading.clone()] != expected[reading.clone()]);
    // Glyphs land elsewhere in the font atlas of a panel that drew the weather
    // page, so filtering may shift a channel by one.
    let same = first[reading.clone()]
        .iter()
        .zip(&expected[reading])
        .all(|(a, b)| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1));
    assert!(same);
}

#[test]
fn an_unconfigured_station_explains_empty_weather_without_starting_a_feed() {
    let mut ui = Preview::new().unwrap();
    let mut s = crate::app::forecast::tests::state();
    s.as_object_mut().unwrap().remove("forecast");
    s["simulated"] = serde_json::json!(false);
    s["now_ms"] = serde_json::json!(UTC * 1000);
    ui.app.observe(&s).unwrap();
    swipe(&mut ui.app, 80., 630.);
    assert_eq!(ui.app.navigation.page, Page::Summary);
    let no_feed = render(&mut ui);
    for (x, y) in [(564., 430.), (156., 580.)] {
        tap(&mut ui.app, x, y);
        assert!(ui.app.is_summary_chart());
        assert!(render(&mut ui) != no_feed);
        assert!(!ui.app.forecast.live() && !ui.app.forecast.available());
        ui.app.input(Pointer::Down(point(60., 60.)));
        ui.app.observe(&s).unwrap();
        assert!(ui.app.input(Pointer::Up(point(60., 60.))));
        assert_eq!(ui.app.navigation.page, Page::Summary);
        assert_eq!(render(&mut ui), no_feed);
    }
}

#[test]
fn direct_rollover_shows_the_matching_hour_without_extending_the_issue_time() {
    use crate::weather_provider::{Config, Kind};
    use serde_json::json;
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Summary;
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.app.editors.weather.load(Config {
        kind: Kind::OpenMeteoDirect,
        ..Config::default()
    });
    ui.app.sync_display_time(Some(UTC + 3599));
    let mut forecast = crate::app::forecast::tests::live();
    forecast["hourly"][1]["temp"] = json!(5);
    forecast["hourly"][1]["aqi"] = json!(82);
    forecast["hourly"][1]["sky"] = json!("rain");
    forecast["next_uv"] = json!(0);
    assert!(ui.app.outdoor_update(Some(Ok(&forecast))));
    let previous = render(&mut ui);
    ui.app.sync_display_time(Some(UTC + 3600));
    let blank = render(&mut ui);
    assert!(ui.app.retain_forecast());
    let next = render(&mut ui);
    assert!(next[350 * SIDE..] != blank[350 * SIDE..]);
    assert!(next[350 * SIDE..] != previous[350 * SIDE..]);
    assert!(ui.app.retain_forecast());
    let r = ui.app.forecast.home_report(&ui.app.screen).unwrap();
    assert_eq!(r.issued_s, UTC);
    assert_eq!(r.hourly.len(), 23);
    assert_eq!(r.hourly[0].at_s, UTC + 3600);
    assert_eq!(
        (r.hourly[0].temp, r.hourly[0].aqi, r.hourly[0].sky, r.uv),
        (5, Some(82), data::Sky::Rain, Some(0))
    );
    ui.app.sync_display_time(Some(UTC + 7200));
    assert!(!ui.app.retain_forecast());
    assert!(ui.app.forecast.home_report(&ui.app.screen).is_none());
}

#[test]
fn direct_rollover_respects_local_midnight_city_and_clock() {
    use crate::weather_provider::{Config, Kind};
    use serde_json::json;
    let mut n = App::co2();
    n.navigation.page = Page::Summary;
    n.screen.prefs.location = Selection::from_key("Europe/Moscow");
    n.editors.weather.load(Config {
        kind: Kind::OpenMeteoDirect,
        ..Config::default()
    });
    let last = UTC + 11 * 3600;
    n.sync_display_time(Some(last));
    let mut f = crate::app::forecast::tests::live();
    f["issued_s"] = json!(last);
    for (i, h) in f["hourly"].as_array_mut().unwrap().iter_mut().enumerate() {
        h["at_s"] = json!(last + i as i64 * 3600);
    }
    assert!(n.outdoor_update(Some(Ok(&f))));
    n.sync_display_time(Some(last + 3600));
    assert!(n.retain_forecast());
    let r = n.forecast.home_report(&n.screen).unwrap();
    assert_eq!(r.daily[0].at_s, UTC + 86400);
    assert_eq!(r.uv, None);
    n.sync_display_time(Some(last));
    assert!(!n.retain_forecast());
    n.sync_display_time(None);
    assert!(!n.retain_forecast());
    n.sync_display_time(Some(last + 3600));
    n.screen.prefs.location = Selection::named("Europe/Moscow", 500096, "Рязань").unwrap();
    assert!(!n.retain_forecast());
}

#[test]
fn current_only_report_bridges_the_hour_within_the_refresh_interval() {
    use crate::weather_provider::{Config, Kind};
    use serde_json::json;
    let mut n = App::co2();
    n.navigation.page = Page::Summary;
    n.screen.prefs.location = Selection::from_key("Europe/Moscow");
    n.editors.weather.load(Config {
        kind: Kind::Json,
        url: "https://example.org/weather".into(),
        ..Config::default()
    });
    n.sync_display_time(Some(UTC + 3599));
    assert!(n.outdoor_update(Some(Ok(&json!({"temperature": 6})))));
    n.sync_display_time(Some(UTC + 3600));
    assert!(n.forecast.home_report(&n.screen).is_none());
    assert!(n.retain_forecast());
    let r = n.forecast.home_report(&n.screen).unwrap();
    assert_eq!((r.issued_s, r.hourly[0].temp), (UTC + 3599, 6));
    // Never past the refresh interval, never for another city.
    n.sync_display_time(Some(UTC + 3599 + 30 * 60));
    assert!(n.forecast.home_report(&n.screen).is_none());
    assert!(!n.retain_forecast());
    n.sync_display_time(Some(UTC + 3600));
    n.screen.prefs.location = Selection::from_key("Europe/Paris");
    assert!(!n.retain_forecast());
}

#[test]
fn met_selects_the_new_utc_hour_from_the_same_response() {
    use crate::weather_provider::{Config, Kind};
    use serde_json::json;
    let mut n = App::co2();
    n.navigation.page = Page::Summary;
    n.screen.prefs.location = Selection::from_key("Europe/Moscow");
    n.editors.weather.load(Config {
        kind: Kind::MetNorway,
        ..Config::default()
    });
    let slot = |time: &str, temp: i32| {
        json!({"time": time, "data": {
            "instant": {"details": {"air_temperature": temp}},
            "next_1_hours": {"summary": {"symbol_code": "cloudy"}}
        }})
    };
    let slots: Vec<_> = (0..25)
        .map(|i| {
            let t = time::OffsetDateTime::from_unix_timestamp(UTC + i * 3600).unwrap();
            slot(
                &format!("2026-12-{:02}T{:02}:00:00Z", t.day(), t.hour()),
                if i == 0 { 6 } else { 12 },
            )
        })
        .collect();
    let response = json!({"properties":{"timeseries":slots}});
    n.sync_display_time(Some(UTC + 3599));
    assert!(n.outdoor_update(Some(Ok(&response))));
    assert_eq!(n.forecast.home_report(&n.screen).unwrap().hourly[0].temp, 6);
    n.sync_display_time(Some(UTC + 3600));
    assert!(n.retain_forecast());
    assert_eq!(
        n.forecast.home_report(&n.screen).unwrap().hourly[0].temp,
        12
    );
    assert!(n.outdoor_update(Some(Ok(&response))));
    assert_eq!(n.forecast.home_report(&n.screen).unwrap().hourly.len(), 24);
    assert_eq!(
        n.forecast.home_report(&n.screen).unwrap().hourly[0].temp,
        12
    );
}
