use super::*;

fn tap(nav: &mut Navigation, p: Pos2) -> bool {
    nav.input(Pointer::Down(p));
    nav.input(Pointer::Up(p))
}

fn row(nav: &mut Navigation, i: usize) -> bool {
    tap(nav, settings::row(i).center())
}

fn choose(nav: &mut Navigation, index: usize) -> bool {
    assert_eq!(nav.page, Page::Weather(View::Kind));
    let mut point = settings::row(index).center();
    if point.y - nav.weather.scroll >= LIST.bottom() {
        nav.input(Pointer::Down(pos2(250., 620.)));
        nav.input(Pointer::Up(pos2(250., 320.)));
    }
    point.y -= nav.weather.scroll;
    tap(nav, point)
}

fn key(nav: &mut Navigation, key: KeyboardKey) {
    let mut point = None;
    nav.weather.keyboard.layout(|k, r| {
        if k == key {
            point = Some(r.center())
        }
    });
    assert!(tap(nav, point.unwrap()));
}

fn edit(nav: &mut Navigation, value: &str) {
    while !nav.weather.keyboard.text().is_empty() {
        key(nav, KeyboardKey::Delete);
    }
    for c in value.chars() {
        if nav.weather.keyboard.symbols == c.is_alphanumeric() {
            key(nav, KeyboardKey::Symbols);
        }
        key(nav, KeyboardKey::Char(c));
    }
    assert!(nav.weather.keyboard.text() == value);
    key(nav, KeyboardKey::Submit);
}

#[test]
fn source_list_coasts_and_preserves_both_scroll_positions() {
    let ms = Duration::from_millis;
    let mut nav = Navigation::default();
    nav.scroll = 80.;
    nav.open_weather();
    assert_eq!(nav.page, Page::Weather(View::Kind));
    nav.input_at(Pointer::Down(pos2(200., 620.)), ms(10));
    assert!(nav.input_at(Pointer::Move(pos2(200., 580.)), ms(60)));
    assert!(nav.input_at(Pointer::Up(pos2(200., 555.)), ms(90)));
    let released = nav.weather.scroll;
    assert!(nav.weather.animating());
    assert!(nav.weather_tick(ms(110)));
    assert!(nav.weather.scroll > released);
    let stop = pos2(220., 180.);
    nav.input_at(Pointer::Down(stop), ms(120));
    assert!(!nav.input_at(Pointer::Up(stop), ms(130)));
    assert_eq!(nav.page, Page::Weather(View::Kind));
    assert!(!nav.weather_tick(ms(200)));
    let before = nav.weather.scroll;
    nav.input_at(Pointer::Down(pos2(200., 620.)), ms(210));
    nav.input_at(Pointer::Move(pos2(200., 320.)), ms(250));
    assert_eq!(nav.weather.scroll, MAX_SCROLL);
    assert!(nav.input_at(Pointer::Cancel, ms(270)));
    assert_eq!(nav.weather.scroll, before);
    assert!(choose(&mut nav, 6));
    assert_eq!(nav.page, Page::Weather(View::Custom));
    assert!(row(&mut nav, 2));
    assert_eq!(nav.page, Page::Weather(View::Main));
    assert_eq!(nav.weather.current().kind, Kind::Off);
    nav.input(Pointer::Down(pos2(120., 250.)));
    assert!(nav.input(Pointer::Up(pos2(360., 255.))));
    assert_eq!(nav.page, Page::Weather(View::Custom));
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(nav.page, Page::Weather(View::Kind));
    assert_eq!(nav.weather.scroll, before);
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(nav.page, Page::Location(crate::location::View::Main));
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(nav.page, Page::Menu);
    assert_eq!(nav.scroll, 80.);
}

