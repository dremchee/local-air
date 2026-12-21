use super::*;
use crate::input::geometry::point;
use crate::nav::BACK;

fn tap(nav: &mut App, p: Point) -> bool {
    nav.input(Pointer::Down(p));
    nav.input(Pointer::Up(p))
}

fn row(nav: &mut App, i: usize) -> bool {
    tap(nav, settings::row(i).center().into())
}

fn choose(nav: &mut App, index: usize) -> bool {
    assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
    let mut target = Point::from(settings::row(index).center());
    if target.y - nav.editors.weather.scroll >= LIST.bottom() {
        nav.input(Pointer::Down(point(250., 620.)));
        nav.input(Pointer::Up(point(250., 320.)));
    }
    target.y -= nav.editors.weather.scroll;
    tap(nav, target)
}

#[test]
fn source_list_coasts_and_preserves_both_scroll_positions() {
    let ms = Duration::from_millis;
    let mut nav = App::default();
    nav.navigation.scroll = 80.;
    nav.open_weather();
    assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
    nav.input_at(Pointer::Down(point(200., 620.)), ms(10));
    assert!(nav.input_at(Pointer::Move(point(200., 580.)), ms(60)));
    assert!(nav.input_at(Pointer::Up(point(200., 555.)), ms(90)));
    let released = nav.editors.weather.scroll;
    assert!(nav.editors.weather.animating());
    assert!(nav.weather_tick(ms(110)));
    assert!(nav.editors.weather.scroll > released);
    let stop = point(220., 180.);
    nav.input_at(Pointer::Down(stop), ms(120));
    assert!(!nav.input_at(Pointer::Up(stop), ms(130)));
    assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
    assert!(!nav.weather_tick(ms(200)));
    let before = nav.editors.weather.scroll;
    nav.input_at(Pointer::Down(point(200., 620.)), ms(210));
    nav.input_at(Pointer::Move(point(200., 320.)), ms(250));
    assert_eq!(nav.editors.weather.scroll, MAX_SCROLL);
    assert!(nav.input_at(Pointer::Cancel, ms(270)));
    assert_eq!(nav.editors.weather.scroll, before);
    assert!(choose(&mut nav, BUILTIN.len()));
    let selected_scroll = nav.editors.weather.scroll;
    assert_eq!(nav.navigation.page, Page::Weather(View::Main));
    assert_eq!(nav.editors.weather.draft.kind, Kind::Json);
    assert_eq!(nav.editors.weather.current().kind, Kind::Off);
    nav.input(Pointer::Down(point(120., 250.)));
    assert!(nav.input(Pointer::Up(point(360., 255.))));
    assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
    assert_eq!(nav.editors.weather.scroll, selected_scroll);
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(
        nav.navigation.page,
        Page::Location(crate::location::View::Main)
    );
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(nav.navigation.page, Page::Menu);
    assert_eq!(nav.navigation.scroll, 80.);
}

fn row_icon(frame: &[crate::Pixel], top: f32) -> Vec<crate::Pixel> {
    frame
        .as_chunks::<{ crate::SIDE }>()
        .0
        .iter()
        .skip(top as usize + 20)
        .take(40)
        .flat_map(|line| line[620..670].iter().copied())
        .collect()
}

