//! Draft weather settings. Only an explicit check can authorize this draft for saving.
//! URLs and API keys are entered in the web interface; the LCD only selects saved profiles.
#[cfg(test)]
mod tests;

use crate::input::geometry::Point;
use crate::{
    app::App,
    locale::{Key, Locale},
    motion::Motion,
    nav::{Contact, Page},
    settings::{self, LIST},
    touch::Pointer,
    weather_provider::{source, Config, Kind, BUILTIN},
};
use air_ui::widget::list::{Item, Line, List};
use std::time::Duration;

/// What a tap on the provider list picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Source(Kind),
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Main,
    Kind,
}

// Legacy relay profiles keep running until the user saves a tested replacement.
// Open-Meteo always opens the direct editor, including for an old profile.
pub(crate) fn list_kind(kind: Kind) -> Kind {
    if kind == Kind::OpenMeteo {
        Kind::OpenMeteoDirect
    } else {
        kind
    }
}

fn one_tap(kind: Kind) -> bool {
    matches!(kind, Kind::OpenMeteoDirect | Kind::MetNorway | Kind::Wttr)
}

pub(crate) const MAX_SCROLL: f32 = settings::top(BUILTIN.len() + 1) - LIST.max.y;

#[derive(Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    Idle,
    Checking(u64),
    Passed,
    Failed,
    Invalid,
    Saving,
    SaveError,
}

#[derive(Default)]
pub struct Editor {
    saved: Config,
    profiles: Vec<Config>,
    pub(crate) draft: Config,
    contact: Option<Contact>,
    pub(crate) scroll: f32,
    pub(crate) motion: Motion,
    serial: u64,
    pub(crate) state: State,
    check: Option<(u64, Config)>,
    save: Option<Config>,
    // The browser chose the draft: saving it must not open the LCD page.
    web: bool,
}