#[test]
fn active_custom_format_is_checked_in_both_lists_and_named_in_location() {
    use crate::{
        locale::{Key, Locale},
        ui::Egui,
        SIDE,
    };
    let mut ui = Egui::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut icon = |ui: &mut Egui, row| {
        ui.render(&mut frame).unwrap();
        let top = settings::top(row) as usize;
        frame
            .as_chunks::<SIDE>()
            .0
            .iter()
            .skip(top + 20)
            .take(40)
            .flat_map(|line| line[620..670].iter().copied())
            .collect::<Vec<_>>()
    };
    ui.nav.open_weather();
    let check = icon(&mut ui, 0);
    for (kind, key, selected) in [
        (Kind::Local, Key::WeatherLocal, 0),
        (Kind::Json, Key::WeatherJson, 2),
    ] {
        ui.nav.weather.load(Config {
            kind,
            url: "http://192.168.1.1/data".into(),
            ..Default::default()
        });
        ui.nav.open_weather();
        ui.nav.weather.scroll = MAX_SCROLL;
        assert!(icon(&mut ui, 5) == check);
        assert!(choose(&mut ui.nav, 6));
        assert!(icon(&mut ui, selected) == check);
        assert!(icon(&mut ui, 2 - selected) != check);
        for locale in Locale::ALL {
            assert_eq!(ui.nav.weather.source_label(locale), locale.text(key));
        }
    }
}

#[test]
fn keyless_sources_apply_in_place_after_a_single_tap() {
    for (index, kind) in [
        (1, Kind::OpenMeteoDirect),
        (2, Kind::MetNorway),
        (3, Kind::Wttr),
    ] {
        let mut nav = Navigation::default();
        let city = crate::location::Selection::named("Europe/Moscow", 500096, "Рязань").unwrap();
        nav.screen.prefs.location = city;
        nav.open_weather();
        assert!(choose(&mut nav, index));
        assert_eq!(nav.page, Page::Weather(View::Kind));
        let (ticket, cfg) = nav.weather.take_check().unwrap();
        assert_eq!(cfg.kind, kind);
        assert!(cfg.url.is_empty() && cfg.query.is_empty() && cfg.label.is_empty());
        if kind != Kind::OpenMeteoDirect {
            assert!(cfg.named_for(city).unwrap().contains("54.62"));
        }
        assert!(!choose(&mut nav, index));
        assert!(nav.weather.take_check().is_none());
        assert!(nav.weather_tick(Duration::from_millis(250)));
        assert!(nav.weather.checked(ticket, true));
        assert!(nav.weather.take_save().unwrap() == cfg);
        assert_eq!(nav.weather.current().kind, Kind::Off);
        nav.weather_saved(true);
        assert_eq!(nav.weather.current().kind, kind);
        assert!(!nav.weather_tick(Duration::from_millis(500)));
        assert!(choose(&mut nav, index));
        assert!(nav.weather.take_check().is_none());
        assert!(nav.weather.take_save().is_none());
        assert!(choose(&mut nav, 0));
        assert_eq!(nav.weather.take_save().unwrap().kind, Kind::Off);
        nav.weather_saved(true);
        assert_eq!(nav.weather.current().kind, Kind::Off);
    }
}

#[test]
fn api_credentials_stay_with_their_provider() {
    let mut nav = Navigation::default();
    let n = &mut nav;
    n.screen.prefs.locale = crate::locale::Locale::Ru;
    n.screen.prefs.location =
        crate::location::Selection::named("Europe/Moscow", 500096, "Рязань").unwrap();
    n.open_weather();
    assert!(choose(n, 4));
    assert!(row(n, 0));
    assert!(!n.weather.keyboard.reveal);
    assert!(tap(n, Keyboard::eye_rect().center()));
    edit(n, "private123");
    assert!(!row(n, 1));
    assert!(row(n, 4));
    let (ticket, cfg) = n.weather.take_check().unwrap();
    assert_eq!(cfg.kind, Kind::WeatherApi);
    assert!(cfg.query.is_empty());
    assert!(cfg
        .named_for(n.screen.prefs.location)
        .unwrap()
        .contains("q=54.62"));
    assert!(n.weather.checked(ticket, true));
    assert!(row(n, 5));
    assert!(n.weather.take_save().unwrap() == cfg);
    n.weather_saved(true);
    assert_eq!(n.page, Page::Weather(View::Kind));
    assert!(choose(n, 5));
    assert_eq!(n.weather.draft.kind, Kind::OpenWeather);
    assert!(n.weather.draft.api_key.is_empty());
    assert!(n.weather.draft.query.is_empty());
    assert!(tap(n, BACK.center()));
    assert!(choose(n, 4));
    assert!(n.weather.draft == cfg);
    assert!(!row(n, 5));
}

