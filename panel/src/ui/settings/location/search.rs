//! Match the displayed place names, never the zone IDs. Some zone IDs
//! name a different city in the same time zone (e.g. Beijing → Shanghai).
use super::*;
use crate::{
    keyboard::Layout,
    wifi::{Keyboard, KeyboardKey},
};

#[derive(Default)]
pub(super) struct Search {
    pub keyboard: Keyboard,
    pub empty: bool,
    pub online: Option<online::Lookup>,
}

// Fold the diacritics in the catalogue so English input can find Bogotá.
// Ignore separators to match both «Нью-Йорк» and «нью йорк».
pub(super) fn folded(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ё' => 'е',
            other => other,
        })
        .collect()
}

impl Search {
    pub fn valid(&self) -> bool {
        self.keyboard.text().chars().any(char::is_alphanumeric)
    }

    pub fn new(locale: Locale, english: bool) -> Self {
        let mut search = Self::default();
        search.keyboard.configure(locale, english);
        search
    }

    pub fn input(&mut self, key: KeyboardKey, english: &mut bool) {
        self.keyboard.press(key, 64);
        if key == KeyboardKey::Language {
            *english = self.keyboard.language == Layout::En;
        }
        if matches!(
            key,
            KeyboardKey::Char(_) | KeyboardKey::Delete | KeyboardKey::Space
        ) {
            self.empty = false;
        }
    }

    pub fn matches(&mut self, locale: Locale, order: &mut Vec<usize>) -> bool {
        let query = folded(self.keyboard.text());
        if query.is_empty() {
            return false;
        }
        order.clear();
        // Keep English as a fallback for every locale, including the two
        // Chinese interfaces, where the on-screen keyboard is Latin.
        order.extend(catalogue().filter(|&i| {
            let key = ZONES[i].1;
            folded(locale.text(key)).contains(&query)
                || (locale != Locale::En && folded(Locale::En.text(key)).contains(&query))
        }));
        self.empty = order.is_empty();
        !self.empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{touch::Pointer, wifi::KeyboardKey::*};

    fn tap(n: &mut Navigation, p: Pos2) {
        n.input(Pointer::Down(p));
        n.input(Pointer::Up(p));
    }

    fn key(n: &Navigation, target: KeyboardKey) -> Pos2 {
        let mut center = None;
        n.location.search.keyboard.layout(|k, r| {
            if k == target {
                center = Some(r.center());
            }
        });
        center.expect("key missing")
    }

    fn type_key(n: &mut Navigation, target: KeyboardKey) {
        let p = key(n, target);
        tap(n, p);
    }

    fn panel(locale: Locale) -> Navigation {
        let mut n = Navigation::co2();
        n.screen.prefs.locale = locale;
        n.screen.prefs.location = Selection::from_key("Australia/Adelaide");
        n.page = Page::Location(View::Main);
        tap(&mut n, settings::row(0).center());
        assert_eq!(n.page, Page::Location(View::List));
        tap(&mut n, settings::row(0).center());
        assert_eq!(n.page, Page::Location(View::Search));
        n
    }

    #[test]
    fn search_selects_one_saved_key_without_changing_time_zone() {
        let mut n = panel(Locale::Ru);
        let old = n.screen.prefs;
        for c in "моск".chars() {
            type_key(&mut n, Char(c));
        }
        assert_eq!(n.location.search.keyboard.text(), "моск");
        type_key(&mut n, Submit);
        assert_eq!(n.page, Page::Location(View::Results));
        assert_eq!(n.location.max_scroll(View::Results), 0.);
        assert_eq!(n.location.place_at(0).unwrap().0, "Europe/Moscow");
        assert_eq!(n.location.place_at(1), None);
        tap(&mut n, settings::row(1).center());
        assert_eq!(n.page, Page::Location(View::Results));
        assert_eq!(old.location, n.screen.prefs.location);
        tap(&mut n, settings::row(0).center());
        assert_eq!(n.page, Page::Location(View::Main));
        assert!(n.location.search.keyboard.text().is_empty());
        assert_eq!(n.screen.prefs.location.key(), Some("Europe/Moscow"));
        assert_eq!(n.screen.prefs.clock, old.clock);
        assert!(n.datetime.pending.is_none());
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
        assert!(!n.location.search.valid());
        type_key(&mut n, Submit);
        assert!(!n.location.search.empty);
        type_key(&mut n, Language);
        assert!(n.english_input);
        let p = key(&n, Char('x'));
        assert!(n.input(Pointer::Down(p)));
        assert!(n.location.search.keyboard.pressed.is_some());
        assert!(n.input(Pointer::Cancel));
        assert!(n.location.search.keyboard.pressed.is_none());
        n.input(Pointer::Up(p));
        assert_eq!(n.location.search.keyboard.text(), " ");
        n.input(Pointer::Down(p));
        n.input(Pointer::Move(pos2(680., p.y)));
        n.input(Pointer::Up(pos2(680., p.y)));
        assert_eq!(n.page, Page::Location(View::Search));
        assert_eq!(n.location.search.keyboard.text(), " ");
        for c in "mosx".chars() {
            type_key(&mut n, Char(c));
        }
        type_key(&mut n, Submit);
        assert_eq!(n.page, Page::Location(View::Search));
        assert!(n.location.search.empty);
        type_key(&mut n, Delete);
        assert!(!n.location.search.empty);
        type_key(&mut n, Submit);
        assert_eq!(n.page, Page::Location(View::Results));
        tap(&mut n, BACK.center());
        assert_eq!(n.location.search.keyboard.text(), " mos");
        tap(&mut n, BACK.center());
        assert_eq!(n.page, Page::Location(View::List));
        tap(&mut n, BACK.center());
        assert_eq!(n.page, Page::Location(View::Main));
        assert!(n.location.search.keyboard.text().is_empty());
        assert_eq!(n.screen.prefs.location, old);
        tap(&mut n, settings::row(0).center());
        assert_eq!(n.location.order.len(), catalogue().count());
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
            n.location.search.keyboard.preset(query, 64);
            type_key(&mut n, Submit);
            assert_eq!(n.location.order.len(), 1);
            assert_eq!(n.location.place_at(0).unwrap().0, expected);
        }
    }

