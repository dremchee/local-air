//! What the open add-on drew and the touches it has yet to receive. The
//! process itself is in `services::addon`.
use crate::touch::Pointer;
use air_addon::wire::{Draw, Frame, Kind, Manifest, Setting, Touch};
use std::collections::BTreeMap;

/// More than a second of touches nobody has taken.
const MAX_TOUCHES: usize = 128;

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
    }

    pub(crate) fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.manifest.iter().flat_map(|m| {
            (0..)
                .zip(&m.screens)
                .map(|(i, title)| Row::Screen(i, title))
                .chain(m.settings.iter().map(Row::Setting))
        })
    }

    /// The title of a screen, or of the add-on.
    pub(crate) fn title(&self, screen: Option<u8>) -> &str {
        let Some(manifest) = &self.manifest else {
            return "Add-on";
        };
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
        *self = Self::default();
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
            ..Default::default()
        };
    }
}

impl crate::app::App {
    /// The screensaver of the add-on is chosen and it can draw it.
    pub fn addon_saver_active(&self) -> bool {
        self.screen.prefs.addon_saver && self.addon.saver_name().is_some()
    }
}
