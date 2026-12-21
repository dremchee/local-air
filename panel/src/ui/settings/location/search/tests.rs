use super::*;
use crate::input::geometry::point;
use crate::{touch::Pointer, wifi::KeyboardKey::*};

fn tap(n: &mut App, p: impl Into<crate::input::geometry::Point>) {
    let p = p.into();
    n.input(Pointer::Down(p));
    n.input(Pointer::Up(p));
}

fn key(n: &App, target: KeyboardKey) -> Pos2 {
    let mut center = None;
    n.editors.location.search.keyboard.layout(|k, r| {
        if k == target {
            center = Some(r.center());
        }
    });
    center.expect("key missing").into()
}

fn type_key(n: &mut App, target: KeyboardKey) {
    let p = key(n, target);
    tap(n, p);
}

fn panel(locale: Locale) -> App {
    let mut n = App::co2();
    n.screen.prefs.locale = locale;
    n.screen.prefs.location = Selection::from_key("Australia/Adelaide");
    n.navigation.page = Page::Location(View::Main);
    tap(&mut n, settings::row(0).center());
    assert_eq!(n.navigation.page, Page::Location(View::List));
    tap(&mut n, settings::row(0).center());
    assert_eq!(n.navigation.page, Page::Location(View::Search));
    n
}

