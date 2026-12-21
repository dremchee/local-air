use super::*;
use crate::input::geometry::point;
use settings::HEIGHT;

fn tap(nav: &mut App, point: impl Into<crate::input::geometry::Point>) -> bool {
    let point = point.into();
    nav.input(Pointer::Down(point));
    nav.input(Pointer::Up(point))
}

fn list() -> App {
    let mut nav = App::default();
    nav.navigation.page = Page::Location(View::Main);
    nav.screen.prefs.locale = Locale::En;
    assert!(tap(&mut nav, settings::row(0).center()));
    assert_eq!(nav.navigation.page, Page::Location(View::List));
    nav
}

#[test]
fn city_scroll_keeps_the_search_control_above_the_fade() {
    use crate::{Preview, SIDE};
    let mut ui = Preview::new().unwrap();
    ui.app = list();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.app.editors.location.scroll = 0.;
    ui.render(&mut pixels).unwrap();
    let initial = pixels.clone();
    ui.app.editors.location.scroll = 38.;
    ui.render(&mut pixels).unwrap();
    for y in 125..195 {
        let span = y * SIDE + 60..y * SIDE + 660;
        assert!(pixels[span.clone()] == initial[span]);
    }
    let x = 420;
    assert!(pixels[211 * SIDE + x][2] > initial[0][2]);
    assert!(pixels[211 * SIDE + x][2] < pixels[258 * SIDE + x][2]);
    assert!(tap(&mut ui.app, settings::row(0).center()));
    assert_eq!(ui.app.navigation.page, Page::Location(View::Search));
}

#[test]
fn clock_city_is_only_a_suggestion_and_never_duplicated() {
    for (index, &(key, _, _)) in ZONES.iter().enumerate() {
        let mut n = App::default();
        n.screen.prefs.clock.select(index);
        n.navigation.page = Page::Location(View::Main);
        assert!(tap(&mut n, settings::row(0).center()));
        let cities = &n.editors.location.order;
        assert_eq!(cities.len(), catalogue().count());
        if catalogue().any(|i| i == index) {
            assert_eq!(n.editors.location.place_at(0).unwrap().0, key);
            assert_eq!(cities.iter().filter(|&&i| i == index).count(), 1);
        }
        assert_eq!(n.screen.prefs.location.key(), None);
        assert!(tap(&mut n, BACK.center()));
        assert_eq!(n.screen.prefs.location.key(), None);
    }
}

#[test]
fn weather_source_returns_to_location_and_clearing_city_keeps_source() {
    use crate::weather_provider::{Config, Kind};
    for online in [false, true] {
        let mut nav = App::co2();
        nav.navigation.page = Page::Location(View::Main);
        nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
        nav.editors.location.enable_online(online);
        let kind = if online { Kind::OpenMeteo } else { Kind::Local };
        nav.editors.weather.load(Config {
            kind,
            url: if online {
                "127.0.0.1:18088"
            } else {
                "http://127.0.0.1/data"
            }
            .into(),
            ..Default::default()
        });
        let prefs = nav.screen.prefs;
        let row = 1;
        assert!(tap(&mut nav, settings::row(row).center()));
        assert_eq!(
            nav.navigation.page,
            Page::Weather(settings::weather::View::Kind)
        );
        assert!(tap(&mut nav, BACK.center()));
        assert_eq!(nav.navigation.page, Page::Location(View::Main));
        assert_eq!(nav.screen.prefs, prefs);
        assert!(tap(&mut nav, settings::row(row + 1).center()));
        assert_eq!(nav.screen.prefs.location, Selection::default());
        assert_eq!(nav.editors.weather.current().kind, kind);
        assert!(tap(&mut nav, settings::row(row).center()));
        assert_eq!(
            nav.navigation.page,
            Page::Weather(settings::weather::View::Kind)
        );
    }
}

