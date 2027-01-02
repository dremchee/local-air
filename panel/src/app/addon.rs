//! What the open add-on drew and the touches it has yet to receive. The
//! process itself is in `services::addon`.
use crate::{nav::Page, touch::Pointer, wifi::Keyboard};
use air_addon::wire::{
    Draw, Frame, Keys, Kind, Manifest, Pixels, Setting, Touch, View, IMAGE_BUDGET,
};
use std::collections::BTreeMap;

/// More than a second of touches nobody has taken. Only moves of the finger
/// are left out beyond it: the add-on has to hear that it was lifted.
const MAX_TOUCHES: usize = 128;
/// The shaders an add-on may have.
pub(crate) const MAX_SHADERS: usize = 64;

#[derive(Default)]
pub struct Addon {
    /// The folder it is installed in, empty for the only one of a project.
    pub id: String,
    /// What it has, once it said so.
    pub manifest: Option<Manifest>,
    /// Why there is nothing to show.
    pub error: Option<String>,
    /// The settings the user changed, by key. The host keeps them in a file.
    pub(crate) values: BTreeMap<String, u32>,
    pub(crate) touches: Vec<Touch>,
    pub(crate) draws: Vec<Draw>,
    /// The protocol sends the visible title, including for add-on drawn
    /// Back buttons. Keep recent titles to recognize returns to a parent.
    pages: std::collections::VecDeque<String>,
    ready: bool,
    pub(crate) sent_back: bool,
    /// Pictures that arrived and are not drawn yet.
    pub(crate) images: Vec<(u64, Pixels)>,
    /// The field of the keyboard page and what it was opened for.
    pub(crate) keyboard: Keyboard,
    pub(crate) field: Option<(u32, String, Keys)>,
    /// What the user typed, until the add-on has it.
    pub(crate) typed: Option<(View, (u32, String))>,
    /// The add-on was just tapped, so it may open the keyboard.
    pub(crate) tapped: bool,
    /// It did, and the panel has not yet.
    pub(crate) asked: Option<(u32, String, String, Keys)>,
    /// Pictures and shaders to forget.
    pub(crate) dropped: Vec<u64>,
    /// The bytes of each picture the display keeps.
    held: std::collections::HashMap<u64, usize>,
    /// The texts of the shaders, which come once.
    pub(crate) shaders: std::collections::HashMap<u64, String>,
    /// The last day of each sensor, while the add-on asks for it.
    pub(crate) history: Vec<(String, Vec<Option<f32>>)>,
}

/// The add-ons of the panel, in the order of their folders.
#[derive(Default)]
pub struct Addons {
    list: Vec<Addon>,
    /// The one whose menu and screens are open.
    open: String,
    /// Stands in while there is no add-on to speak of.
    none: Addon,
    /// Pictures and shaders of the removed ones.
    pub(crate) dropped: Vec<u64>,
}

