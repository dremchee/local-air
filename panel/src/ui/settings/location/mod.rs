//! Place selection backed by display.json.
mod online;
mod search;
mod view;
use crate::wifi::KeyboardKey;
use crate::{
    datetime::ZONES,
    locale::{Key, Locale},
    motion::Motion,
    nav::{Navigation, Page},
    settings::{self, LIST, PITCH},
    touch::Pointer,
};
use egui::{pos2, Pos2, Rect};
use search::Search;
use std::time::Duration;

mod selection;
pub use selection::Selection;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Main,
    List,
    Search,
    Results,
}

impl View {
    fn list(self) -> Rect {
        let mut list = LIST;
        if self == Self::List {
            list.min.y += PITCH;
        }
        list
    }
}

pub(crate) fn catalogue() -> impl Iterator<Item = usize> {
    ZONES
        .iter()
        .enumerate()
        .filter_map(|(i, &(_, key, _))| selection::catalogue_coordinates(key).map(|_| i))
}

const BACK: Rect = Rect::from_min_max(pos2(0., 0.), pos2(120., 120.));

#[derive(Clone, Copy)]
struct Contact {
    start: Pos2,
    scroll: f32,
    stopped: bool,
    dragged: bool,
    scrolling: bool,
}

#[derive(Default)]
pub struct Editor {
    pub(crate) scroll: f32,
    online_enabled: bool,
    order: Vec<usize>,
    show_saved_city: bool,
    from_weather: bool,
    search: Search,
    contact: Option<Contact>,
    motion: Motion,
}

impl Editor {
    pub fn enable_online(&mut self, enabled: bool) {
        if enabled != self.online_enabled {
            self.cancel();
            self.online_enabled = enabled;
            self.search.empty = false;
            if !enabled {
                if let Some(lookup) = &mut self.search.online {
                    *lookup = Default::default();
                    lookup.status = Some(Key::LocationLookupFailed);
                    self.scroll = self.scroll.min(self.max_scroll(View::Results));
                }
            }
        }
    }

    pub fn touching(&self) -> bool {
        self.contact.is_some()
    }

    pub fn animating(&self) -> bool {
        self.motion.animating()
    }

    pub(crate) fn cancel(&mut self) {
        self.search.keyboard.pressed = None;
        if let Some(contact) = self.contact.take() {
            self.scroll = contact.scroll;
        }
        self.motion.cancel();
    }

    fn open(&mut self, prefs: &crate::screen::Preferences) {
        let locale = prefs.locale;
        let selection = prefs.location;
        self.cancel();
        self.order.clear();
        self.order.extend(catalogue());
        self.sort(locale);
        // Suggest one known city for the clock zone. Never commit a guess.
        if selection.key().is_none() {
            if let Some(i) = self
                .order
                .iter()
                .position(|&n| n == prefs.clock.zone as usize)
            {
                self.order[..=i].rotate_right(1);
            }
        }
        // A named city is not the capital of its time zone. Show it first.
        self.show_saved_city = selection.place_id().is_some();
        if self.show_saved_city {
            self.scroll = 0.;
            self.order.retain(|&i| {
                let (zone, key, _) = ZONES[i];
                Some(zone) != selection.key()
                    || !Locale::ALL.into_iter().any(|l| {
                        search::folded(l.text(key)) == search::folded(selection.label(locale))
                    })
            });
            return;
        }
        self.scroll = self
            .order
            .iter()
            .position(|&index| Some(ZONES[index].0) == selection.key())
            .map_or(0., |row| {
                ((row as f32 - 2.) * PITCH).clamp(0., self.max_scroll(View::List))
            });
    }

    fn sort(&mut self, locale: Locale) {
        self.order
            .sort_by_cached_key(|&index| locale.text(ZONES[index].1).to_lowercase());
    }

    fn max_scroll(&self, view: View) -> f32 {
        let rows = usize::from(self.show_saved_city)
            + self.order.len()
            + self
                .search
                .online
                .as_ref()
                .map_or(0, |online| online.extra_rows);
        (rows as f32 * PITCH - view.list().height()).max(0.)
    }

    pub(crate) fn place_at(&self, row: usize) -> Option<(&'static str, Key)> {
        ZONES
            .get(
                *self
                    .order
                    .get(row.checked_sub(usize::from(self.show_saved_city))?)?,
            )
            .map(|&(key, label, _)| (key, label))
    }