#[test]
fn localized_catalog_selects_cities_and_keeps_clock_unchanged() {
    let mut nav = list();
    let clock = nav.screen.prefs.clock;
    assert!(nav
        .editors
        .location
        .order
        .iter()
        .all(|&i| Selection::from_key(ZONES[i].0).coordinates().is_some()));
    assert!(!nav
        .editors
        .location
        .order
        .iter()
        .any(|&i| ZONES[i].0 == "Pacific/Majuro"));
    let place = Selection::from_key("Europe/Moscow");
    let place_row = |editor: &Editor| {
        (0..editor.order.len())
            .find(|&row| editor.place_at(row).unwrap().0 == place.key().unwrap())
            .unwrap()
    };
    let row = place_row(&nav.editors.location);
    nav.editors.location.scroll =
        (row as f32 * PITCH).min(nav.editors.location.max_scroll(View::List));
    let y = settings::top(row + 1) - nav.editors.location.scroll;
    assert!(tap(&mut nav, settings::at(y).center()));
    assert_eq!(nav.navigation.page, Page::Location(View::Main));
    assert_eq!(nav.screen.prefs.location, place);
    assert_eq!(place.label(Locale::En), "Moscow");
    for locale in Locale::ALL {
        assert_eq!(place.label(locale), locale.text(Key::CityMoscow));
    }
    assert!(tap(&mut nav, settings::row(0).center()));
    // A selected city returns to its normal alphabetical position.
    let row = place_row(&nav.editors.location);
    let y = settings::top(row + 1) - nav.editors.location.scroll;
    assert!((LIST.top()..=LIST.bottom() - HEIGHT).contains(&y));
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(nav.navigation.page, Page::Location(View::Main));
    assert_eq!(nav.screen.prefs.location, place);
    assert!(tap(&mut nav, settings::row(2).center()));
    assert_eq!(nav.screen.prefs.location.key(), None);
    assert_eq!(nav.screen.prefs.clock, clock);
    assert_eq!(nav.editors.datetime.pending, None);
    assert!(tap(&mut nav, BACK.center()));
    assert_eq!(nav.navigation.page, Page::Menu);
}

#[test]
fn drag_flick_and_cancel_keep_scroll_bounded_and_do_not_select() {
    let mut nav = list();
    let ms = Duration::from_millis;
    nav.input_at(Pointer::Down(point(200., 620.)), ms(10));
    assert!(nav.touching());
    assert!(nav.input_at(Pointer::Move(point(200., 420.)), ms(60)));
    assert!(nav.input_at(Pointer::Up(point(200., 320.)), ms(90)));
    assert!(!nav.touching());
    let released = nav.editors.location.scroll;
    assert_eq!(released, 300.);
    assert!(nav.location_tick(ms(140)));
    assert!(nav.editors.location.scroll > released);
    nav.input_at(Pointer::Down(point(250., 260.)), ms(150));
    assert!(!nav.input_at(Pointer::Up(point(250., 260.)), ms(180)));
    assert!(!nav.location_tick(ms(200)));
    assert_eq!(nav.screen.prefs.location.key(), None);

    let before = nav.editors.location.scroll;
    nav.input_at(Pointer::Down(point(300., 620.)), ms(220));
    assert!(nav.input_at(Pointer::Move(point(300., 360.)), ms(270)));
    assert!(nav.editors.location.scroll > before);
    assert!(nav.input_at(Pointer::Cancel, ms(280)));
    assert_eq!(nav.editors.location.scroll, before);
    assert!(!nav.touching());
    assert_eq!(nav.navigation.page, Page::Location(View::List));

    nav.editors.location.scroll = nav.editors.location.max_scroll(View::List) - 5.;
    nav.input_at(Pointer::Down(point(300., 420.)), ms(300));
    nav.input_at(Pointer::Move(point(300., 220.)), ms(340));
    nav.input_at(Pointer::Up(point(300., 180.)), ms(350));
    nav.location_tick(ms(950));
    assert_eq!(
        nav.editors.location.scroll,
        nav.editors.location.max_scroll(View::List)
    );
    let bottom = pos2(300., LIST.bottom());
    assert!(nav
        .city_list(View::List, nav.editors.location.scroll)
        .tap(bottom, bottom)
        .is_none());
    assert_eq!(nav.screen.prefs.location.key(), None);
}

