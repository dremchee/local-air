use super::*;
use std::fs;

const POLL: &[u8] = br#"{"ticket":"valid"}"#;

fn checked(nav: &mut App, data: Value) {
    check(
        nav,
        data,
        Config {
            kind: Kind::Json,
            url: "https://example.org/weather?token=secret".into(),
            ..Default::default()
        },
    );
}

fn check(nav: &mut App, data: Value, profile: Config) {
    let worker = thread::spawn(move || Ok(data));
    let until = Instant::now() + Duration::from_secs(5);
    while !worker.is_finished() {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(1));
    }
    nav.connectivity.web.weather = Some(Check {
        ticket: "valid".into(),
        city: nav.screen.prefs.location,
        revision: revision(nav),
        profile,
        until,
        worker: Some(worker),
    });
}

#[test]
fn only_commit_valid_weather_if_the_panel_has_not_changed() {
    let mut nav = App::co2();
    nav.sync_display_time(Some(1_797_411_600));
    let dir = std::env::temp_dir().join(format!("web-weather-{}", hex(&random::<8>().unwrap())));
    fs::create_dir(&dir).unwrap();
    nav.open_weather();
    let old = revision(&nav);
    nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    checked(&mut nav, json!({"temperature": -3}));
    nav.connectivity.web.weather.as_mut().unwrap().profile.url =
        "https://example.org/{lat}/{lon}".into();
    nav.screen.prefs.location = crate::location::Selection::from_key("America/New_York");
    assert_eq!(result(&mut nav, &dir, POLL), Err(409));
    assert!(!dir.join("weather.json").exists());
    checked(&mut nav, json!({"temperature": -3}));
    assert_eq!(result(&mut nav, &dir, br#"{"ticket":"other"}"#), Err(409));
    nav.editors.weather.load(Config {
        kind: Kind::Wttr,
        query: "Ryazan".into(),
        ..Default::default()
    });
    assert_eq!(result(&mut nav, &dir, POLL), Err(409));
    let body = json!({"revision": old, "fields": Fields::default()});
    assert_eq!(start(&mut nav, body.to_string().as_bytes()), Err(409));
    checked(&mut nav, json!({"wrong_field":-3}));
    assert_eq!(result(&mut nav, &dir, POLL), Err(422));
    assert_eq!(nav.editors.weather.current().kind, Kind::Wttr);
    assert!(!dir.join("weather.json").exists());

    checked(&mut nav, json!({"temperature": -3}));
    let page = nav.navigation.page;
    nav.navigation.page = Page::Location(crate::location::View::Search);
    assert_eq!(result(&mut nav, &dir, POLL), Err(409));
    assert!(nav.connectivity.web.weather.is_some());
    nav.navigation.page = page;
    let reply = result(&mut nav, &dir, POLL).unwrap();
    assert_eq!(reply["weather"]["active"], true);
    assert!(!reply.to_string().contains("secret"));
    assert!(Config::load(&dir).unwrap().0 == *nav.editors.weather.current());
    assert!(nav.editors.weather.current().url.ends_with("token=secret"));
    assert_eq!(result(&mut nav, &dir, POLL), Err(409));
    fs::remove_dir_all(dir).unwrap();
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("{name}-{}", hex(&random::<8>().unwrap())));
    fs::create_dir(&dir).unwrap();
    dir
}

fn keyed(kind: Kind, key: &str) -> Config {
    Config {
        kind,
        api_key: key.into(),
        ..Default::default()
    }
}

fn edit(nav: &App, body: Value) -> Result<Config, u16> {
    let mut body = body;
    body["revision"] = revision(nav).into();
    draft(nav, serde_json::from_value(body).map_err(|_| 400u16)?)
}

#[test]
fn forecast_profiles_keep_their_own_keys_and_fixed_targets() {
    let mut nav = App::co2();
    let city = crate::location::Selection::from_key("America/New_York");
    for (kind, id, key, prefix) in [
        (Kind::VisualCrossing, "visual_crossing", "visual-secret", "https://weather.visualcrossing.com/VisualCrossingWebServices/rest/services/timeline/40.71,-74.01?unitGroup=metric"),
        (Kind::PirateWeather, "pirate_weather", "pirate-secret", "https://api.pirateweather.net/forecast/pirate-secret/40.71,-74.01?units=si"),
    ] {
        assert_eq!(edit(&nav, json!({"kind":id})).err(), Some(422));
        assert_eq!(edit(&nav, json!({"kind":id,"api_key":"x/y"})).err(), Some(422));
        let profile = edit(&nav, json!({"kind":id,"api_key":key})).unwrap();
        assert_eq!(profile.kind, kind);
        let target = profile.target(city).unwrap();
        assert!(target.starts_with(prefix) && target.contains(key));
        nav.editors.weather.load(profile);
    }
    for (kind, key) in [
        (Kind::PirateWeather, "pirate-secret"),
        (Kind::VisualCrossing, "visual-secret"),
    ] {
        assert!(edit(&nav, json!({"kind":kind})).unwrap() == keyed(kind, key));
    }
    let public = public(&nav);
    assert_eq!(
        public["saved"],
        json!(["visual_crossing", "pirate_weather"])
    );
    assert!(!public.to_string().contains("secret"));
}

#[test]
fn stored_secrets_are_reused_only_for_their_own_source() {
    let mut nav = App::co2();
    assert_eq!(edit(&nav, json!({"kind":"weather_api"})).err(), Some(422));
    let key = edit(&nav, json!({"kind":"weather_api","api_key":"secret-1"})).unwrap();
    assert!(key == keyed(Kind::WeatherApi, "secret-1"));
    for bad in [
        json!({"kind":"weather_api","api_key":"a&b=c"}),
        json!({"kind":"weather_api","api_key":"x","url":"https://example.org"}),
        json!({"kind":"open_weather","api_key":"x","fields":Fields::default()}),
        json!({"kind":"local","url":"http://192.168.1.2/f","fields":Fields::default()}),
        json!({"kind":"local","url":"http://192.168.1.2/f","api_key":"x"}),
        json!({"kind":"json","url":"https://example.org/w"}),
        json!({"kind":"wttr","api_key":"x"}),
        json!({"kind":"open_meteo"}),
    ] {
        assert_eq!(edit(&nav, bad.clone()).err(), Some(422), "{bad}");
    }
    nav.editors.weather.set_profiles(vec![
        key.clone(),
        Config {
            kind: Kind::Local,
            url: "http://192.168.1.2/forecast".into(),
            ..Default::default()
        },
    ]);
    assert!(edit(&nav, json!({"kind":"weather_api"})).unwrap() == key);
    assert_eq!(edit(&nav, json!({"kind":"open_weather"})).err(), Some(422));
    let local = edit(&nav, json!({"kind":"local"})).unwrap();
    assert_eq!(local.url, "http://192.168.1.2/forecast");
    // Both custom formats share the stored URL.
    let json = edit(&nav, json!({"kind":"json","fields":Fields::default()})).unwrap();
    assert_eq!(json.url, local.url);
    // An older page sends no kind and means the JSON feed.
    assert_eq!(
        edit(
            &nav,
            json!({"url":"https://example.org/w","fields":Fields::default()})
        )
        .unwrap()
        .kind,
        Kind::Json
    );
}

#[test]
fn keyed_check_needs_a_city_and_the_lcd_must_allow_it() {
    let mut nav = App::co2();
    nav.open_weather();
    let body = |nav: &App| {
        json!({"revision":revision(nav),"kind":"open_weather","api_key":"secret-1"}).to_string()
    };
    let b = body(&nav);
    assert_eq!(start(&mut nav, b.as_bytes()), Err(424));
    assert!(nav.connectivity.web.weather.is_none());
    for (view, allowed) in [
        (crate::settings::weather::View::Kind, true),
        (crate::settings::weather::View::Main, false),
    ] {
        nav.navigation.page = Page::Weather(view);
        assert_eq!(available(&nav).is_ok(), allowed);
    }
    // A web source open on the LCD can be configured from the browser.
    nav.editors
        .weather
        .set_profiles(vec![keyed(Kind::OpenWeather, "old")]);
    nav.open_weather();
    nav.navigation.page = Page::Weather(crate::settings::weather::View::Main);
    assert!(available(&nav).is_err());
}

#[test]
fn a_verified_key_is_saved_with_the_other_profiles_and_never_returned() {
    let mut nav = App::co2();
    nav.sync_display_time(Some(1_797_411_600));
    nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    let dir = temp_dir("web-weather-key");
    let local = Config {
        kind: Kind::Local,
        url: "http://192.168.1.2/forecast?token=hidden".into(),
        ..Default::default()
    };
    nav.editors.weather.set_profiles(vec![local.clone()]);
    nav.editors.weather.load(Config {
        kind: Kind::Wttr,
        ..Default::default()
    });
    let key = keyed(Kind::WeatherApi, "secret-1");
    check(
        &mut nav,
        json!({"location":{"name":"Moscow","localtime_epoch":1_797_411_600},
        "current":{"temp_c":-3.0,"condition":{"code":1000},"is_day":1,"last_updated_epoch":1_797_411_600}}),
        key.clone(),
    );
    let reply = result(&mut nav, &dir, POLL);
    let reply = reply.unwrap();
    assert!(!reply.to_string().contains("secret") && !reply.to_string().contains("hidden"));
    assert_eq!(reply["weather"]["kind"], "weather_api");
    assert_eq!(reply["weather"]["saved"], json!(["local", "weather_api"]));
    assert_eq!(reply["weather"]["city"], "Moscow");
    assert!(nav.editors.weather.current() == &key);
    let (active, profiles) = Config::load_all(&dir).unwrap();
    assert!(active == key);
    assert!(profiles == [local, key]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn keyless_sources_use_the_lcd_check_without_opening_its_page() {
    let mut nav = App::co2();
    nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    let home = nav.navigation.page;
    let choose = |nav: &mut App, kind: &str| {
        let body = json!({"revision":revision(nav),"kind":kind}).to_string();
        start(nav, body.as_bytes()).map(|reply| reply["ticket"].as_str().unwrap().to_owned())
    };
    let poll = |nav: &mut App, ticket: &str| {
        let body = json!({"ticket":ticket}).to_string();
        result(nav, Path::new("/nonexistent"), body.as_bytes())
    };
    let bad = json!({"revision":revision(&nav),"kind":"wttr","url":"https://example.org"});
    assert_eq!(start(&mut nav, bad.to_string().as_bytes()), Err(422));

    let ticket = choose(&mut nav, "met_norway").unwrap();
    assert_eq!(poll(&mut nav, &ticket).unwrap()["pending"], true);
    assert_eq!(choose(&mut nav, "wttr"), Err(503));
    let (serial, config) = nav.editors.weather.take_check().unwrap();
    assert_eq!(config.kind, Kind::MetNorway);
    assert!(nav.editors.weather.checked(serial, true));
    assert!(nav.editors.weather.take_save().unwrap() == config);
    nav.weather_saved(true);
    assert_eq!(nav.navigation.page, home);
    let reply = poll(&mut nav, &ticket).unwrap();
    assert_eq!(reply["weather"]["kind"], "met_norway");
    assert_eq!(poll(&mut nav, &ticket), Err(409));

    // A failed check keeps the previous source.
    let ticket = choose(&mut nav, "wttr").unwrap();
    let (serial, _) = nav.editors.weather.take_check().unwrap();
    assert!(nav.editors.weather.checked(serial, false));
    assert_eq!(poll(&mut nav, &ticket), Err(422));
    assert_eq!(nav.editors.weather.current().kind, Kind::MetNorway);

    let ticket = choose(&mut nav, "off").unwrap();
    assert_eq!(nav.editors.weather.take_save().unwrap().kind, Kind::Off);
    nav.weather_saved(true);
    assert_eq!(poll(&mut nav, &ticket).unwrap()["weather"]["kind"], "off");
    assert_eq!(nav.navigation.page, home);

    nav.open_weather();
    nav.navigation.page = Page::Weather(crate::settings::weather::View::Main);
    assert_eq!(choose(&mut nav, "wttr"), Err(409));
}