#[test]
fn active_custom_format_is_checked_in_both_lists_and_named_in_location() {
    use crate::{
        locale::{Key, Locale},
        ui::Preview,
        SIDE,
    };
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.open_weather();
    ui.render(&mut frame).unwrap();
    let check = row_icon(&frame, settings::top(0));
    for (kind, key) in [
        (Kind::Local, Key::WeatherLocal),
        (Kind::Json, Key::WeatherJson),
    ] {
        ui.app.editors.weather.load(Config {
            kind,
            url: "http://192.168.1.1/data".into(),
            ..Default::default()
        });
        ui.app.open_weather();
        ui.app.editors.weather.scroll = MAX_SCROLL;
        ui.render(&mut frame).unwrap();
        assert!(row_icon(&frame, settings::top(BUILTIN.len()) - MAX_SCROLL) == check);
        assert!(choose(&mut ui.app, BUILTIN.len()));
        assert_eq!(ui.app.navigation.page, Page::Weather(View::Main));
        assert_eq!(ui.app.editors.weather.draft.kind, kind);
        // One custom slot: the other format is replaced.
        assert_eq!(ui.app.editors.weather.profiles().len(), 1);
        for locale in Locale::ALL {
            assert_eq!(
                ui.app.editors.weather.source_label(locale),
                locale.text(key)
            );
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
        let mut nav = App::default();
        let city = crate::location::Selection::named("Europe/Moscow", 500096, "Рязань")
            .unwrap()
            .with_coordinates(54.62696, 39.70415)
            .unwrap();
        nav.screen.prefs.location = city;
        nav.open_weather();
        assert!(choose(&mut nav, index));
        assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
        let (ticket, cfg) = nav.editors.weather.take_check().unwrap();
        assert_eq!(cfg.kind, kind);
        assert!(cfg.url.is_empty() && cfg.query.is_empty() && cfg.label.is_empty());
        if kind != Kind::OpenMeteoDirect {
            assert!(cfg.named_for(city).unwrap().contains("54.62"));
        }
        assert!(!choose(&mut nav, index));
        assert!(nav.editors.weather.take_check().is_none());
        assert!(nav.weather_tick(Duration::from_millis(250)));
        assert!(nav.editors.weather.checked(ticket, true));
        assert!(nav.editors.weather.take_save().unwrap() == cfg);
        assert_eq!(nav.editors.weather.current().kind, Kind::Off);
        nav.weather_saved(true);
        assert_eq!(nav.editors.weather.current().kind, kind);
        assert!(!nav.weather_tick(Duration::from_millis(500)));
        assert!(choose(&mut nav, index));
        assert!(nav.editors.weather.take_check().is_none());
        assert!(nav.editors.weather.take_save().is_none());
        assert!(choose(&mut nav, 0));
        assert_eq!(nav.editors.weather.take_save().unwrap().kind, Kind::Off);
        nav.weather_saved(true);
        assert_eq!(nav.editors.weather.current().kind, Kind::Off);
    }
}

fn keyed(kind: Kind, key: &str) -> Config {
    Config {
        kind,
        api_key: key.into(),
        ..Default::default()
    }
}

#[test]
fn api_keys_come_from_the_web_and_stay_with_their_provider() {
    let mut nav = App::default();
    let n = &mut nav;
    n.screen.prefs.locale = crate::locale::Locale::Ru;
    n.screen.prefs.location = crate::location::Selection::named("Europe/Moscow", 500096, "Рязань")
        .unwrap()
        .with_coordinates(54.62696, 39.70415)
        .unwrap();
    n.open_weather();
    assert!(choose(n, 4));
    assert_eq!(n.navigation.page, Page::Weather(View::Main));
    assert!(n.editors.weather.can_apply_web());
    // No key row and no keyboard: without a web profile nothing can be checked.
    assert!(!row(n, 4) && !row(n, 5));
    assert_eq!(n.navigation.page, Page::Weather(View::Main));
    let cfg = keyed(Kind::WeatherApi, "private123");
    n.editors.weather.set_profiles(vec![cfg.clone()]);
    assert!(n.editors.weather.draft == cfg);
    assert!(row(n, 4));
    let (ticket, checked) = n.editors.weather.take_check().unwrap();
    assert!(checked == cfg);
    assert!(cfg
        .named_for(n.screen.prefs.location)
        .unwrap()
        .contains("q=54.62"));
    assert!(n.editors.weather.checked(ticket, true));
    assert!(row(n, 5));
    assert!(n.editors.weather.take_save().unwrap() == cfg);
    n.weather_saved(true);
    assert_eq!(n.navigation.page, Page::Weather(View::Kind));
    assert!(choose(n, 5));
    assert_eq!(n.editors.weather.draft.kind, Kind::OpenWeather);
    assert!(n.editors.weather.draft.api_key.is_empty());
    assert!(!row(n, 4));
    assert!(tap(n, BACK.center()));

    // Switching to a keyless source keeps the stored key for a later return.
    assert!(choose(n, 3));
    let (ticket, _) = n.editors.weather.take_check().unwrap();
    assert!(n.editors.weather.checked(ticket, true));
    n.editors.weather.take_save().unwrap();
    n.weather_saved(true);
    assert_eq!(n.editors.weather.current().kind, Kind::Wttr);
    assert!(n.editors.weather.profiles() == [cfg.clone()]);
    assert!(choose(n, 4));
    assert!(n.editors.weather.draft == cfg);
    assert!(row(n, 4));
    assert!(n.editors.weather.take_check().unwrap().1 == cfg);
}

#[test]
fn json_profile_check_and_retry() {
    let mut nav = App::default();
    let n = &mut nav;
    n.open_weather();
    assert!(choose(n, BUILTIN.len()));
    assert_eq!(n.navigation.page, Page::Weather(View::Main));
    assert!(n.editors.weather.can_apply_web());
    assert!(!row(n, 5));
    assert!(!row(n, 4));
    assert!(n.editors.weather.take_check().is_none());
    assert!(!row(n, 1));
    let mut profile = Config {
        kind: Kind::Json,
        url: "https://a.org/data?a=b&c=d".into(),
        ..Default::default()
    };
    profile.fields.temperature = "now.temp".into();
    n.editors.weather.set_custom(Some(profile.clone()));
    assert!(!row(n, 5));
    assert!(row(n, 4));
    let (ticket, cfg) = n.editors.weather.take_check().unwrap();
    assert!(cfg == profile);
    assert!(!n.editors.weather.can_apply_web());
    assert!(n.editors.weather.checked(ticket, false));
    assert!(!row(n, 5));
    assert!(row(n, 4));
    let (ticket, _) = n.editors.weather.take_check().unwrap();
    assert!(n.editors.weather.checked(ticket, true));
    assert!(row(n, 5));
    assert!(n.editors.weather.take_save().unwrap() == cfg);
    n.weather_saved(false);
    assert_eq!(n.editors.weather.current().kind, Kind::Off);
    assert!(row(n, 5));
    assert!(n.editors.weather.take_save().unwrap() == cfg);
    n.weather_saved(true);
    assert_eq!(n.navigation.page, Page::Weather(View::Kind));
    assert_eq!(n.editors.weather.scroll, MAX_SCROLL);
    assert!(n.editors.weather.current() == &cfg);
}

#[test]
fn missing_city_opens_picker_then_resumes_the_chosen_provider() {
    use crate::location::View as City;
    for (index, kind) in BUILTIN.into_iter().enumerate().skip(1) {
        let mut nav = App::default();
        nav.open_weather();
        assert!(choose(&mut nav, index));
        assert_eq!(nav.navigation.page, Page::Location(City::List));
        assert_eq!(nav.screen.prefs.location.key(), None);
        assert!(nav.editors.weather.take_check().is_none());
        assert!(nav.editors.weather.take_save().is_none());
        assert!(row(&mut nav, 0));
        assert_eq!(nav.navigation.page, Page::Location(City::Search));
        assert!(tap(&mut nav, BACK.center()));
        assert!(tap(&mut nav, BACK.center()));
        assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
        assert_eq!(nav.editors.weather.current().kind, Kind::Off);
        assert_eq!(nav.screen.prefs.location.key(), None);
        assert!(choose(&mut nav, index));
        assert!(row(&mut nav, 1));
        assert!(nav.screen.prefs.location.coordinates().is_some());
        assert_eq!(nav.editors.weather.draft.kind, kind);
        if one_tap(kind) {
            assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
            assert_eq!(nav.editors.weather.take_check().unwrap().1.kind, kind);
        } else {
            assert_eq!(nav.navigation.page, Page::Weather(View::Main));
            assert!(nav.editors.weather.take_check().is_none());
        }
    }
}

#[test]
fn active_default_uses_city_change_without_duplicate_check() {
    let mut nav = App::default();
    nav.editors.weather.load(Config::initial());
    nav.open_weather();
    assert!(choose(&mut nav, 1));
    assert!(row(&mut nav, 1));
    assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
    assert!(nav.screen.prefs.location.coordinates().is_some());
    assert!(nav.editors.weather.take_check().is_none());
    assert!(nav.editors.weather.take_save().is_none());
}

#[test]
fn old_relay_survives_cancel_failure_and_changes_during_a_check() {
    let mut nav = App::default();
    nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    let old = Config {
        kind: Kind::OpenMeteo,
        url: "192.168.1.1:18088".into(),
        ..Default::default()
    };
    nav.editors.weather.load(old.clone());
    nav.open_weather();
    assert!(choose(&mut nav, 1));
    let (stale, direct) = nav.editors.weather.take_check().unwrap();
    assert_eq!(direct.kind, Kind::OpenMeteoDirect);
    assert!(direct.url.is_empty());
    assert!(tap(&mut nav, BACK.center()));
    assert!(!nav.editors.weather.checked(stale, true));
    assert!(nav.editors.weather.current() == &old);
    nav.open_weather();
    assert!(choose(&mut nav, 2));
    let (older, _) = nav.editors.weather.take_check().unwrap();
    assert!(choose(&mut nav, 1));
    let (ticket, _) = nav.editors.weather.take_check().unwrap();
    assert!(!nav.editors.weather.checked(older, true));
    assert!(nav.editors.weather.checked(ticket, false));
    assert!(nav.editors.weather.take_save().is_none());
    assert!(nav.editors.weather.current() == &old);
    assert!(choose(&mut nav, 1));
    let (ticket, _) = nav.editors.weather.take_check().unwrap();
    assert!(nav.editors.weather.checked(ticket, true));
    assert!(nav.editors.weather.take_save().unwrap() == direct);
    nav.weather_saved(false);
    assert!(nav.editors.weather.current() == &old);
    assert!(nav.editors.weather.state == State::SaveError);
}

#[test]
fn custom_source_is_set_on_the_web_and_checked_on_the_lcd() {
    let mut nav = App::default();
    nav.open_weather();
    assert!(choose(&mut nav, BUILTIN.len()));
    assert_eq!(nav.navigation.page, Page::Weather(View::Main));
    assert_eq!(nav.editors.weather.draft.kind, Kind::Json);
    assert!(nav.editors.weather.can_apply_web());
    assert!(!row(&mut nav, 4));
    let local = Config {
        kind: Kind::Local,
        url: "http://192.168.1.1:18088".into(),
        ..Default::default()
    };
    nav.editors.weather.set_profiles(vec![local.clone()]);
    assert_eq!(nav.editors.weather.draft.kind, Kind::Local);
    assert!(row(&mut nav, 4));
    assert!(nav.editors.weather.take_check().unwrap().1 == local);
    assert!(!nav.editors.weather.can_apply_web());
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(nav.navigation.page, Page::Weather(View::Kind));
    assert!(choose(&mut nav, BUILTIN.len()));
    assert!(nav.editors.weather.draft == local);
}

#[test]
fn web_sources_show_a_hint_and_never_draw_api_keys() {
    let mut ui = crate::ui::Preview::new().unwrap();
    let mut frame = vec![[0; 4]; crate::SIDE * crate::SIDE];
    let mut summary = |profiles: Vec<Config>| {
        ui.app.editors.weather = Default::default();
        ui.app.editors.weather.set_profiles(profiles);
        ui.app.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
        ui.app.open_weather();
        assert!(choose(&mut ui.app, 4));
        assert_eq!(ui.app.navigation.page, Page::Weather(View::Main));
        ui.render(&mut frame).unwrap();
        let hint = settings::row(1);
        let y = hint.center().y as usize * crate::SIDE;
        assert!(frame[y..y + crate::SIDE].iter().any(|p| *p != frame[0]));
        frame.clone()
    };
    let short = summary(vec![keyed(Kind::WeatherApi, "short")]);
    let other = summary(vec![keyed(Kind::WeatherApi, "different")]);
    assert!(short == other);
    assert!(short != summary(Vec::new()));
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
    let mut nav = App::co2();
    nav.sync_display_time(Some(1_797_411_600));
    let mut service = Service::default();
    nav.editors.weather.set_custom(Some(Config {
        kind: Kind::Json,
        url: format!("http://{addr}/now?q=1"),
        ..Default::default()
    }));
    nav.open_weather();
    assert!(choose(&mut nav, BUILTIN.len()));
    assert_eq!(nav.navigation.page, Page::Weather(View::Main));
    assert!(row(&mut nav, 4));
    let start = Instant::now();
    for i in 0..300 {
        service.update(&mut nav, start + Duration::from_secs(i));
        if nav.editors.weather.state == State::Passed {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(nav.editors.weather.state == State::Passed);
    assert_eq!(nav.editors.weather.current().kind, Kind::Off);
    assert!(!nav.outdoor_ready());
    assert!(row(&mut nav, 5));
    assert!(service.update(&mut nav, Instant::now()));
    assert_eq!(nav.editors.weather.current().kind, Kind::Json);
    nav.navigation.page = Page::Summary;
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

#[test]
fn web_sources_open_the_web_access_screen_and_return() {
    let mut nav = App::default();
    nav.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
    nav.open_weather();
    assert!(choose(&mut nav, 1));
    // Keyless sources have no browser step.
    nav.navigation.page = Page::Weather(View::Kind);
    for index in 4..=BUILTIN.len() {
        assert!(choose(&mut nav, index));
        assert_eq!(nav.navigation.page, Page::Weather(View::Main));
        let kind = nav.editors.weather.draft.kind;
        assert!(row(&mut nav, 0));
        assert_eq!(nav.navigation.page, Page::Web);
        assert!(tap(&mut nav, BACK.center()));
        assert_eq!(nav.navigation.page, Page::Weather(View::Main));
        assert_eq!(nav.editors.weather.draft.kind, kind);
        assert!(tap(&mut nav, BACK.center()));
    }
}

#[test]
fn keyed_provider_rows_replace_the_arrow_with_a_check_when_selected() {
    use crate::{locale::Locale, ui::Preview, SIDE};
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.open_weather();
    ui.render(&mut frame).unwrap();
    let check = row_icon(&frame, settings::top(0));
    ui.app
        .editors
        .weather
        .load(keyed(Kind::OpenWeather, "test1234"));
    ui.app.open_weather();
    ui.app.editors.weather.scroll = MAX_SCROLL;
    for locale in Locale::ALL {
        ui.app.screen.prefs.locale = locale;
        ui.render(&mut frame).unwrap();
        let arrow = row_icon(&frame, settings::top(BUILTIN.len()) - MAX_SCROLL);
        assert!(arrow != check);
        for (row, kind) in BUILTIN.iter().enumerate().skip(3) {
            let top = settings::top(row) - MAX_SCROLL;
            let y = top as usize;
            let detail =
                (y + 20..y + 60).any(|line| (460..615).any(|x| frame[line * SIDE + x][2] > 100));
            assert_eq!(detail, kind.keyed(), "{locale:?} {kind:?}");
            let icon = row_icon(&frame, top);
            assert_eq!(icon == check, *kind == Kind::OpenWeather);
            assert_eq!(icon == arrow, kind.keyed() && *kind != Kind::OpenWeather);
        }
    }
}