#[test]
fn a_touch_after_the_last_coast_frame_stops_without_selecting() {
    let mut nav = list();
    let ms = Duration::from_millis;
    nav.input_at(Pointer::Down(point(300., 600.)), ms(10));
    nav.input_at(Pointer::Up(point(300., 400.)), ms(60));
    assert!(nav.location_tick(ms(90)));
    let visible = nav.editors.location.scroll;
    // The animation's time has expired, but no new frame has been shown.
    let point = pos2(300., 380.);
    assert!(nav.input_at(Pointer::Down(point.into()), ms(2500)));
    assert_eq!(nav.editors.location.scroll, visible);
    assert!(!nav.input_at(Pointer::Up(point.into()), ms(2530)));
    assert_eq!(nav.navigation.page, Page::Location(View::List));
    assert!(nav.screen.prefs.location.key().is_none());
}

#[test]
fn list_rejects_gaps_and_non_tap_gestures() {
    let mut nav = list();
    assert!(!tap(
        &mut nav,
        pos2(250., LIST.top() + HEIGHT + settings::GAP / 2.)
    ));
    nav.input(Pointer::Down(point(28., 160.)));
    assert!(!nav.input(Pointer::Up(point(35., 160.))));
    nav.input(Pointer::Down(point(200., 160.)));
    nav.input(Pointer::Move(point(250., 260.)));
    assert!(!nav.input(Pointer::Up(point(210., 160.))));
    assert_eq!(nav.screen.prefs.location.key(), None);
    assert_eq!(nav.navigation.page, Page::Location(View::List));
}

#[test]
fn guide_imports_only_matching_manual_cities_and_prefills_unknown_names() {
    let mut nav = App::co2();
    let stock = "[location]\nis_auto=false\ncity_name_us=Moscow\ntimezone=Europe/Moscow";
    nav.prefill_guide_city(stock);
    assert!(nav.screen.prefs.location.key().is_none());
    nav.begin_guide();
    nav.prefill_guide_city(&stock.replace("false", "true"));
    assert!(nav.screen.prefs.location.key().is_none());
    assert!(nav.editors.location.stock_city.is_none());
    nav.prefill_guide_city(stock);
    assert_eq!(
        nav.screen.prefs.location,
        Selection::from_key("Europe/Moscow")
    );

    let mut nav = App::co2();
    nav.begin_guide();
    nav.prefill_guide_city(&stock.replace("city_name_us=Moscow", "city_name_us=Ryazan"));
    nav.guide_location();
    assert!(nav.screen.prefs.location.key().is_none());
    assert!(tap(&mut nav, settings::row(3).center()));
    assert_eq!(nav.navigation.page, Page::Location(View::Search));
    assert_eq!(nav.editors.location.search.keyboard.text(), "Ryazan");
    assert!(nav.editors.location.take_query().is_none());
}

#[test]
fn guide_updates_the_zone_on_city_change_and_accepts_a_manual_override() {
    let mut nav = App::co2();
    nav.begin_guide();
    nav.guide_location();
    assert!(tap(&mut nav, settings::row(3).center()));
    assert_eq!(nav.navigation.page, Page::Location(View::List));
    let city = nav.editors.location.place_at(1).unwrap().0;
    assert!(tap(&mut nav, settings::row(2).center()));
    assert_eq!(nav.navigation.page, Page::Location(View::Main));
    assert_eq!(nav.screen.prefs.location.key(), Some(city));
    let clock = nav.screen.prefs.clock;
    assert_eq!(ZONES[clock.zone as usize].0, city);
    assert!(tap(&mut nav, settings::row(4).center()));
    assert_eq!(
        nav.navigation.page,
        Page::DateTime(crate::datetime::View::Zone)
    );
    assert!(tap(&mut nav, settings::row(0).center()));
    assert_eq!(nav.navigation.page, Page::Location(View::Main));
    assert_ne!(nav.screen.prefs.clock.zone, clock.zone);
    assert_eq!(nav.screen.prefs.clock.automatic, clock.automatic);
    assert_eq!(nav.screen.prefs.location.key(), Some(city));
}