    #[test]
    fn filtered_scroll_is_bounded_and_back_keeps_keyboard_without_momentum() {
        let mut n = panel(Locale::En);
        type_key(&mut n, Char('a'));
        type_key(&mut n, Submit);
        let limit = n.location.max_scroll(View::Results);
        assert!(limit > 0. && limit < catalogue().count() as f32 * PITCH);
        n.location.scroll = limit - 1.;
        n.input_at(Pointer::Down(pos2(150., 600.)), Duration::from_millis(10));
        n.input_at(Pointer::Up(pos2(150., 180.)), Duration::from_millis(60));
        assert_eq!(n.location.scroll, limit);
        tap(&mut n, BACK.center());
        assert!(!n.location.animating());
        assert_eq!(n.location.search.keyboard.text(), "a");
        type_key(&mut n, Submit);
        assert_eq!(n.location.scroll, 0.);
    }

    fn online_panel() -> Navigation {
        let mut n = panel(Locale::Ru);
        tap(&mut n, BACK.center());
        n.location.enable_online(true);
        tap(&mut n, settings::row(0).center());
        assert_eq!(n.page, Page::Location(View::Search));
        type_key(&mut n, Space);
        type_key(&mut n, Submit);
        assert!(n.location.take_query().is_none());
        for c in "рязань".chars() {
            type_key(&mut n, Char(c));
        }
        assert!(n.location.take_query().is_none());
        n
    }

