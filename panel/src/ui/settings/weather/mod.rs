//! Draft weather settings. Only an explicit check can authorize this draft for saving.
#[cfg(test)]
mod tests;
mod view;

use crate::{
    motion::Motion,
    nav::{Navigation, Page},
    settings::{self, LIST},
    touch::Pointer,
    weather_provider::{Config, Kind},
    wifi::{Keyboard, KeyboardKey},
};
use egui::{pos2, Pos2, Rect};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Main,
    Kind,
    Custom,
    Input(Field),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Url,
    ApiKey,
}

const BUILTIN: [Kind; 6] = [
    Kind::Off,
    Kind::OpenMeteoDirect,
    Kind::MetNorway,
    Kind::Wttr,
    Kind::WeatherApi,
    Kind::OpenWeather,
];

const CUSTOM: [Kind; 2] = [Kind::Local, Kind::Json];

// Legacy relay profiles keep running until the user saves a tested replacement.
// Open-Meteo always opens the direct editor, including for an old profile.
fn list_kind(kind: Kind) -> Kind {
    if kind == Kind::OpenMeteo {
        Kind::OpenMeteoDirect
    } else {
        kind
    }
}

fn one_tap(kind: Kind) -> bool {
    matches!(kind, Kind::OpenMeteoDirect | Kind::MetNorway | Kind::Wttr)
}

fn fields(kind: Kind) -> &'static [Field] {
    match kind {
        Kind::Off
        | Kind::Json
        | Kind::MetNorway
        | Kind::Wttr
        | Kind::OpenMeteoDirect
        | Kind::OpenMeteo => &[],
        Kind::Local => &[Field::Url],
        Kind::WeatherApi | Kind::OpenWeather => &[Field::ApiKey],
    }
}

const MAX_SCROLL: f32 = settings::top(BUILTIN.len() + 1) - LIST.max.y;
const BACK: Rect = Rect::from_min_max(pos2(0., 0.), pos2(120., 120.));

impl Field {
    fn limit(self) -> usize {
        match self {
            Self::Url => 512,
            Self::ApiKey => 128,
        }
    }

    fn value(self, config: &mut Config) -> &mut String {
        match self {
            Self::Url => &mut config.url,
            Self::ApiKey => &mut config.api_key,
        }
    }
}

#[derive(Default, PartialEq, Eq)]
enum State {
    #[default]
    Idle,
    Checking(u64),
    Passed,
    Failed,
    Invalid,
    Saving,
    SaveError,
}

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
    saved: Config,
    custom: Option<Config>,
    draft: Config,
    keyboard: Keyboard,
    contact: Option<Contact>,
    scroll: f32,
    motion: Motion,
    serial: u64,
    state: State,
    check: Option<(u64, Config)>,
    save: Option<Config>,
}

impl Editor {
    pub fn current(&self) -> &Config {
        &self.saved
    }
    pub fn load(&mut self, config: Config) {
        if config.kind == Kind::Json {
            self.custom = Some(config.clone());
        }
        self.saved = config;
        self.reset();
    }

    pub(crate) fn custom(&self) -> Option<&Config> {
        self.custom.as_ref()
    }

    pub(crate) fn set_custom(&mut self, custom: Option<Config>) {
        self.custom = custom.filter(|c| c.kind == Kind::Json && c.valid());
        if self.draft.kind == Kind::Json {
            self.select(Kind::Json);
        }
    }

    fn select(&mut self, kind: Kind) {
        let profile = if kind == Kind::Json {
            self.custom()
        } else {
            (kind == self.saved.kind).then_some(&self.saved)
        };
        self.draft = profile.cloned().unwrap_or_else(|| Config {
            kind,
            ..Default::default()
        });
        // Keep legacy queries on disk until a replacement profile has passed its check.
        self.draft.query.clear();
        self.draft.label.clear();
        self.check = None;
        self.state = State::Idle;
    }

    fn can_check(&self, city: crate::location::Selection) -> bool {
        self.draft.kind != Kind::Off
            && (!self.draft.follows_city() || city.coordinates().is_some())
            && (self.draft.kind != Kind::Json || self.custom().is_some())
            && !matches!(self.state, State::Checking(_) | State::Saving)
    }

    fn reset(&mut self) {
        self.cancel();
        self.keyboard = Keyboard::default();
        self.select(list_kind(self.saved.kind));
        self.save = None;
    }

    pub fn touching(&self) -> bool {
        self.contact.is_some()
    }