#[test]
fn json_profile_check_and_retry() {
    let mut nav = Navigation::default();
    let n = &mut nav;
    n.open_weather();
    assert!(choose(n, 6));
    assert_eq!(n.page, Page::Weather(View::Custom));
    assert!(row(n, 2));
    assert!(n.weather.can_apply_web());
    assert!(!row(n, 5));
    assert!(!row(n, 4));
    assert!(n.weather.take_check().is_none());
    assert!(!row(n, 0) && !row(n, 1));
    let mut profile = Config {
        kind: Kind::Json,
        url: "https://a.org/data?a=b&c=d".into(),
        ..Default::default()
    };
    profile.fields.temperature = "now.temp".into();
    n.weather.set_custom(Some(profile.clone()));
    assert!(!row(n, 5));
    assert!(row(n, 4));
    let (ticket, cfg) = n.weather.take_check().unwrap();
    assert!(cfg == profile);
    assert!(!n.weather.can_apply_web());
    assert!(n.weather.checked(ticket, false));
    assert!(!row(n, 5));
    assert!(row(n, 4));
    let (ticket, _) = n.weather.take_check().unwrap();
    assert!(n.weather.checked(ticket, true));
    assert!(row(n, 5));
    assert!(n.weather.take_save().unwrap() == cfg);
    n.weather_saved(false);
    assert_eq!(n.weather.current().kind, Kind::Off);
    assert!(row(n, 5));
    assert!(n.weather.take_save().unwrap() == cfg);
    n.weather_saved(true);
    assert_eq!(n.page, Page::Weather(View::Kind));
    assert_eq!(n.weather.scroll, MAX_SCROLL);
    assert!(n.weather.current() == &cfg);
}

#[test]
fn missing_city_opens_picker_then_resumes_the_chosen_provider() {
    use crate::location::View as City;
    for (index, kind) in BUILTIN.into_iter().enumerate().skip(1) {
        let mut nav = Navigation::default();
        nav.open_weather();
        assert!(choose(&mut nav, index));
        assert_eq!(nav.page, Page::Location(City::List));
        assert_eq!(nav.screen.prefs.location.key(), None);
        assert!(nav.weather.take_check().is_none());
        assert!(nav.weather.take_save().is_none());
        assert!(row(&mut nav, 0));
        assert_eq!(nav.page, Page::Location(City::Search));
        assert!(tap(&mut nav, BACK.center()));
        assert!(tap(&mut nav, BACK.center()));
        assert_eq!(nav.page, Page::Weather(View::Kind));
        assert_eq!(nav.weather.current().kind, Kind::Off);
        assert_eq!(nav.screen.prefs.location.key(), None);
        assert!(choose(&mut nav, index));
        assert!(row(&mut nav, 1));
        assert!(nav.screen.prefs.location.coordinates().is_some());
        assert_eq!(nav.weather.draft.kind, kind);
        if one_tap(kind) {
            assert_eq!(nav.page, Page::Weather(View::Kind));
            assert_eq!(nav.weather.take_check().unwrap().1.kind, kind);
        } else {
            assert_eq!(nav.page, Page::Weather(View::Main));
            assert!(nav.weather.take_check().is_none());
        }
    }
}

#[test]
fn active_default_uses_city_change_without_duplicate_check() {
    let mut nav = Navigation::default();
    nav.weather.load(Config::initial());
    nav.open_weather();
    assert!(choose(&mut nav, 1));
    assert!(row(&mut nav, 1));
    assert_eq!(nav.page, Page::Weather(View::Kind));
    assert!(nav.screen.prefs.location.coordinates().is_some());
    assert!(nav.weather.take_check().is_none());
    assert!(nav.weather.take_save().is_none());
}