    fn row_at(&self, view: View, pos: Pos2) -> Option<usize> {
        let list = view.list();
        if !list.contains(pos) {
            return None;
        }
        settings::list_index(pos, self.scroll - (list.top() - LIST.top()))
    }

    fn tick(&mut self, view: View, now: Duration) -> bool {
        self.motion.now = now;
        let Some(scroll) = self.motion.coast(self.max_scroll(view)) else {
            return false;
        };
        self.scroll = scroll;
        true
    }
}

impl Navigation {
    pub(crate) fn pick_weather_city(&mut self) {
        self.location.from_weather = true;
        self.location.open(&self.screen.prefs);
        self.page = Page::Location(View::List);
    }

    pub fn location_tick(&mut self, now: Duration) -> bool {
        let Page::Location(view @ (View::List | View::Results)) = self.page else {
            return false;
        };
        self.location.tick(view, now) || (view == View::Results && self.location.searching())
    }

    pub fn location_input(&mut self, view: View, event: Pointer, now: Duration) -> bool {
        let e = &mut self.location;
        let point = match event {
            Pointer::Cancel => {
                e.cancel();
                return true;
            }
            Pointer::Down(point) => {
                let changed = e.tick(view, now);
                let stopped = e.motion.down(now, e.scroll);
                e.contact = Some(Contact {
                    start: point,
                    scroll: e.scroll,
                    stopped: stopped && view.list().contains(point),
                    dragged: false,
                    scrolling: false,
                });
                if view == View::Search {
                    return e.search.keyboard.preview(Some((point, point)));
                }
                return changed;
            }
            Pointer::Move(point) | Pointer::Up(point) => point,
        };
        let Some(mut contact) = e.contact.take() else {
            return false;
        };
        let start = contact.start;
        let delta = point - start;
        if matches!(view, View::List | View::Results)
            && !contact.dragged
            && view.list().contains(start)
            && delta.y.abs() >= 8.
            && delta.y.abs() > delta.x.abs()
        {
            contact.scrolling = true;
        }
        contact.dragged |= contact.scrolling || delta.x.abs().max(delta.y.abs()) >= 20.;
        let released = matches!(event, Pointer::Up(_));
        if !released {
            e.contact = Some(contact);
        }
        let preview_changed = view == View::Search
            && e.search
                .keyboard
                .preview((!released && !contact.dragged).then_some((start, point)));
        if contact.scrolling {
            e.scroll = (contact.scroll - delta.y).clamp(0., e.max_scroll(view));
            e.motion.flick(now, e.scroll, released, false);
            return true;
        }
        if !released {
            return preview_changed;
        }
        let hit = |rect: Rect| rect.contains(start) && rect.contains(point);
        if (contact.dragged
            && delta.x > 100.
            && delta.x > delta.y.abs()
            && (view != View::Search || start.y < 274.))
            || (!contact.dragged && hit(BACK))
        {
            e.cancel();
            self.page = match view {
                View::Main => Page::Menu,
                View::List if std::mem::take(&mut e.from_weather) => {
                    self.finish_weather_city(false);
                    return true;
                }
                View::List => Page::Location(View::Main),
                View::Results => {
                    e.search.online = None;
                    Page::Location(View::Search)
                }
                View::Search => {
                    e.search = Search::default();
                    e.open(&self.screen.prefs);
                    Page::Location(View::List)
                }
            };
            return true;
        }
        if contact.dragged || contact.stopped {
            return preview_changed;
        }
        let prefs = &mut self.screen.prefs;
        match view {
            View::Main if settings::hit(0, start, point) => {
                e.from_weather = false;
                e.open(prefs);
                self.page = Page::Location(View::List);
            }
            View::List if settings::hit(0, start, point) => {
                e.show_saved_city = false;
                e.search = Search::new(prefs.locale, self.english_input);
                self.page = Page::Location(View::Search);
            }
            View::Main if settings::hit(1, start, point) => self.open_weather(),
            View::Main if prefs.location.key().is_some() && settings::hit(2, start, point) => {
                prefs.location = Selection::default();
            }
            View::Search => match e.search.keyboard.hit(start, point) {
                Some(KeyboardKey::Submit) => {
                    if e.search.valid() {
                        let local = e.search.matches(prefs.locale, &mut e.order);
                        if !local && !e.online_enabled {
                            return true;
                        }
                        e.sort(prefs.locale);
                        e.scroll = 0.;
                        if e.online_enabled {
                            e.search.empty = false;
                            e.submit_query(prefs.locale);
                        }
                        self.page = Page::Location(View::Results);
                    }
                }
                Some(key) => e.search.input(key, &mut self.english_input),
                None => return preview_changed,
            },
            View::List | View::Results => {
                let Some(row) = e
                    .row_at(view, start)
                    .filter(|&row| e.row_at(view, point) == Some(row))
                else {
                    return false;
                };
                prefs.location = if e.show_saved_city && row == 0 {
                    prefs.location
                } else if let Some(place) = e.online_at(row) {
                    place.city
                } else {
                    let Some((key, _)) = e.place_at(row) else {
                        return false;
                    };
                    Selection::from_key(key)
                };
                e.search = Search::default();
                if std::mem::take(&mut e.from_weather) {
                    self.finish_weather_city(true);
                } else {
                    self.page = Page::Location(View::Main);
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use settings::HEIGHT;

    fn tap(nav: &mut Navigation, point: Pos2) -> bool {
        nav.input(Pointer::Down(point));
        nav.input(Pointer::Up(point))
    }

    fn list() -> Navigation {
        let mut nav = Navigation::default();
        nav.page = Page::Location(View::Main);
        nav.screen.prefs.locale = Locale::En;
        assert!(tap(&mut nav, settings::row(0).center()));
        assert_eq!(nav.page, Page::Location(View::List));
        nav
    }

    #[test]
    fn city_scroll_keeps_the_search_control_above_the_fade() {
        use crate::{Egui, SIDE};
        let mut ui = Egui::new().unwrap();
        ui.nav = list();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.nav.location.scroll = 0.;
        ui.render(&mut pixels).unwrap();
        let initial = pixels.clone();
        ui.nav.location.scroll = 38.;
        ui.render(&mut pixels).unwrap();
        for y in 125..195 {
            let span = y * SIDE + 60..y * SIDE + 660;
            assert!(pixels[span.clone()] == initial[span]);
        }
        let x = 420;
        assert!(pixels[211 * SIDE + x][2] > initial[0][2]);
        assert!(pixels[211 * SIDE + x][2] < pixels[258 * SIDE + x][2]);
        assert!(tap(&mut ui.nav, settings::row(0).center()));
        assert_eq!(ui.nav.page, Page::Location(View::Search));
    }

    #[test]
    fn clock_city_is_only_a_suggestion_and_never_duplicated() {
        for (index, &(key, _, _)) in ZONES.iter().enumerate() {
            let mut n = Navigation::default();
            n.screen.prefs.clock.select(index);
            n.page = Page::Location(View::Main);
            assert!(tap(&mut n, settings::row(0).center()));
            let cities = &n.location.order;
            assert_eq!(cities.len(), catalogue().count());
            if catalogue().any(|i| i == index) {
                assert_eq!(n.location.place_at(0).unwrap().0, key);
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
            let mut nav = Navigation::co2();
            nav.page = Page::Location(View::Main);
            nav.screen.prefs.location = Selection::from_key("Europe/Moscow");
            nav.location.enable_online(online);
            let kind = if online { Kind::OpenMeteo } else { Kind::Local };
            nav.weather.load(Config {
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
            assert_eq!(nav.page, Page::Weather(settings::weather::View::Kind));
            assert!(tap(&mut nav, BACK.center()));
            assert_eq!(nav.page, Page::Location(View::Main));
            assert_eq!(nav.screen.prefs, prefs);
            assert!(tap(&mut nav, settings::row(row + 1).center()));
            assert_eq!(nav.screen.prefs.location, Selection::default());
            assert_eq!(nav.weather.current().kind, kind);
            assert!(tap(&mut nav, settings::row(row).center()));
            assert_eq!(nav.page, Page::Weather(settings::weather::View::Kind));
        }
    }

    #[test]
    fn localized_catalog_selects_cities_and_keeps_clock_unchanged() {
        let mut nav = list();
        let clock = nav.screen.prefs.clock;
        assert!(nav
            .location
            .order
            .iter()
            .all(|&i| Selection::from_key(ZONES[i].0).coordinates().is_some()));
        assert!(!nav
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
        let row = place_row(&nav.location);
        nav.location.scroll = (row as f32 * PITCH).min(nav.location.max_scroll(View::List));
        let y = settings::top(row + 1) - nav.location.scroll;
        assert!(tap(&mut nav, settings::at(y).center()));
        assert_eq!(nav.page, Page::Location(View::Main));
        assert_eq!(nav.screen.prefs.location, place);
        assert_eq!(place.label(Locale::En), "Moscow");
        for locale in Locale::ALL {
            assert_eq!(place.label(locale), locale.text(Key::CityMoscow));
        }
        assert!(tap(&mut nav, settings::row(0).center()));
        // A selected city returns to its normal alphabetical position.
        let row = place_row(&nav.location);
        let y = settings::top(row + 1) - nav.location.scroll;
        assert!((LIST.top()..=LIST.bottom() - HEIGHT).contains(&y));
        assert!(tap(&mut nav, BACK.center()));
        assert_eq!(nav.page, Page::Location(View::Main));
        assert_eq!(nav.screen.prefs.location, place);
        assert!(tap(&mut nav, settings::row(2).center()));
        assert_eq!(nav.screen.prefs.location.key(), None);
        assert_eq!(nav.screen.prefs.clock, clock);
        assert_eq!(nav.datetime.pending, None);
        assert!(tap(&mut nav, BACK.center()));
        assert_eq!(nav.page, Page::Menu);
    }

    #[test]
    fn drag_flick_and_cancel_keep_scroll_bounded_and_do_not_select() {
        let mut nav = list();
        let ms = Duration::from_millis;
        nav.input_at(Pointer::Down(pos2(200., 620.)), ms(10));
        assert!(nav.touching());
        assert!(nav.input_at(Pointer::Move(pos2(200., 420.)), ms(60)));
        assert!(nav.input_at(Pointer::Up(pos2(200., 320.)), ms(90)));
        assert!(!nav.touching());
        let released = nav.location.scroll;
        assert_eq!(released, 300.);
        assert!(nav.location_tick(ms(140)));
        assert!(nav.location.scroll > released);
        nav.input_at(Pointer::Down(pos2(250., 260.)), ms(150));
        assert!(!nav.input_at(Pointer::Up(pos2(250., 260.)), ms(180)));
        assert!(!nav.location_tick(ms(200)));
        assert_eq!(nav.screen.prefs.location.key(), None);

        let before = nav.location.scroll;
        nav.input_at(Pointer::Down(pos2(300., 620.)), ms(220));
        assert!(nav.input_at(Pointer::Move(pos2(300., 360.)), ms(270)));
        assert!(nav.location.scroll > before);
        assert!(nav.input_at(Pointer::Cancel, ms(280)));
        assert_eq!(nav.location.scroll, before);
        assert!(!nav.touching());
        assert_eq!(nav.page, Page::Location(View::List));

        nav.location.scroll = nav.location.max_scroll(View::List) - 5.;
        nav.input_at(Pointer::Down(pos2(300., 420.)), ms(300));
        nav.input_at(Pointer::Move(pos2(300., 220.)), ms(340));
        nav.input_at(Pointer::Up(pos2(300., 180.)), ms(350));
        nav.location_tick(ms(950));
        assert_eq!(nav.location.scroll, nav.location.max_scroll(View::List));
        assert!(nav
            .location
            .row_at(View::List, pos2(300., LIST.bottom()))
            .is_none());
        assert_eq!(nav.screen.prefs.location.key(), None);
    }

    #[test]
    fn list_rejects_gaps_and_non_tap_gestures() {
        let mut nav = list();
        assert!(!tap(
            &mut nav,
            pos2(250., LIST.top() + HEIGHT + settings::GAP / 2.)
        ));
        nav.input(Pointer::Down(pos2(28., 160.)));
        assert!(!nav.input(Pointer::Up(pos2(35., 160.))));
        nav.input(Pointer::Down(pos2(200., 160.)));
        nav.input(Pointer::Move(pos2(250., 260.)));
        assert!(!nav.input(Pointer::Up(pos2(210., 160.))));
        assert_eq!(nav.screen.prefs.location.key(), None);
        assert_eq!(nav.page, Page::Location(View::List));
    }
}

#[test]
fn opening_a_named_city_never_highlights_its_zone_capital() {
    let mut nav = Navigation::co2();
    let city = Selection::named("Europe/Moscow", 500096, "Рязань").unwrap();
    nav.screen.prefs.location = city;
    nav.page = Page::Location(View::Main);
    for row in [0, 1] {
        let point = settings::row(row).center();
        nav.input(Pointer::Down(point));
        assert!(nav.input(Pointer::Up(point)));
        if row == 0 {
            assert!(nav.location.show_saved_city);
            assert_eq!(nav.location.scroll, 0.);
            assert!(nav.location.place_at(0).is_none());
            assert!(nav.location.place_at(1).is_some());
        }
    }
    assert_eq!(nav.page, Page::Location(View::Main));
    assert_eq!(nav.screen.prefs.location, city);
}