#[test]
fn search_selects_one_saved_key_without_changing_time_zone() {
    let mut n = panel(Locale::Ru);
    let old = n.screen.prefs;
    for c in "моск".chars() {
        type_key(&mut n, Char(c));
    }
    assert_eq!(n.editors.location.search.keyboard.text(), "моск");
    type_key(&mut n, Submit);
    assert_eq!(n.navigation.page, Page::Location(View::Results));
    assert_eq!(n.editors.location.max_scroll(View::Results), 0.);
    assert_eq!(n.editors.location.place_at(0).unwrap().0, "Europe/Moscow");
    assert_eq!(n.editors.location.place_at(1), None);
    tap(&mut n, settings::row(1).center());
    assert_eq!(n.navigation.page, Page::Location(View::Results));
    assert_eq!(old.location, n.screen.prefs.location);
    tap(&mut n, settings::row(0).center());
    assert_eq!(n.navigation.page, Page::Location(View::Main));
    assert!(n.editors.location.search.keyboard.text().is_empty());
    assert_eq!(n.screen.prefs.location.key(), Some("Europe/Moscow"));
    assert_eq!(n.screen.prefs.clock, old.clock);
    assert!(n.editors.datetime.pending.is_none());
    let serialized = serde_json::to_string(&n.screen.prefs.location).unwrap();
    assert_eq!(serialized, r#""Europe/Moscow""#);
    assert_eq!(
        serde_json::from_str::<Selection>(&serialized).unwrap(),
        n.screen.prefs.location
    );
}

#[test]
fn no_results_edit_back_and_cancel_leave_selection_untouched() {
    let mut n = panel(Locale::Ru);
    let old = n.screen.prefs.location;
    type_key(&mut n, Space);
    assert!(!n.editors.location.search.valid());
    type_key(&mut n, Submit);
    assert!(!n.editors.location.search.empty);
    type_key(&mut n, Language);
    assert!(n.editors.english_input);
    let p = key(&n, Char('x'));
    assert!(n.input(Pointer::Down(p.into())));
    assert!(n.editors.location.search.keyboard.pressed.is_some());
    assert!(n.input(Pointer::Cancel));
    assert!(n.editors.location.search.keyboard.pressed.is_none());
    n.input(Pointer::Up(p.into()));
    assert_eq!(n.editors.location.search.keyboard.text(), " ");
    n.input(Pointer::Down(p.into()));
    n.input(Pointer::Move(point(680., p.y)));
    n.input(Pointer::Up(point(680., p.y)));
    assert_eq!(n.navigation.page, Page::Location(View::Search));
    assert_eq!(n.editors.location.search.keyboard.text(), " ");
    for c in "mosx".chars() {
        type_key(&mut n, Char(c));
    }
    type_key(&mut n, Submit);
    assert_eq!(n.navigation.page, Page::Location(View::Search));
    assert!(n.editors.location.search.empty);
    type_key(&mut n, Delete);
    assert!(!n.editors.location.search.empty);
    type_key(&mut n, Submit);
    assert_eq!(n.navigation.page, Page::Location(View::Results));
    tap(&mut n, BACK.center());
    assert_eq!(n.editors.location.search.keyboard.text(), " mos");
    tap(&mut n, BACK.center());
    assert_eq!(n.navigation.page, Page::Location(View::List));
    tap(&mut n, BACK.center());
    assert_eq!(n.navigation.page, Page::Location(View::Main));
    assert!(n.editors.location.search.keyboard.text().is_empty());
    assert_eq!(n.screen.prefs.location, old);
    tap(&mut n, settings::row(0).center());
    assert_eq!(n.editors.location.order.len(), catalogue().count());
}

#[test]
fn localized_or_english_full_name_finds_every_entry_and_normalizes_punctuation() {
    for locale in Locale::ALL {
        let mut s = Search::new(locale, false);
        let mut order = Vec::new();
        for index in catalogue() {
            let key = ZONES[index].1;
            for name in [locale.text(key), Locale::En.text(key)] {
                s.keyboard.preset(&name.to_uppercase(), 64);
                assert!(s.matches(locale, &mut order), "{locale:?} {name}");
                assert!(order.contains(&index), "{locale:?} {name}");
            }
        }
    }
    for (locale, query, expected) in [
        (Locale::Ru, " нью ЙОРК ", "America/New_York"),
        (Locale::En, "bogota", "America/Bogota"),
        (Locale::Fr, "pekin", "Asia/Shanghai"),
        (Locale::ZhHant, "AdELaiDe", "Australia/Adelaide"),
    ] {
        let mut n = panel(locale);
        n.editors.location.search.keyboard.preset(query, 64);
        type_key(&mut n, Submit);
        assert_eq!(n.editors.location.order.len(), 1);
        assert_eq!(n.editors.location.place_at(0).unwrap().0, expected);
    }
}

#[test]
fn filtered_scroll_is_bounded_and_back_keeps_keyboard_without_momentum() {
    let mut n = panel(Locale::En);
    type_key(&mut n, Char('a'));
    type_key(&mut n, Submit);
    let limit = n.editors.location.max_scroll(View::Results);
    assert!(limit > 0. && limit < catalogue().count() as f32 * PITCH);
    n.editors.location.scroll = limit - 1.;
    n.input_at(Pointer::Down(point(150., 600.)), Duration::from_millis(10));
    n.input_at(Pointer::Up(point(150., 180.)), Duration::from_millis(60));
    assert_eq!(n.editors.location.scroll, limit);
    tap(&mut n, BACK.center());
    assert!(!n.editors.location.animating());
    assert_eq!(n.editors.location.search.keyboard.text(), "a");
    type_key(&mut n, Submit);
    assert_eq!(n.editors.location.scroll, 0.);
}

fn online_panel() -> App {
    let mut n = panel(Locale::Ru);
    tap(&mut n, BACK.center());
    n.editors.location.enable_online(true);
    tap(&mut n, settings::row(0).center());
    assert_eq!(n.navigation.page, Page::Location(View::Search));
    type_key(&mut n, Space);
    type_key(&mut n, Submit);
    assert!(n.editors.location.take_query().is_none());
    for c in "рязань".chars() {
        type_key(&mut n, Char(c));
    }
    assert!(n.editors.location.take_query().is_none());
    n
}

#[test]
fn loader_animates_until_response_and_never_covers_local_results() {
    use crate::{Preview, SIDE};
    let mut ui = Preview::new().unwrap();
    let mut first = vec![[0; 4]; SIDE * SIDE];
    let mut second = first.clone();
    for local in [false, true] {
        ui.app = online_panel();
        if local {
            ui.app.editors.location.search.keyboard.preset("Москва", 64);
        }
        type_key(&mut ui.app, Submit);
        let ticket = ui.app.editors.location.take_query().unwrap().0;
        assert!(ui.app.tick_ui(Duration::from_millis(100)));
        ui.render(&mut first).unwrap();
        assert!(ui.app.tick_ui(Duration::from_millis(340)));
        ui.render(&mut second).unwrap();
        let mut changed = 0;
        for (i, (a, b)) in first.iter().zip(&second).enumerate() {
            if a != b {
                let (x, y) = (i % SIDE, i / SIDE);
                if local {
                    assert!(x > 600 && y < 110, "changed over list at {x},{y}");
                } else {
                    assert!(
                        x.abs_diff(360) < 60 && y.abs_diff(360) < 60,
                        "off center at {x},{y}"
                    );
                }
                changed += 1;
            }
        }
        assert!(changed > 100);
        if local {
            tap(&mut ui.app, settings::row(0).center());
            assert_eq!(ui.app.screen.prefs.location.key(), Some("Europe/Moscow"));
            assert!(!ui.app.editors.location.finish_query(ticket, None));
        } else {
            assert!(ui
                .app
                .editors
                .location
                .finish_query(ticket, Some(&serde_json::json!({"places":[]}))));
            assert!(!ui.app.tick_ui(Duration::from_millis(480)));
            tap(&mut ui.app, BACK.center());
            assert_eq!(ui.app.navigation.page, Page::Location(View::Search));
            assert_eq!(
                ui.app.editors.location.search.keyboard.text().trim(),
                "рязань"
            );
        }
        // The text caret blinks on the editor after leaving empty results.
        assert_eq!(ui.app.tick_ui(Duration::from_millis(600)), !local);
        assert!(!ui.app.tick_ui(Duration::from_millis(650)));
    }
}

#[test]
fn online_submit_select_restore_and_clear() {
    let mut n = online_panel();
    let clock = n.screen.prefs.clock;
    type_key(&mut n, Submit);
    assert_eq!(n.navigation.page, Page::Location(View::Results));
    let (ticket, name, lang) = n.editors.location.take_query().unwrap();
    assert_eq!((name.as_str(), lang), ("рязань", "ru"));
    assert!(n.editors.location.take_query().is_none());
    assert!(n.editors.location.searching());
    let results = serde_json::json!({"places":[
        {"id":1, "name":"Рязань","zone":"Europe/Moscow","country":"RU"},
        {"id":500096,"name":"Рязань","zone":"Europe/Moscow","country":"RU","region":"Рязанская область"}
    ]});
    let row = settings::row(1).center();
    n.input(Pointer::Down(row.into()));
    assert!(n.editors.location.finish_query(ticket, Some(&results)));
    n.input(Pointer::Up(row.into()));
    assert_eq!(n.navigation.page, Page::Location(View::Results));
    assert!(!n.editors.location.finish_query(ticket, None));
    let rows = &n.editors.location.search.online.as_ref().unwrap().results;
    assert_eq!(rows[0].detail, "RU");
    assert_eq!(rows[1].detail, "Рязанская область, RU");
    tap(&mut n, row);
    assert_eq!(n.navigation.page, Page::Location(View::Main));
    let city = n.screen.prefs.location;
    assert_eq!(city.key(), Some("Europe/Moscow"));
    assert_eq!(city.place_id(), Some(500096));
    assert_eq!(city.label(Locale::En), "Рязань");
    assert_eq!(n.screen.prefs.clock, clock);
    let saved = serde_json::to_string(&city).unwrap();
    assert_eq!(saved, r#""geo:500096:Europe/Moscow:Рязань""#);
    assert_eq!(serde_json::from_str::<Selection>(&saved).unwrap(), city);
    tap(&mut n, settings::row(2).center());
    assert_eq!(n.screen.prefs.location, Selection::default());
}

#[test]
fn online_back_edit_retry_and_late_reply() {
    let mut n = online_panel();
    let old = n.screen.prefs.location;
    type_key(&mut n, Submit);
    let first = n.editors.location.take_query().unwrap().0;
    tap(&mut n, BACK.center());
    assert_eq!(n.editors.location.search.keyboard.text(), " рязань");
    type_key(&mut n, Delete);
    type_key(&mut n, Submit);
    let (second, name, _) = n.editors.location.take_query().unwrap();
    assert_eq!(name, "рязан");
    assert!(!n.editors.location.finish_query(first, None));
    assert!(n.editors.location.finish_query(second, None));
    assert_eq!(
        n.editors.location.search.online.as_ref().unwrap().status,
        Some(Key::LocationLookupFailed)
    );
    tap(&mut n, BACK.center());
    type_key(&mut n, Submit);
    let third = n.editors.location.take_query().unwrap().0;
    assert!(n
        .editors
        .location
        .finish_query(third, Some(&serde_json::json!({"places":[]}))));
    assert_eq!(
        n.editors.location.search.online.as_ref().unwrap().status,
        Some(Key::LocationNoResults)
    );
    tap(&mut n, BACK.center());
    type_key(&mut n, Submit);
    let last = n.editors.location.take_query().unwrap().0;
    tap(&mut n, BACK.center());
    tap(&mut n, BACK.center());
    assert!(!n.editors.location.finish_query(last, None));
    assert_eq!(n.screen.prefs.location, old);
    assert!(n.editors.location.search.keyboard.text().is_empty());
    tap(&mut n, settings::row(0).center());
    type_key(&mut n, Char('м'));
    assert!(n.editors.location.take_query().is_none());
    assert!(n.editors.location.search.online.is_none());
}

#[test]
fn catalogue_stays_available_pending_failed_or_disabled() {
    for state in ["pending", "failed", "disabled", "empty"] {
        let mut n = panel(Locale::En);
        n.editors.location.enable_online(true);
        n.editors.location.search.keyboard.preset("Moscow", 64);
        type_key(&mut n, Submit);
        let ticket = n.editors.location.take_query().unwrap().0;
        match state {
            "failed" => assert!(n.editors.location.finish_query(ticket, None)),
            "disabled" => n.editors.location.enable_online(false),
            "empty" => assert!(n
                .editors
                .location
                .finish_query(ticket, Some(&serde_json::json!({"places":[]})))),
            _ => {}
        }
        tap(&mut n, settings::row(0).center());
        assert_eq!(
            n.screen.prefs.location,
            Selection::from_key("Europe/Moscow")
        );
        assert!(!n.editors.location.finish_query(ticket, None));
    }
}

#[test]
fn merge_catalogue_and_remote_preserves_coordinates_and_rejects_stale_tap() {
    let mut n = panel(Locale::Ru);
    n.editors.location.enable_online(true);
    n.editors.location.search.keyboard.preset("мос", 64);
    type_key(&mut n, Submit);
    let ticket = n.editors.location.take_query().unwrap().0;
    let city = serde_json::json!({"id":1,"name":"Moscow","zone":"Europe/Moscow","country":"RU","latitude":55.75,"longitude":37.62});
    let results = serde_json::json!({"places":[city, city,
        {"id":2,"name":"Московский","zone":"Europe/Moscow","country":"RU"}
    ]});
    let row = settings::row(0).center();
    n.input(Pointer::Down(row.into()));
    assert!(n.editors.location.finish_query(ticket, Some(&results)));
    n.input(Pointer::Up(row.into()));
    assert_eq!(n.navigation.page, Page::Location(View::Results));
    assert_eq!(
        n.editors.location.online_at(1).unwrap().city.place_id(),
        Some(2)
    );
    assert!(n.editors.location.online_at(2).is_none());
    tap(&mut n, row);
    assert_eq!(n.screen.prefs.location.place_id(), Some(1));
    assert_eq!(n.screen.prefs.location.coordinates(), Some((55.75, 37.62)));
}