#[test]
fn old_relay_survives_cancel_failure_and_changes_during_a_check() {
    let mut nav = Navigation::default();
    nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    let old = Config {
        kind: Kind::OpenMeteo,
        url: "192.168.1.1:18088".into(),
        ..Default::default()
    };
    nav.weather.load(old.clone());
    nav.open_weather();
    assert!(choose(&mut nav, 1));
    let (stale, direct) = nav.weather.take_check().unwrap();
    assert_eq!(direct.kind, Kind::OpenMeteoDirect);
    assert!(direct.url.is_empty());
    assert!(tap(&mut nav, BACK.center()));
    assert!(!nav.weather.checked(stale, true));
    assert!(nav.weather.current() == &old);
    nav.open_weather();
    assert!(choose(&mut nav, 2));
    let (older, _) = nav.weather.take_check().unwrap();
    assert!(choose(&mut nav, 1));
    let (ticket, _) = nav.weather.take_check().unwrap();
    assert!(!nav.weather.checked(older, true));
    assert!(nav.weather.checked(ticket, false));
    assert!(nav.weather.take_save().is_none());
    assert!(nav.weather.current() == &old);
    assert!(choose(&mut nav, 1));
    let (ticket, _) = nav.weather.take_check().unwrap();
    assert!(nav.weather.checked(ticket, true));
    assert!(nav.weather.take_save().unwrap() == direct);
    nav.weather_saved(false);
    assert!(nav.weather.current() == &old);
    assert!(nav.weather.state == State::SaveError);
}

#[test]
fn editing_a_local_url_invalidates_the_last_check() {
    let mut nav = Navigation::default();
    nav.weather.load(Config {
        kind: Kind::Local,
        url: "http://192.168.1.1:18088".into(),
        ..Default::default()
    });
    nav.open_weather();
    assert!(choose(&mut nav, 6));
    assert_eq!(nav.page, Page::Weather(View::Custom));
    assert!(row(&mut nav, 0));
    assert!(row(&mut nav, 4));
    let (ticket, _) = nav.weather.take_check().unwrap();
    assert!(row(&mut nav, 0));
    edit(&mut nav, "http://192.168.1.2:18088");
    assert!(!nav.weather.checked(ticket, true));
    assert!(!row(&mut nav, 5));
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(nav.page, Page::Weather(View::Custom));
    assert!(row(&mut nav, 0));
    assert_eq!(nav.weather.draft.url, "http://192.168.1.1:18088");
}

#[test]
fn summary_pixels_never_include_api_keys() {
    let mut ui = crate::ui::Egui::new().unwrap();
    let mut frame = vec![[0; 4]; crate::SIDE * crate::SIDE];
    let mut summary = |url: &str| {
        ui.nav.weather.load(Config {
            kind: Kind::WeatherApi,
            api_key: url.into(),
            ..Default::default()
        });
        ui.nav.open_weather();
        assert!(choose(&mut ui.nav, 4));
        ui.render(&mut frame).unwrap();
        let row = settings::row(0);
        assert_ne!(frame[row.center().y as usize * crate::SIDE + 45], frame[0]);
        frame[row.top() as usize * crate::SIDE..row.bottom() as usize * crate::SIDE].to_vec()
    };
    assert!(summary("short") == summary("different"));
}

#[test]
fn checking_a_custom_url_then_saving_activates_the_same_feed() {
    use crate::{nav::Page, outdoor::Service};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
        time::{Duration, Instant},
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        for _ in 0..2 {
            let (mut client, _) = listener.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut headers = Vec::new();
            while !headers.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                client.read_exact(&mut byte).unwrap();
                headers.push(byte[0]);
            }
            assert!(headers.starts_with(b"GET /now?q=1 HTTP/1.1\r\n"));
            let body = r#"{"temperature":0}"#;
            write!(client,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let mut nav = Navigation::co2();
    nav.sync_display_time(Some(1_797_411_600));
    let mut service = Service::default();
    nav.weather.set_custom(Some(Config {
        kind: Kind::Json,
        url: format!("http://{addr}/now?q=1"),
        ..Default::default()
    }));
    nav.open_weather();
    assert!(choose(&mut nav, 6));
    assert_eq!(nav.page, Page::Weather(View::Custom));
    assert!(row(&mut nav, 2));
    assert!(row(&mut nav, 4));
    let start = Instant::now();
    for i in 0..300 {
        service.update(&mut nav, start + Duration::from_secs(i));
        if nav.weather.state == State::Passed {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(nav.weather.state == State::Passed);
    assert_eq!(nav.weather.current().kind, Kind::Off);
    assert!(!nav.outdoor_ready());
    assert!(row(&mut nav, 5));
    assert!(service.update(&mut nav, Instant::now()));
    assert_eq!(nav.weather.current().kind, Kind::Json);
    nav.page = Page::Summary;
    for i in 0..300 {
        service.update(&mut nav, start + Duration::from_secs(400 + i));
        if nav.outdoor_ready() {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(nav.outdoor_ready());
    worker.join().unwrap();
}