/// A number for an add-on that stays across restarts. It tells its pictures
/// from those of the others and remembers the chosen screensaver.
pub(crate) fn salt(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

impl Addons {
    /// The one whose pages are open.
    pub fn open(&self) -> &Addon {
        self.get(&self.open).unwrap_or(&self.none)
    }

    pub fn open_mut(&mut self) -> &mut Addon {
        match self.list.iter().position(|a| a.id == self.open) {
            Some(i) => &mut self.list[i],
            None => &mut self.none,
        }
    }

    pub(crate) fn open_id(&self) -> &str {
        &self.open
    }

    pub(crate) fn choose(&mut self, id: &str) {
        self.open = id.into();
    }

    pub fn get(&self, id: &str) -> Option<&Addon> {
        self.list.iter().find(|a| a.id == id)
    }

    /// The add-on of this folder, taken up if it is new.
    pub fn entry(&mut self, id: &str) -> &mut Addon {
        let at = match self.list.binary_search_by(|a| a.id.as_str().cmp(id)) {
            Ok(at) => at,
            Err(at) => {
                let new = Addon {
                    id: id.into(),
                    ..Default::default()
                };
                self.list.insert(at, new);
                at
            }
        };
        &mut self.list[at]
    }

    pub(crate) fn remove(&mut self, id: &str) {
        if let Some(at) = self.list.iter().position(|a| a.id == id) {
            let mut gone = self.list.remove(at);
            gone.restart();
            self.dropped.append(&mut gone.dropped);
        }
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Addon> {
        self.list.iter_mut()
    }

    /// Those that said what they have, which the menus list.
    pub(crate) fn known(&self) -> impl Iterator<Item = (&Addon, &Manifest)> {
        self.list
            .iter()
            .filter_map(|a| Some((a, a.manifest.as_ref()?)))
    }

    /// Those with a screen or a setting to open, which the settings list.
    pub(crate) fn listed(&self) -> impl Iterator<Item = (&Addon, &Manifest)> {
        self.known()
            .filter(|(_, m)| !m.screens.is_empty() || !m.settings.is_empty())
    }

    /// Those with a page of the home screen, the nearest to the summary first.
    fn homes(&self) -> impl Iterator<Item = &Addon> {
        self.known().filter(|(_, m)| m.home).map(|(a, _)| a)
    }

    pub(crate) fn home_count(&self) -> i8 {
        self.homes().count().min(100) as i8
    }

    /// Where an add-on stands among the pages of the home screen.
    pub(crate) fn home_of(&self, id: &str) -> Option<u8> {
        self.homes().position(|a| a.id == id).map(|i| i as u8)
    }

    pub(crate) fn home(&self, place: u8) -> Option<&Addon> {
        self.homes().nth(place.into())
    }

    /// The add-on that gets the touches of a page.
    pub(crate) fn touched(&mut self, page: crate::nav::Page) -> Option<&mut Addon> {
        let id = match page {
            crate::nav::Page::Addon(_) => self.open.clone(),
            crate::nav::Page::AddonHome(place) => self.home(place)?.id.clone(),
            _ => return None,
        };
        self.list.iter_mut().find(|a| a.id == id)
    }

    /// The names in the list of screensavers.
    pub(crate) fn savers(&self) -> impl Iterator<Item = (u64, &str)> {
        self.list
            .iter()
            .filter_map(|a| Some((salt(&a.id), a.saver_name()?)))
    }

    /// The add-on of the screensaver `chosen`. Zero takes the first, as the
    /// panel did when there was only one.
    pub(crate) fn saver(&self, chosen: u64) -> Option<&Addon> {
        self.list
            .iter()
            .filter(|a| a.saver_name().is_some())
            .find(|a| chosen == 0 || salt(&a.id) == chosen)
    }

    /// How far the list of add-ons scrolls: six rows fit.
    pub(crate) fn scroll_limit(&self) -> f32 {
        self.listed().count().saturating_sub(6) as f32 * crate::settings::PITCH
    }
}

/// A row of the page of the add-on.
#[derive(Clone, Copy)]
pub(crate) enum Row<'a> {
    Screen(u8, &'a str),
    Setting(&'a Setting),
}

impl Addon {
    /// The bytes of the pictures the display keeps for it.
    pub(crate) fn pictures(&self) -> usize {
        self.held.values().sum()
    }

    pub(crate) fn touch(&mut self, event: Pointer) {
        let touch = match event {
            Pointer::Down(p) => Touch::Down(p.x, p.y),
            Pointer::Move(p) => Touch::Move(p.x, p.y),
            Pointer::Up(p) => Touch::Up(p.x, p.y),
            Pointer::Cancel => Touch::Cancel,
        };
        if self.touches.len() < MAX_TOUCHES || !matches!(touch, Touch::Move(..)) {
            self.touches.push(touch);
        }
    }

    /// Another view of it is in sight, or none. What was drawn and touched
    /// belongs to the one that was left. The add-on may never hear that the
    /// finger was lifted there, so the next view begins with letting go of it.
    pub(crate) fn change_view(&mut self) {
        self.draws.clear();
        self.ready = false;
        self.sent_back = false;
        self.touches.clear();
        self.touches.push(Touch::Cancel);
    }

    /// Return the direction only when the destination actually arrives.
    /// The first frame after a view switch belongs to the outer transition.
    fn page_change(&mut self, title: Option<&str>) -> Option<bool> {
        let ready = std::mem::replace(&mut self.ready, true);
        let back = std::mem::take(&mut self.sent_back);
        if self.pages.back().map(String::as_str) == title {
            return None;
        }
        let Some(title) = title else {
            self.pages.clear();
            return ready.then_some(true);
        };
        let parent = self.pages.iter().rposition(|name| name == title);
        if let Some(i) = parent {
            self.pages.truncate(i + 1);
        } else {
            // Bound memory even for a guest that changes the title every frame.
            if self.pages.len() == 32 {
                self.pages.pop_front();
            }
            self.pages.push_back(title.into());
        }
        ready.then_some(back || parent.is_some())
    }

    pub(crate) fn receive(&mut self, mut frame: Frame) -> Option<bool> {
        let title = frame.draws.iter().find_map(|draw| match draw {
            Draw::Page { title } => Some(title.as_str()),
            _ => None,
        });
        let direction = self.page_change(title);
        // An immediate redraw after a tap may contain just the controls
        // before the one that navigated. Keep the last complete picture
        // while still consuming one-shot uploads and keyboard requests.
        let hold = self.tapped
            && frame.repaint_ms == 0
            && direction.is_none()
            && !self.draws.is_empty()
            && !frame.draws.iter().any(|d| matches!(d, Draw::Drop { .. }));
        // A later frame may replace this one before the panel draws it, so
        // the pixels, which come once, are kept apart.
        let salt = salt(&self.id);
        for draw in &mut frame.draws {
            // Two add-ons may number their pictures alike.
            if let Draw::Shader { key, .. } | Draw::Image { key, .. } | Draw::Drop { key } = draw {
                *key ^= salt;
            }
            if let Draw::Shader { key, source, .. } = draw {
                if let Some(source) = source.take() {
                    if self.shaders.len() < MAX_SHADERS {
                        self.shaders.insert(*key, source);
                    } else {
                        air_journal::report!("add-on: over {MAX_SHADERS} shaders");
                    }
                }
            }
            if let Draw::Ask {
                id,
                title,
                value,
                keys,
            } = draw
            {
                if std::mem::take(&mut self.tapped) {
                    self.asked = Some((*id, title.clone(), value.clone(), *keys));
                }
            }
            if let Draw::Drop { key } = draw {
                self.images.retain(|(k, _)| k != key);
                self.held.remove(key);
                self.dropped.push(*key);
            }
            if let Draw::Image { key, pixels, .. } = draw {
                if let Some(pixels) = pixels.take() {
                    // The library stays within the budget, this is for one
                    // that does not. A frame may need more than the budget.
                    let held: usize = self.held.values().sum();
                    if held + pixels.rgba.len() > 2 * IMAGE_BUDGET {
                        air_journal::report!("add-on: too many pictures");
                    } else {
                        self.held.insert(*key, pixels.rgba.len());
                        self.images.push((*key, pixels));
                    }
                }
            }
        }
        if !hold {
            self.draws = frame.draws;
        }
        direction
    }

    pub(crate) fn has_inner_page(&self) -> bool {
        self.ready && !self.pages.is_empty() && self.error.is_none()
    }

    /// Ask the add-on to leave its inner page. False when there is none, and
    /// Back then leaves the screen.
    pub(crate) fn leave_page(&mut self) -> bool {
        if !self.has_inner_page() {
            return false;
        }
        self.touches.push(Touch::Back);
        true
    }

    pub(crate) fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.manifest.iter().flat_map(|m| {
            (0..)
                .zip(&m.screens)
                .map(|(i, title)| Row::Screen(i, title))
                .chain(m.settings.iter().map(Row::Setting))
        })
    }

    /// How far the page of the add-on scrolls: six rows fit.
    pub(crate) fn scroll_limit(&self) -> f32 {
        self.rows().count().saturating_sub(6) as f32 * crate::settings::PITCH
    }

    /// The title of a screen, or of the add-on.
    pub(crate) fn title(&self, screen: Option<u8>) -> &str {
        let Some(manifest) = &self.manifest else {
            return "Add-on";
        };
        if let (Some(_), Some(inner)) = (screen.filter(|_| self.ready), self.pages.back()) {
            return inner;
        }
        screen
            .and_then(|i| manifest.screens.get(usize::from(i)))
            .unwrap_or(&manifest.name)
    }

    pub fn value(&self, setting: &Setting) -> u32 {
        let (count, default) = match &setting.kind {
            Kind::Toggle(on) => (2, u32::from(*on)),
            Kind::Choice { options, default } => (options.len(), *default as u32),
        };
        match self.values.get(&setting.key) {
            Some(&v) if (v as usize) < count => v,
            _ => default,
        }
    }

    /// Turn a toggle or take the next option. Returns the new value.
    pub fn change(&mut self, index: usize) -> Option<u32> {
        let setting = self.manifest.as_ref()?.settings.get(index)?;
        let count = match &setting.kind {
            Kind::Toggle(_) => 2,
            Kind::Choice { options, .. } => options.len() as u32,
        };
        let value = (self.value(setting) + 1) % count;
        let key = setting.key.clone();
        self.values.insert(key, value);
        Some(value)
    }

    /// The name in the list of screensavers, if the add-on draws one.
    pub(crate) fn saver_name(&self) -> Option<&str> {
        let manifest = self.manifest.as_ref().filter(|m| m.saver)?;
        self.error.is_none().then_some(&manifest.name)
    }

    /// Forget the add-on altogether, before opening another one.
    pub fn close(&mut self) {
        self.restart();
        self.manifest = None;
        self.values.clear();
    }

    /// Say why there is nothing to show.
    pub fn show_message(&mut self, message: &str) {
        self.restart();
        self.error = Some(message.into());
    }

    /// Forget the run, keeping what the menus show and the user chose.
    pub(crate) fn restart(&mut self) {
        let mut dropped = std::mem::take(&mut self.dropped);
        dropped.extend(self.held.keys());
        dropped.extend(self.shaders.keys());
        *self = Self {
            id: std::mem::take(&mut self.id),
            manifest: self.manifest.take(),
            values: std::mem::take(&mut self.values),
            dropped,
            ..Default::default()
        };
    }
}

/// The characters of a text the keyboard of an add-on takes.
pub(crate) const MAX_TYPED: usize = 256;

impl crate::app::App {
    /// A neighbor can still be drawing during a home swipe. Only the
    /// current view may start an animation or bring up its keyboard.
    fn owns_addon_view(&self, owner: &str, view: View) -> bool {
        if self.screen.mode != crate::screen::Mode::Active
            || self.power != crate::system::Power::Closed
        {
            return false;
        }
        match (self.navigation.page, view) {
            (Page::Addon(screen), View::Screen(source)) => {
                u32::from(screen) == source && self.addons.open_id() == owner
            }
            (Page::AddonHome(place), View::Home) => self.addons.home_of(owner) == Some(place),
            _ => false,
        }
    }

    pub(crate) fn addon_frame(&mut self, owner: &str, view: View, frame: Frame) {
        let direction = self.addons.entry(owner).receive(frame);
        self.open_addon_keyboard(owner, view);
        if let Some(back) = direction {
            if self.owns_addon_view(owner, view) {
                self.navigation
                    .motion
                    .addon_transition(back, view == View::Home);
            }
        }
    }

    pub(crate) fn open_addon_keyboard(&mut self, owner: &str, view: View) {
        let Some((id, title, value, keys)) = self.addons.entry(owner).asked.take() else {
            return;
        };
        if !self.owns_addon_view(owner, view) {
            return;
        }
        let input = match self.navigation.page {
            Page::Addon(screen) => Page::AddonInput(screen),
            Page::AddonHome(_) => {
                self.addons.choose(owner);
                Page::AddonHomeInput
            }
            _ => return,
        };
        let mut keyboard = Keyboard::default();
        keyboard.configure(self.screen.prefs.locale, self.editors.english_input);
        keyboard.number_pad = (keys == Keys::Number).then_some(true);
        keyboard.preset(&value, MAX_TYPED);
        let addon = self.addons.open_mut();
        addon.keyboard = keyboard;
        addon.field = Some((id, title, keys));
        self.reply_page(input, false);
    }

    pub(crate) fn close_addon_keyboard(&mut self, submit: bool) {
        let (page, view) = match self.navigation.page {
            Page::AddonInput(i) => (Page::Addon(i), View::Screen(i.into())),
            Page::AddonHomeInput => {
                let Some(i) = self.addons.home_of(self.addons.open_id()) else {
                    self.navigation.step_back(Page::Sensors);
                    return;
                };
                (Page::AddonHome(i), View::Home)
            }
            _ => return,
        };
        let addon = self.addons.open_mut();
        if let Some((id, ..)) = addon.field.take() {
            let text = addon.keyboard.take();
            if submit {
                addon.typed = Some((view, (id, text)));
            }
        }
        self.navigation.step_back(page);
    }

    /// The add-on whose screensaver is chosen and can be drawn.
    pub(crate) fn addon_saver(&self) -> Option<&Addon> {
        let prefs = &self.screen.prefs;
        prefs
            .addon_saver
            .then(|| self.addons.saver(prefs.addon_saver_id))?
    }

    /// The screensaver of an add-on is chosen and it can draw it.
    pub fn addon_saver_active(&self) -> bool {
        self.addon_saver().is_some()
    }
}
impl crate::app::App {
    /// An add-on asks for the last day and has none.
    pub fn addon_needs_history(&self) -> bool {
        let mut known = self.addons.known();
        known.any(|(a, m)| m.history && a.history.is_empty())
    }

    /// Whether any add-on asks for the last day at all.
    pub(crate) fn addon_asks_history(&self) -> bool {
        self.addons.known().any(|(_, m)| m.history)
    }
    /// Where the station has the last day.
    pub fn addon_history_path(&self) -> String {
        self.history_path(crate::history::Window::Day)
    }

    /// Take the last day out of what the station answered.
    pub fn set_addon_history(&mut self, day: &serde_json::Value) {
        let history: Vec<_> = crate::KEYS
            .iter()
            .filter_map(|&key| {
                let slots = day["sensors"][key].as_array()?;
                let slots = slots.iter().map(|v| v.as_f64().map(|v| v as f32));
                Some((key.to_owned(), slots.collect()))
            })
            .collect();
        for addon in self.addons.iter_mut() {
            if addon.manifest.as_ref().is_some_and(|m| m.history) {
                addon.history.clone_from(&history);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inner_home_swipes_belong_to_the_visible_addon_until_release() {
        use crate::input::geometry::point;
        let mut app = crate::app::App::co2();
        for id in ["a", "b"] {
            app.addons.entry(id).manifest = Some(Manifest {
                home: true,
                ..Default::default()
            });
        }
        app.addons.choose("a");
        app.screen.clock_unavailable = false;
        app.screen.unix = 1_797_349_260;
        app.navigation.page = Page::AddonHome(1);
        let id = app.addons.home(1).unwrap().id.clone();
        assert_ne!(id, app.addons.open_id());
        app.addons.entry(&id).receive(Frame {
            draws: vec![Draw::Page {
                title: "Details".into(),
            }],
            repaint_ms: 0,
        });
        for (x, y, back) in [
            (30., 300., false),
            (459., 300., false),
            (650., 500., false),
            (650., 300., true),
        ] {
            app.input(Pointer::button(360., 300., true));
            app.input(Pointer::Move(point(x, y)));
            assert!(app.navigation.motion.drag.is_none());
            assert!(!app.addons.entry(&id).touches.contains(&Touch::Back));
            app.input(Pointer::button(x, y, false));
            assert_eq!(app.navigation.page, Page::AddonHome(1));
            let events = std::mem::take(&mut app.addons.entry(&id).touches);
            assert_eq!(
                events.iter().filter(|t| **t == Touch::Back).count(),
                usize::from(back)
            );
            assert!(app.addons.open().touches.is_empty());
        }
        // A return to the root in mid-gesture cannot swipe the panel away.
        app.input(Pointer::button(620., 300., true));
        app.addons.entry(&id).receive(Frame {
            draws: vec![],
            repaint_ms: 0,
        });
        app.input(Pointer::button(80., 300., false));
        assert_eq!(app.navigation.page, Page::AddonHome(1));
        app.input(Pointer::button(620., 300., true));
        app.input(Pointer::Move(point(80., 300.)));
        app.input(Pointer::button(80., 300., false));
        assert_eq!(app.navigation.page, Page::AddonHome(0));
    }

    #[test]
    fn a_late_request_cannot_open_over_another_page() {
        let mut app = crate::app::App::co2();
        for id in ["a", "b"] {
            app.addons.entry(id).manifest = Some(Manifest {
                home: true,
                ..Default::default()
            });
        }
        app.navigation.page = Page::AddonHome(0);
        app.addons.choose("a");
        for (owner, view) in [
            ("b", View::Home),
            ("a", View::Screen(0)),
            ("a", View::Saver),
        ] {
            app.addons.entry(owner).asked = Some((1, "Name".into(), String::new(), Keys::Text));
            app.open_addon_keyboard(owner, view);
            assert_eq!(app.navigation.page, Page::AddonHome(0));
            assert_eq!(app.addons.open_id(), "a");
            assert!(app.addons.entry(owner).asked.is_none());
        }
    }

    #[test]
    fn a_finger_does_not_stay_down_in_the_next_view() {
        let at = crate::input::geometry::point(60., 60.);
        let mut addon = Addon::default();
        // Back leaves the screen in the same turn that lifts the finger.
        addon.touch(Pointer::Down(at));
        addon.touches.clear(); // sent
        addon.touch(Pointer::Up(at));
        addon.change_view();
        addon.touch(Pointer::Down(at));
        assert_eq!(addon.touches, [Touch::Cancel, Touch::Down(60., 60.)]);
    }

    #[test]
    fn a_slow_add_on_still_hears_that_the_finger_was_lifted() {
        let at = crate::input::geometry::point(60., 60.);
        let mut addon = Addon::default();
        addon.touch(Pointer::Down(at));
        for _ in 0..2 * MAX_TOUCHES {
            addon.touch(Pointer::Move(at));
        }
        addon.touch(Pointer::Up(at));
        assert_eq!(addon.touches.len(), MAX_TOUCHES + 1);
        assert_eq!(addon.touches.last(), Some(&Touch::Up(60., 60.)));
    }

    #[test]
    fn the_settings_list_the_add_ons_that_have_something_to_open() {
        let mut addons = Addons::default();
        let manifest = |name: &str| Manifest {
            name: name.into(),
            ..Default::default()
        };
        addons.entry("saver").manifest = Some(Manifest {
            saver: true,
            ..manifest("Saver")
        });
        addons.entry("home").manifest = Some(Manifest {
            home: true,
            ..manifest("Home")
        });
        addons.entry("screens").manifest = Some(Manifest {
            screens: vec!["One".into()],
            ..manifest("Screens")
        });
        // One that has not said what it is yet.
        addons.entry("silent");
        let listed: Vec<_> = addons.listed().map(|(a, _)| a.id.as_str()).collect();
        assert_eq!(listed, ["screens"]);
        assert_eq!(addons.home_count(), 1);
    }
}
