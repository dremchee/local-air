//! What the open add-on drew and the touches it has yet to receive. The
//! process itself is in `services::addon`.
use crate::{touch::Pointer, wifi::Keyboard};
use air_addon::wire::{Draw, Frame, Keys, Kind, Manifest, Pixels, Setting, Touch};
use std::collections::BTreeMap;

/// More than a second of touches nobody has taken.
const MAX_TOUCHES: usize = 128;
/// The shaders an add-on may have.
pub(crate) const MAX_SHADERS: usize = 64;

#[derive(Default)]
pub struct Addon {
    /// What it has, once it said so.
    pub manifest: Option<Manifest>,
    /// Why there is nothing to show.
    pub error: Option<String>,
    /// The settings the user changed, by key. The host keeps them in a file.
    pub(crate) values: BTreeMap<String, u32>,
    pub(crate) touches: Vec<Touch>,
    pub(crate) draws: Vec<Draw>,
    /// The title of the inner page the add-on has open.
    pub(crate) inner: Option<String>,
    /// Pictures that arrived and are not drawn yet.
    pub(crate) images: Vec<(u64, Pixels)>,
    /// The field of the keyboard page and what it was opened for.
    pub(crate) keyboard: Keyboard,
    pub(crate) field: Option<(u32, String, Keys)>,
    /// What the user typed, until the add-on has it.
    pub(crate) typed: Option<(u32, String)>,
    /// The add-on was just tapped, so it may open the keyboard.
    pub(crate) tapped: bool,
    /// It did, and the panel has not yet.
    pub(crate) asked: Option<(u32, String, String, Keys)>,
    /// Pictures to forget.
    pub(crate) dropped: Vec<u64>,
    /// The texts of the shaders, which come once.
    pub(crate) shaders: std::collections::HashMap<u64, String>,
    /// The last day of each sensor, while the add-on asks for it.
    pub(crate) history: Vec<(String, Vec<Option<f32>>)>,
    /// The pictures of an earlier run are gone.
    pub(crate) restarted: bool,
}

/// A row of the page of the add-on.
#[derive(Clone, Copy)]
pub(crate) enum Row<'a> {
    Screen(u8, &'a str),
    Setting(&'a Setting),
}

impl Addon {
    pub(crate) fn touch(&mut self, event: Pointer) {
        let touch = match event {
            Pointer::Down(p) => Touch::Down(p.x, p.y),
            Pointer::Move(p) => Touch::Move(p.x, p.y),
            Pointer::Up(p) => Touch::Up(p.x, p.y),
            Pointer::Cancel => Touch::Cancel,
        };
        if self.touches.len() < MAX_TOUCHES {
            self.touches.push(touch);
        }
    }

    pub(crate) fn receive(&mut self, frame: Frame) {
        self.draws = frame.draws;
        self.inner = self.draws.iter().find_map(|draw| match draw {
            Draw::Page { title } => Some(title.clone()),
            _ => None,
        });
        // A later frame may replace this one before the panel draws it, so
        // the pixels, which come once, are kept apart.
        for draw in &mut self.draws {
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
                self.dropped.push(*key);
            }
            if let Draw::Image { key, pixels, .. } = draw {
                if let Some(pixels) = pixels.take() {
                    self.images.push((*key, pixels));
                }
            }
        }
    }

    /// Ask the add-on to leave its inner page. False when there is none, and
    /// Back then leaves the screen.
    pub(crate) fn leave_page(&mut self) -> bool {
        if self.inner.is_none() || self.error.is_some() {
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
        if let (Some(_), Some(inner)) = (screen, &self.inner) {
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
        *self = Self {
            restarted: true,
            ..Default::default()
        };
    }

    /// Say why there is nothing to show.
    pub fn show_message(&mut self, message: &str) {
        self.restart();
        self.error = Some(message.into());
    }

    /// Forget the run, keeping what the menus show and the user chose.
    pub(crate) fn restart(&mut self) {
        *self = Self {
            manifest: self.manifest.take(),
            values: std::mem::take(&mut self.values),
            restarted: true,
            ..Default::default()
        };
    }
}

/// The characters of a text the keyboard of an add-on takes.
pub(crate) const MAX_TYPED: usize = 256;

impl crate::app::App {
    /// Show the keyboard the add-on asked for on one of its screens.
    pub(crate) fn open_addon_keyboard(&mut self) {
        let Some((id, title, value, keys)) = self.addon.asked.take() else {
            return;
        };
        let crate::nav::Page::Addon(screen) = self.navigation.page else {
            return;
        };
        let locale = self.screen.prefs.locale;
        let mut keyboard = Keyboard::default();
        keyboard.configure(locale, self.editors.english_input);
        keyboard.number_pad = (keys == Keys::Number).then_some(true);
        keyboard.preset(&value, MAX_TYPED);
        self.addon.keyboard = keyboard;
        self.addon.field = Some((id, title, keys));
        self.reply_page(crate::nav::Page::AddonInput(screen), false);
    }

    /// The submit key: the add-on gets the text on the screen it asked from.
    pub(crate) fn enter_addon_text(&mut self, screen: u8) {
        if let Some((id, ..)) = self.addon.field {
            self.addon.typed = Some((id, self.addon.keyboard.take()));
        }
        self.navigation.step_back(crate::nav::Page::Addon(screen));
    }

    /// The screensaver of the add-on is chosen and it can draw it.
    pub fn addon_saver_active(&self) -> bool {
        self.screen.prefs.addon_saver && self.addon.saver_name().is_some()
    }
}
impl crate::app::App {
    /// The add-on asks for the last day and has none.
    pub fn addon_needs_history(&self) -> bool {
        let asks = self.addon.manifest.as_ref().is_some_and(|m| m.history);
        asks && self.addon.history.is_empty()
    }

    /// Where the station has the last day.
    pub fn addon_history_path(&self) -> String {
        self.history_path(crate::history::Window::Day)
    }

    /// Take the last day out of what the station answered.
    pub fn set_addon_history(&mut self, day: &serde_json::Value) {
        self.addon.history = crate::KEYS
            .iter()
            .filter_map(|&key| {
                let slots = day["sensors"][key].as_array()?;
                let slots = slots.iter().map(|v| v.as_f64().map(|v| v as f32));
                Some((key.to_owned(), slots.collect()))
            })
            .collect();
    }
}