impl Editor {
    pub(crate) fn source_label(&self, locale: crate::locale::Locale) -> &'static str {
        crate::weather_provider::source(self.current().kind, locale)
    }

    pub fn current(&self) -> &Config {
        &self.saved
    }
    pub fn load(&mut self, config: Config) {
        self.remember(&config);
        self.saved = config;
        self.reset();
    }

    fn remember(&mut self, config: &Config) {
        if config.kind.web() && config.valid() {
            self.profiles.retain(|p| !p.same_slot(config));
            self.profiles.push(config.clone());
        }
    }

    /// The saved web profile for a source, if the web interface has configured one.
    pub(crate) fn profile(&self, kind: Kind) -> Option<&Config> {
        self.profiles.iter().find(|p| p.kind == kind)
    }

    pub(crate) fn custom(&self) -> Option<&Config> {
        self.profile(Kind::Json)
    }

    /// The configured custom source, or JSON when the web has set up none.
    fn custom_kind(&self) -> Kind {
        self.profiles
            .iter()
            .map(|p| p.kind)
            .find(|k| k.custom())
            .unwrap_or(Kind::Json)
    }

    pub(crate) fn profiles(&self) -> &[Config] {
        &self.profiles
    }

    pub(crate) fn set_profiles(&mut self, profiles: Vec<Config>) {
        self.profiles.clear();
        for p in &profiles {
            self.remember(p);
        }
        if self.draft.kind.custom() {
            self.select(self.custom_kind());
        } else if self.draft.kind.web() {
            self.select(self.draft.kind);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_custom(&mut self, custom: Option<Config>) {
        let mut profiles: Vec<_> = self
            .profiles
            .iter()
            .filter(|p| p.kind != Kind::Json)
            .cloned()
            .collect();
        profiles.extend(custom.filter(|c| c.kind == Kind::Json));
        self.set_profiles(profiles);
    }

    /// Whether a provider's row shows the check in progress, and the error
    /// it shows instead of its detail.
    pub(crate) fn row_state(&self, k: Kind) -> (bool, Option<Key>) {
        let kind = self.draft.kind;
        let pending = k == kind && matches!(self.state, State::Checking(_) | State::Saving);
        let error = match self.state {
            State::SaveError if k == kind => Some(Key::SaveError),
            State::Failed | State::Invalid if k == kind => Some(Key::ForecastError),
            _ => None,
        };
        (pending, error)
    }

    /// The provider list, scrolled by `offset`: the built-in providers, then
    /// the custom one.
    pub(crate) fn kinds(&self, locale: Locale, offset: f32) -> List<'static, Pick> {
        let mut items: Vec<_> = BUILTIN
            .into_iter()
            .map(|k| {
                let (pending, error) = self.row_state(k);
                let detail = if k.keyed() && !pending && error.is_none() {
                    locale.text(if self.profile(k).is_some() {
                        Key::WeatherKeySaved
                    } else {
                        Key::WeatherKeyRequired
                    })
                } else {
                    ""
                };
                let line = Line::Choice {
                    name: source(k, locale).into(),
                    detail,
                    chosen: k == list_kind(self.current().kind) && !pending,
                };
                Item::new(line, Pick::Source(k))
            })
            .collect();
        let name = locale.text(Key::WeatherCustom);
        let custom = if self.current().kind.custom() {
            Line::Choice {
                name: name.into(),
                detail: "",
                chosen: true,
            }
        } else {
            Line::Link {
                name,
                value: String::new(),
            }
        };
        items.push(Item::new(custom, Pick::Custom));
        List::new(settings::LIST_ROWS, items).scrolled(LIST, offset)
    }

    fn select(&mut self, kind: Kind) {
        let profile = if kind.web() {
            self.profile(kind)
        } else {
            (kind == self.saved.kind).then_some(&self.saved)
        };
        self.draft = profile.cloned().unwrap_or_else(|| Config {
            kind,
            ..Default::default()
        });
        self.web = false;
        // Keep legacy queries on disk until a replacement profile has passed its check.
        self.draft.query.clear();
        self.draft.label.clear();
        self.check = None;
        self.state = State::Idle;
    }

    pub(crate) fn can_check(&self, city: crate::location::Selection) -> bool {
        self.draft.kind != Kind::Off
            && (!self.draft.follows_city() || city.coordinates().is_some())
            && (!self.draft.kind.web() || self.profile(self.draft.kind).is_some())
            && !matches!(self.state, State::Checking(_) | State::Saving)
    }

    fn reset(&mut self) {
        self.cancel();
        self.select(list_kind(self.saved.kind));
        self.save = None;
    }

    pub fn touching(&self) -> bool {
        self.contact.is_some()
    }

    pub fn can_apply_web(&self) -> bool {
        self.draft.kind.web() && !matches!(self.state, State::Checking(_) | State::Saving)
    }

    pub fn animating(&self) -> bool {
        self.motion.animating()
    }

    fn tick(&mut self, now: Duration) -> bool {
        self.motion.now = now;
        let Some(scroll) = self.motion.coast(MAX_SCROLL) else {
            return false;
        };
        self.scroll = scroll;
        true
    }

    pub fn cancel(&mut self) {
        if let Some(contact) = self.contact.take() {
            self.scroll = contact.scroll;
        }
        self.motion.cancel();
    }

    fn start_check(&mut self) {
        if self.draft.valid() {
            self.serial = self.serial.wrapping_add(1);
            self.check = Some((self.serial, self.draft.clone()));
            self.state = State::Checking(self.serial);
        } else {
            self.state = State::Invalid;
        }
    }

    fn save_draft(&mut self) {
        self.save = Some(self.draft.clone());
        self.state = State::Saving;
    }

    pub fn take_check(&mut self) -> Option<(u64, Config)> {
        self.check.take()
    }

    pub fn checked(&mut self, ticket: u64, ok: bool) -> bool {
        if self.state != State::Checking(ticket) {
            return false;
        }
        if ok && one_tap(self.draft.kind) {
            self.save_draft();
        } else {
            self.state = if ok { State::Passed } else { State::Failed };
        }
        true
    }

    pub(crate) fn can_save(&self) -> bool {
        self.state != State::Saving
            && (self.draft.kind == Kind::Off
                || matches!(self.state, State::Passed | State::SaveError))
    }

    pub fn take_save(&mut self) -> Option<Config> {
        self.save.take()
    }

    /// A keyless source chosen in the browser: the same check and save as a
    /// tap in the LCD list. Returns false if nothing needs to change.
    pub(crate) fn web_choose(&mut self, kind: Kind) -> bool {
        if list_kind(self.saved.kind) == kind && self.saved.kind == kind {
            return false;
        }
        self.select(kind);
        self.web = true;
        if kind == Kind::Off {
            self.save_draft();
        } else {
            self.start_check();
        }
        true
    }

    /// The outcome of `web_choose`: None while pending, Err if the LCD moved on.
    pub(crate) fn web_outcome(&self, kind: Kind) -> Result<Option<bool>, ()> {
        if self.saved.kind == kind && !matches!(self.state, State::Checking(_) | State::Saving) {
            return Ok(Some(true));
        }
        if self.draft.kind != kind {
            return Err(());
        }
        Ok(match self.state {
            State::Checking(_) | State::Saving => None,
            State::Failed | State::Invalid | State::SaveError => Some(false),
            State::Idle | State::Passed => return Err(()),
        })
    }

    pub(crate) fn busy(&self) -> bool {
        matches!(self.state, State::Checking(_) | State::Saving)
    }

    fn tap(
        &mut self,
        view: View,
        city: crate::location::Selection,
        locale: Locale,
        start: Point,
        point: Point,
    ) -> Option<View> {
        let row = |i| settings::hit(i, start, point);
        let kind = self.draft.kind;
        let pick = |e: &Self| e.kinds(locale, e.scroll).tap(start, point).copied();
        match view {
            View::Main if row(4) && self.can_check(city) => {
                self.start_check();
                Some(view)
            }
            View::Main if settings::footer_tapped(start, point) && self.can_save() => {
                self.save_draft();
                Some(view)
            }
            View::Kind => {
                let choice = match pick(self)? {
                    Pick::Custom => {
                        self.select(self.custom_kind());
                        return Some(View::Main);
                    }
                    Pick::Source(kind) => kind,
                };
                if choice == kind && matches!(self.state, State::Checking(_)) {
                    return None;
                }
                self.select(choice);
                if choice == Kind::Off {
                    if self.saved.kind != Kind::Off {
                        self.save_draft();
                    }
                } else if one_tap(choice) {
                    if city.coordinates().is_some() && self.draft != self.saved {
                        self.start_check();
                    }
                } else {
                    return Some(View::Main);
                }
                Some(View::Kind)
            }
            _ => None,
        }
    }
}