    #[test]
    fn loader_animates_until_response_and_never_covers_local_results() {
        use crate::{Egui, SIDE};
        let mut ui = Egui::new().unwrap();
        let mut first = vec![[0; 4]; SIDE * SIDE];
        let mut second = first.clone();
        for local in [false, true] {
            ui.nav = online_panel();
            if local {
                ui.nav.location.search.keyboard.preset("Москва", 64);
            }
            type_key(&mut ui.nav, Submit);
            let ticket = ui.nav.location.take_query().unwrap().0;
            assert!(ui.nav.tick_ui(Duration::from_millis(100)));
            ui.render(&mut first).unwrap();
            assert!(ui.nav.tick_ui(Duration::from_millis(340)));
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
                tap(&mut ui.nav, settings::row(0).center());
                assert_eq!(ui.nav.screen.prefs.location.key(), Some("Europe/Moscow"));
                assert!(!ui.nav.location.finish_query(ticket, None));
            } else {
                assert!(ui
                    .nav
                    .location
                    .finish_query(ticket, Some(&serde_json::json!({"places":[]}))));
                assert!(!ui.nav.tick_ui(Duration::from_millis(480)));
                tap(&mut ui.nav, BACK.center());
                assert_eq!(ui.nav.page, Page::Location(View::Search));
                assert_eq!(ui.nav.location.search.keyboard.text().trim(), "рязань");
            }
            assert!(!ui.nav.tick_ui(Duration::from_millis(600)));
        }
    }

    #[test]
    fn online_submit_select_restore_and_clear() {
        let mut n = online_panel();
        let clock = n.screen.prefs.clock;
        type_key(&mut n, Submit);
        assert_eq!(n.page, Page::Location(View::Results));
        let (ticket, name, lang) = n.location.take_query().unwrap();
        assert_eq!((name.as_str(), lang), ("рязань", "ru"));
        assert!(n.location.take_query().is_none());
        assert!(n.location.searching());
        let results = serde_json::json!({"places":[
            {"id":1, "name":"Рязань","zone":"Europe/Moscow","country":"RU"},
            {"id":500096,"name":"Рязань","zone":"Europe/Moscow","country":"RU","region":"Рязанская область"}
        ]});
        let row = settings::row(1).center();
        n.input(Pointer::Down(row));
        assert!(n.location.finish_query(ticket, Some(&results)));
        n.input(Pointer::Up(row));
        assert_eq!(n.page, Page::Location(View::Results));
        assert!(!n.location.finish_query(ticket, None));
        let rows = &n.location.search.online.as_ref().unwrap().results;
        assert_eq!(rows[0].detail, "RU");
        assert_eq!(rows[1].detail, "Рязанская область, RU");
        tap(&mut n, row);
        assert_eq!(n.page, Page::Location(View::Main));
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
        let first = n.location.take_query().unwrap().0;
        tap(&mut n, BACK.center());
        assert_eq!(n.location.search.keyboard.text(), " рязань");
        type_key(&mut n, Delete);
        type_key(&mut n, Submit);
        let (second, name, _) = n.location.take_query().unwrap();
        assert_eq!(name, "рязан");
        assert!(!n.location.finish_query(first, None));
        assert!(n.location.finish_query(second, None));
        assert_eq!(
            n.location.search.online.as_ref().unwrap().status,
            Some(Key::LocationLookupFailed)
        );
        tap(&mut n, BACK.center());
        type_key(&mut n, Submit);
        let third = n.location.take_query().unwrap().0;
        assert!(n
            .location
            .finish_query(third, Some(&serde_json::json!({"places":[]}))));
        assert_eq!(
            n.location.search.online.as_ref().unwrap().status,
            Some(Key::LocationNoResults)
        );
        tap(&mut n, BACK.center());
        type_key(&mut n, Submit);
        let last = n.location.take_query().unwrap().0;
        tap(&mut n, BACK.center());
        tap(&mut n, BACK.center());
        assert!(!n.location.finish_query(last, None));
        assert_eq!(n.screen.prefs.location, old);
        assert!(n.location.search.keyboard.text().is_empty());
        tap(&mut n, settings::row(0).center());
        type_key(&mut n, Char('м'));
        assert!(n.location.take_query().is_none());
        assert!(n.location.search.online.is_none());
    }

    #[test]
    fn catalogue_stays_available_pending_failed_or_disabled() {
        for state in ["pending", "failed", "disabled", "empty"] {
            let mut n = panel(Locale::En);
            n.location.enable_online(true);
            n.location.search.keyboard.preset("Moscow", 64);
            type_key(&mut n, Submit);
            let ticket = n.location.take_query().unwrap().0;
            match state {
                "failed" => assert!(n.location.finish_query(ticket, None)),
                "disabled" => n.location.enable_online(false),
                "empty" => assert!(n
                    .location
                    .finish_query(ticket, Some(&serde_json::json!({"places":[]})))),
                _ => {}
            }
            tap(&mut n, settings::row(0).center());
            assert_eq!(
                n.screen.prefs.location,
                Selection::from_key("Europe/Moscow")
            );
            assert!(!n.location.finish_query(ticket, None));
        }
    }

    #[test]
    fn merge_catalogue_and_remote_preserves_coordinates_and_rejects_stale_tap() {
        let mut n = panel(Locale::Ru);
        n.location.enable_online(true);
        n.location.search.keyboard.preset("мос", 64);
        type_key(&mut n, Submit);
        let ticket = n.location.take_query().unwrap().0;
        let city = serde_json::json!({"id":1,"name":"Moscow","zone":"Europe/Moscow","country":"RU","latitude":55.75,"longitude":37.62});
        let results = serde_json::json!({"places":[city, city,
            {"id":2,"name":"Московский","zone":"Europe/Moscow","country":"RU"}
        ]});
        let row = settings::row(0).center();
        n.input(Pointer::Down(row));
        assert!(n.location.finish_query(ticket, Some(&results)));
        n.input(Pointer::Up(row));
        assert_eq!(n.page, Page::Location(View::Results));
        assert_eq!(n.location.online_at(1).unwrap().city.place_id(), Some(2));
        assert!(n.location.online_at(2).is_none());
        tap(&mut n, row);
        assert_eq!(n.screen.prefs.location.place_id(), Some(1));
        assert_eq!(n.screen.prefs.location.coordinates(), Some((55.75, 37.62)));
    }
}
