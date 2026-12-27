//! Place selection backed by display.json.
pub(crate) mod lists;
mod online;
mod search;
use crate::input::geometry::Area;
#[cfg(test)]
use crate::nav::BACK;
use crate::wifi::KeyboardKey;
use crate::{
    app::App,
    datetime::ZONES,
    locale::{Key, Locale},
    motion::Motion,
    nav::{Contact, Page},
    settings::{self, LIST, PITCH},
    touch::Pointer,
};
pub(crate) use lists::city_line;
use lists::LocationAction;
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
    pub(crate) fn list(self) -> Area {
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

#[derive(Default)]
pub struct Editor {
    pub(crate) scroll: f32,
    pub(crate) online_enabled: bool,
    pub(crate) order: Vec<usize>,
    show_saved_city: bool,
    pub(crate) stock_city: Option<String>,
    pub(crate) check_zone: bool,
    from_weather: bool,
    pub(crate) search: Search,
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

    pub(crate) fn visual_scroll(&self) -> f32 {
        self.motion.visual(self.scroll).round()
    }

    pub fn animating(&self) -> bool {
        self.motion.animating()
    }

    pub(crate) fn cancel(&mut self) {
        self.search.keyboard.cancel();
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

    pub(crate) fn max_scroll(&self, view: View) -> f32 {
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

    fn tick(&mut self, view: View, now: Duration) -> bool {
        self.motion.now = now;
        let Some(scroll) = self.motion.coast(self.max_scroll(view)) else {
            return false;
        };
        self.scroll = scroll;
        true
    }
}

impl App {
    /// Only a manually chosen Qingping city is a preference. Its numeric
    /// ID is not a GeoNames ID. Never infer a city from a clock zone alone.
    pub fn prefill_guide_city(&mut self, ini: &str) {
        let prefs = &mut self.screen.prefs;
        if !prefs.setup_pending || prefs.location.key().is_some() {
            return;
        }
        let (mut location, mut manual, mut name, mut zone) = (false, false, "", "");
        for line in ini.lines().map(str::trim) {
            if line.starts_with('[') {
                location = line == "[location]";
            } else if location {
                if let Some((key, value)) = line.split_once('=') {
                    match key.trim() {
                        "is_auto" => manual = matches!(value.trim(), "false" | "0"),
                        "city_name_us" => name = value.trim(),
                        "timezone" => zone = value.trim(),
                        _ => (),
                    }
                }
            }
        }
        if !manual || !selection::valid_name(name) {
            return;
        }
        let city = search::folded(name);
        if catalogue().any(|i| {
            let (id, label, _) = ZONES[i];
            id == zone && search::folded(Locale::En.text(label)) == city
        }) {
            prefs.location = Selection::from_key(zone);
        } else {
            // Preserve the name for explicit search without sending it on boot.
            self.editors.location.stock_city = Some(name.to_owned());
        }
    }

    pub(crate) fn pick_weather_city(&mut self) {
        self.editors.location.from_weather = true;
        self.editors.location.open(&self.screen.prefs);
        self.navigation.page = Page::Location(View::List);
    }

    pub fn location_tick(&mut self, now: Duration) -> bool {
        let Page::Location(view @ (View::List | View::Results)) = self.navigation.page else {
            return false;
        };
        self.editors.location.tick(view, now)
            || (view == View::Results && self.editors.location.searching())
    }

    pub fn location_input(&mut self, view: View, event: Pointer, now: Duration) -> bool {
        let shortcut = self.settings_shortcut();
        let e = &mut self.editors.location;
        let point = match event {
            Pointer::Cancel => {
                e.cancel();
                return true;
            }
            Pointer::Down(point) => {
                let stopped = e.motion.down(now, e.scroll);
                e.contact = Some(Contact::new(
                    point,
                    e.scroll,
                    stopped && point.inside(view.list()),
                ));
                if view == View::Search {
                    return e.search.keyboard.preview(Some((point, point)));
                }
                return stopped;
            }
            Pointer::Move(point) | Pointer::Up(point) => point,
        };
        let Some(mut contact) = e.contact.take() else {
            return false;
        };
        let start = contact.start;
        contact.track(
            point,
            matches!(view, View::List | View::Results) && start.inside(view.list()),
            8.,
        );
        let released = matches!(event, Pointer::Up(_));
        if !released {
            e.contact = Some(contact);
        }
        let preview_changed = view == View::Search
            && e.search
                .keyboard
                .preview((!released && !contact.dragged).then_some((start, point)));
        if contact.scrolling {
            e.scroll = e.motion.scroll_list(
                now,
                contact.scroll - (point.y - start.y),
                e.max_scroll(view),
                released,
                false,
            );
            return true;
        }
        if !released {
            return preview_changed;
        }
        if let Some(target) = shortcut.filter(|_| contact.hits_shortcut(point)) {
            e.cancel();
            e.from_weather = false;
            self.follow_settings_shortcut(target);
            return true;
        }
        if contact.back(self.navigation.page, point) {
            e.cancel();
            let page = match view {
                View::Main if self.screen.prefs.setup_pending => {
                    self.open_wifi();
                    self.navigation.step_back(self.navigation.page);
                    return true;
                }
                View::Main => {
                    self.navigation.go_back(Page::Menu);
                    return true;
                }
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
            self.navigation.step_back(page);
            return true;
        }
        if contact.dragged || contact.stopped {
            return preview_changed;
        }
        let prefs = &mut self.screen.prefs;
        match view {
            View::Main if prefs.setup_pending => {
                if settings::hit(3, start, point) {
                    e.from_weather = false;
                    e.open(prefs);
                    if let Some(name) = e.stock_city.as_deref() {
                        e.search = Search::new(prefs.locale, self.editors.english_input);
                        e.search.keyboard.preset(name, 64);
                        self.navigation.page = Page::Location(View::Search);
                    } else {
                        self.navigation.page = Page::Location(View::List);
                    }
                } else if settings::hit(4, start, point) {
                    self.open_zone_picker();
                } else if settings::footer_tapped(start, point) {
                    self.finish_guide();
                } else {
                    return false;
                }
            }
            View::Main => {
                let Some(action) = self.location_list().tap(start, point).copied() else {
                    return false;
                };
                let (e, prefs) = (&mut self.editors.location, &mut self.screen.prefs);
                match action {
                    LocationAction::Places => {
                        e.from_weather = false;
                        e.open(prefs);
                        self.navigation.page = Page::Location(View::List);
                    }
                    LocationAction::Weather => self.open_weather(),
                    LocationAction::Clear => prefs.location = Selection::default(),
                }
            }
            View::List if settings::hit(0, start, point) => {
                e.show_saved_city = false;
                e.search = Search::new(prefs.locale, self.editors.english_input);
                self.navigation.page = Page::Location(View::Search);
            }
            View::Search => {
                let key = self.type_key(start, point);
                let e = &mut self.editors.location;
                match key {
                    Some(KeyboardKey::Submit) => {
                        if e.search.valid() {
                            let locale = self.screen.prefs.locale;
                            let local = e.search.matches(locale, &mut e.order);
                            if !local && !e.online_enabled {
                                return true;
                            }
                            e.sort(locale);
                            e.scroll = 0.;
                            if e.online_enabled {
                                e.search.empty = false;
                                e.submit_query(locale);
                            }
                            self.navigation.page = Page::Location(View::Results);
                        }
                    }
                    Some(key) => e.search.typed(key),
                    None => return preview_changed,
                }
            }
            View::List | View::Results => {
                let tapped = self.city_list(view, self.editors.location.scroll);
                let Some(&row) = tapped.tap(start, point) else {
                    return false;
                };
                let (e, prefs) = (&mut self.editors.location, &mut self.screen.prefs);
                let previous = prefs.location;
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
                if prefs.setup_pending && previous != prefs.location {
                    e.stock_city = None;
                    let zone = ZONES.iter().position(|z| Some(z.0) == prefs.location.key());
                    e.check_zone = zone.is_none();
                    if let Some(index) = zone {
                        prefs.clock.select(index);
                    }
                }
                e.search = Search::default();
                if std::mem::take(&mut e.from_weather) {
                    self.finish_weather_city(true);
                } else {
                    self.navigation.step_back(Page::Location(View::Main));
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests;

#[test]
fn opening_a_named_city_never_highlights_its_zone_capital() {
    let mut nav = App::co2();
    let city = Selection::named("Europe/Moscow", 500096, "Рязань").unwrap();
    nav.screen.prefs.location = city;
    nav.navigation.page = Page::Location(View::Main);
    for row in [0, 1] {
        let point = settings::row(row).center();
        nav.input(Pointer::Down(point.into()));
        assert!(nav.input(Pointer::Up(point.into())));
        if row == 0 {
            assert!(nav.editors.location.show_saved_city);
            assert_eq!(nav.editors.location.scroll, 0.);
            assert!(nav.editors.location.place_at(0).is_none());
            assert!(nav.editors.location.place_at(1).is_some());
        }
    }
    assert_eq!(nav.navigation.page, Page::Location(View::Main));
    assert_eq!(nav.screen.prefs.location, city);
}