impl App {
    pub fn open_weather(&mut self) {
        self.editors.weather.reset();
        self.editors.weather.scroll = 0.;
        self.navigation.page = Page::Weather(View::Kind);
    }

    pub(crate) fn finish_weather_city(&mut self, selected: bool) {
        let e = &mut self.editors.weather;
        let kind = e.draft.kind;
        let next = if !selected {
            e.reset();
            View::Kind
        } else if one_tap(kind) {
            // The service refreshes the active source when the city changes.
            if e.draft != e.saved {
                e.start_check();
            }
            View::Kind
        } else {
            View::Main
        };
        self.navigation.step_back(Page::Weather(next));
    }

    pub fn weather_saved(&mut self, ok: bool) {
        let e = &mut self.editors.weather;
        if e.state != State::Saving {
            return;
        }
        if ok {
            let (draft, web) = (e.draft.clone(), e.web);
            e.load(draft);
            if !web || matches!(self.navigation.page, Page::Weather(_)) {
                self.reply_page(Page::Weather(View::Kind), true);
            }
        } else {
            e.state = State::SaveError;
        }
    }

    pub fn weather_tick(&mut self, now: Duration) -> bool {
        self.navigation.page == Page::Weather(View::Kind)
            && (self.editors.weather.tick(now)
                || matches!(self.editors.weather.state, State::Checking(_)))
    }

    pub fn weather_input(&mut self, view: View, event: Pointer, now: Duration) -> bool {
        let shortcut = self.settings_shortcut();
        let e = &mut self.editors.weather;
        if e.state == State::Saving {
            return false;
        }
        let point = match event {
            Pointer::Cancel => {
                e.cancel();
                return true;
            }
            Pointer::Down(p) => {
                let stopped = view == View::Kind && e.motion.down(now, e.scroll);
                e.contact = Some(Contact::new(p, e.scroll, stopped && p.inside(LIST)));
                return stopped;
            }
            Pointer::Move(p) | Pointer::Up(p) => p,
        };
        let Some(mut contact) = e.contact.take() else {
            return false;
        };
        let start = contact.start;
        contact.track(point, view == View::Kind && start.inside(LIST), 8.);
        let released = matches!(event, Pointer::Up(_));
        if !released {
            e.contact = Some(contact);
        }
        if contact.scrolling {
            e.scroll = e.motion.scroll_list(
                now,
                contact.scroll - (point.y - start.y),
                MAX_SCROLL,
                released,
                false,
            );
            return true;
        }
        if !released {
            return false;
        }
        if let Some(target) = shortcut.filter(|_| contact.hits_shortcut(point)) {
            e.reset();
            self.follow_settings_shortcut(target);
            return true;
        }
        if contact.back(self.navigation.page, point) {
            let page = match view {
                View::Main => {
                    e.reset();
                    Page::Weather(View::Kind)
                }
                View::Kind => {
                    e.reset();
                    self.navigation
                        .go_back(Page::Location(crate::location::View::Main));
                    return true;
                }
            };
            self.navigation.step_back(page);
            return true;
        }
        if !contact.dragged && !contact.stopped {
            // URLs and keys are entered in the browser: open its settings directly.
            if view == View::Main && e.draft.kind.web() && settings::hit(0, start, point) {
                self.go_to(Page::Web);
                return true;
            }
            if let Some(next) = e.tap(
                view,
                self.screen.prefs.location,
                self.screen.prefs.locale,
                start,
                point,
            ) {
                if view == View::Kind
                    && e.draft.follows_city()
                    && self.screen.prefs.location.coordinates().is_none()
                {
                    self.pick_weather_city();
                } else {
                    self.navigation.page = Page::Weather(next);
                }
                return true;
            }
        }
        false
    }
}