    pub fn can_apply_web(&self) -> bool {
        self.draft.kind == Kind::Json && !matches!(self.state, State::Checking(_) | State::Saving)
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
        self.keyboard.pressed = None;
        self.keyboard.reveal = false;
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

    fn can_save(&self) -> bool {
        self.state != State::Saving
            && (self.draft.kind == Kind::Off
                || matches!(self.state, State::Passed | State::SaveError))
    }

    pub fn take_save(&mut self) -> Option<Config> {
        self.save.take()
    }

    fn input(&mut self, field: Field) -> View {
        self.keyboard = Keyboard::default();
        self.keyboard
            .preset(field.value(&mut self.draft), field.limit());
        View::Input(field)
    }

    fn tap(
        &mut self,
        view: View,
        city: crate::location::Selection,
        start: Pos2,
        point: Pos2,
    ) -> Option<View> {
        let row = |i| settings::hit(i, start, point);
        let kind = self.draft.kind;
        match view {
            View::Main if row(0) => Some(self.input(*fields(kind).first()?)),
            View::Main if row(4) && self.can_check(city) => {
                self.start_check();
                Some(view)
            }
            View::Main if row(5) && self.can_save() => {
                self.save_draft();
                Some(view)
            }
            View::Kind => {
                let index = settings::list_index(start, self.scroll)?;
                if settings::list_index(point, self.scroll)? != index {
                    return None;
                }
                if index == BUILTIN.len() {
                    self.reset();
                    return Some(View::Custom);
                }
                let choice = *BUILTIN.get(index)?;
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
            View::Custom => {
                let index = (0..CUSTOM.len()).find(|i| row(i * 2))?;
                self.select(CUSTOM[index]);
                Some(View::Main)
            }
            View::Input(field) => {
                let eye = Keyboard::eye_rect();
                if eye.contains(start) && eye.contains(point) {
                    self.keyboard.reveal = !self.keyboard.reveal;
                    return Some(view);
                }
                match self.keyboard.hit(start, point)? {
                    KeyboardKey::Submit => {
                        let value = self.keyboard.take();
                        let target = field.value(&mut self.draft);
                        if value != *target {
                            *target = value;
                            self.check = None;
                            self.state = State::Idle;
                        }
                        Some(View::Main)
                    }
                    key => {
                        self.keyboard.press(key, field.limit());
                        Some(view)
                    }
                }
            }
            _ => None,
        }
    }
}

impl Navigation {
    pub fn open_weather(&mut self) {
        self.weather.reset();
        self.weather.scroll = 0.;
        self.page = Page::Weather(View::Kind);
    }

    pub(crate) fn finish_weather_city(&mut self, selected: bool) {
        let e = &mut self.weather;
        let kind = e.draft.kind;
        let next = if !selected {
            e.reset();
            if CUSTOM.contains(&kind) {
                View::Custom
            } else {
                View::Kind
            }
        } else if one_tap(kind) {
            // The service refreshes the active source when the city changes.
            if e.draft != e.saved {
                e.start_check();
            }
            View::Kind
        } else {
            View::Main
        };
        self.page = Page::Weather(next);
    }

    pub fn weather_saved(&mut self, ok: bool) {
        let e = &mut self.weather;
        if e.state != State::Saving {
            return;
        }
        if ok {
            e.saved = e.draft.clone();
            e.reset();
            self.page = Page::Weather(View::Kind);
        } else {
            e.state = State::SaveError;
        }
    }

    pub fn weather_tick(&mut self, now: Duration) -> bool {
        self.page == Page::Weather(View::Kind)
            && (self.weather.tick(now) || matches!(self.weather.state, State::Checking(_)))
    }

    pub fn weather_input(&mut self, view: View, event: Pointer, now: Duration) -> bool {
        let e = &mut self.weather;
        if e.state == State::Saving {
            return false;
        }
        let editing = matches!(view, View::Input(_));
        let point = match event {
            Pointer::Cancel => {
                e.cancel();
                return true;
            }
            Pointer::Down(p) => {
                let changed = view == View::Kind && e.tick(now);
                let stopped = view == View::Kind && e.motion.down(now, e.scroll);
                e.contact = Some(Contact {
                    start: p,
                    scroll: e.scroll,
                    stopped: stopped && LIST.contains(p),
                    dragged: false,
                    scrolling: false,
                });
                return changed || (editing && e.keyboard.preview(Some((p, p))));
            }
            Pointer::Move(p) | Pointer::Up(p) => p,
        };
        let Some(mut contact) = e.contact.take() else {
            return false;
        };
        let start = contact.start;
        let delta = point - start;
        if view == View::Kind
            && !contact.dragged
            && LIST.contains(start)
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
        if contact.scrolling {
            e.scroll = (contact.scroll - delta.y).clamp(0., MAX_SCROLL);
            e.motion.flick(now, e.scroll, released, false);
            return true;
        }
        let changed = editing
            && e.keyboard
                .preview((!released && !contact.dragged).then_some((start, point)));
        if !released {
            return changed;
        }
        if (!contact.dragged && BACK.contains(start) && BACK.contains(point))
            || (delta.x > 100. && delta.x > delta.y.abs() && (!editing || start.y < 274.))
        {
            self.page = match view {
                View::Main if CUSTOM.contains(&e.draft.kind) => {
                    e.reset();
                    Page::Weather(View::Custom)
                }
                View::Main | View::Custom => {
                    e.reset();
                    Page::Weather(View::Kind)
                }
                View::Kind => {
                    e.reset();
                    Page::Location(crate::location::View::Main)
                }
                View::Input(_) => {
                    e.keyboard = Keyboard::default();
                    Page::Weather(View::Main)
                }
            };
            return true;
        }
        if !contact.dragged && !contact.stopped {
            if let Some(next) = e.tap(view, self.screen.prefs.location, start, point) {
                if matches!(view, View::Kind | View::Custom)
                    && next != View::Custom
                    && e.draft.follows_city()
                    && self.screen.prefs.location.coordinates().is_none()
                {
                    self.pick_weather_city();
                } else {
                    self.page = Page::Weather(next);
                }
                return true;
            }
        }
        changed
    }
}
