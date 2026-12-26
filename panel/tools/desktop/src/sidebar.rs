//! The side panel of the simulator window. It draws the controls with egui
//! in the scale of the display and changes `Controls` and the readings.
//! The tabs hold groups that fold. The list of screens stays at the bottom.
use crate::{
    canvas::Canvas,
    controls::{Choice, Controls},
    kit::{
        tabs,
        theme::{DIVIDER, ROW, TABS, WIDTH},
        Column, TabBar,
    },
    log::Entry,
};
use air_display::{app::App, KEYS};
use egui::{pos2, vec2, Pos2, Rect, ScrollArea, Ui, UiBuilder};
use serde_json::Value;
use std::hash::{DefaultHasher, Hash, Hasher};

mod device;
mod logs;
mod network;
pub mod project;
mod screens;
mod sensors;
#[cfg(test)]
mod tests;
use screens::screen_name;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    Sensors,
    Network,
    Device,
    Logs,
    Project,
}

const TAB_NAMES: [(Tab, &str); 5] = [
    (Tab::Sensors, "Sensors"),
    (Tab::Network, "Network"),
    (Tab::Device, "Device"),
    (Tab::Logs, "Logs"),
    (Tab::Project, "Project"),
];

/// What the panel shows besides the device.
struct View {
    tab: Tab,
    /// The height of the panel in points.
    height: f32,
    /// The names of the folded groups.
    folded: Vec<&'static str>,
    /// The log of the simulator while a monitor has one too.
    own_log: bool,
    /// The log entry shown in full.
    unfolded: Option<usize>,
    /// What the project tab asks of the window.
    action: Option<project::Action>,
}

impl View {
    /// The line above the screens.
    fn bottom(&self) -> f32 {
        self.height - ROW
    }
}

pub struct Sidebar {
    pub canvas: Canvas,
    view: View,
    /// A hash of the values drawn last.
    shown: u64,
}

impl Sidebar {
    /// What a click asked for, once.
    pub fn take_action(&mut self) -> Option<project::Action> {
        self.view.action.take()
    }

    pub fn new() -> Self {
        Self {
            canvas: Canvas::new(),
            view: View {
                tab: Tab::Sensors,
                height: 0.,
                folded: Vec::new(),
                own_log: false,
                unfolded: None,
                action: None,
            },
            shown: 0,
        }
    }

    /// Show the messages of the panel.
    pub fn open_log(&mut self) {
        self.view.tab = Tab::Logs;
        self.view.own_log = true;
        self.view.unfolded = None;
        self.canvas.refresh();
    }

    /// Show the errors of the last failed build in full.
    pub fn open_errors(&mut self, log: &[Entry]) {
        self.open_log();
        self.view.unfolded = log.iter().rposition(|entry| entry.area == "build");
    }

    /// True when a value changed since the last call: by a key, on the
    /// display or in a running update.
    pub fn changed(
        &mut self,
        controls: &Controls,
        app: &App,
        state: &Value,
        log: &[Entry],
        info: project::Info,
    ) -> bool {
        let mut hasher = DefaultHasher::new();
        for i in 0..KEYS.len() {
            Controls::sensor(state, i).label().hash(&mut hasher);
            reading(state, i).map(f64::to_bits).hash(&mut hasher);
        }
        (controls.link.label(), controls.broker.label()).hash(&mut hasher);
        (controls.web.label(), controls.update.label()).hash(&mut hasher);
        (controls.supply.label(), app.battery).hash(&mut hasher);
        (app.screen.clock_unavailable, app.screen.save_error).hash(&mut hasher);
        app.screen.prefs.locale.name().hash(&mut hasher);
        screen_name(app).hash(&mut hasher);
        info.hash(&mut hasher);
        if info.monitor.is_some() {
            for (_, value, _) in app.readings() {
                value.hash(&mut hasher);
            }
        }
        (&app.addons.open().error, app.screen.prefs.addon_saver).hash(&mut hasher);
        if let Some(manifest) = &app.addons.open().manifest {
            (&manifest.name, &manifest.screens).hash(&mut hasher);
            (manifest.home, manifest.saver).hash(&mut hasher);
            for setting in &manifest.settings {
                (&setting.title, app.addons.open().value(setting)).hash(&mut hasher);
            }
        }
        log.len().hash(&mut hasher);
        log.last()
            .map(|entry| (&entry.time, &entry.message))
            .hash(&mut hasher);
        let shown = hasher.finish();
        std::mem::replace(&mut self.shown, shown) != shown
    }

    /// Draw the panel, `size` physical pixels large. Returns
    /// true when a control changed the device.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        size: [usize; 2],
        scale: f32,
        controls: &mut Controls,
        app: &mut App,
        state: &mut Value,
        log: &[Entry],
        info: project::Info,
    ) -> bool {
        let view = &mut self.view;
        view.height = size[1] as f32 / scale;
        let mut changed = false;
        self.canvas.draw(size, scale, |ui| {
            changed = contents(ui, view, controls, app, state, log, info);
        });
        changed
    }
}

/// The value of a sensor while it has one.
fn reading(state: &Value, i: usize) -> Option<f64> {
    state["sensors"][KEYS[i]]["value"].as_f64()
}

fn contents(
    ui: &mut Ui,
    view: &mut View,
    controls: &mut Controls,
    app: &mut App,
    state: &mut Value,
    log: &[Entry],
    info: project::Info,
) -> bool {
    let edge = Rect::from_min_size(Pos2::ZERO, vec2(0.8, ui.max_rect().height()));
    ui.painter().rect_filled(edge, 0., DIVIDER);
    let names = TAB_NAMES.map(|(_, name)| name);
    let chosen = TAB_NAMES.iter().position(|(tab, _)| *tab == view.tab);
    let line = (TABS, DIVIDER);
    if let Some(i) = tabs(
        ui,
        36.,
        line,
        TabBar::Navigation,
        &names,
        chosen.unwrap_or(0),
    ) {
        view.tab = TAB_NAMES[i].0;
    }
    let mut observe = false;
    let mut changed = false;
    let monitor = info.monitor.is_some();
    if view.tab == Tab::Logs {
        logs::draw(ui, view, log, info.monitor.map(|m| m.log.as_slice()));
    } else {
        let tab = view.tab;
        let area = Rect::from_min_max(pos2(0., TABS), pos2(WIDTH, view.bottom()));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
        ui.set_clip_rect(area);
        ScrollArea::vertical()
            .id_salt(tab)
            .auto_shrink(false)
            .show(&mut ui, |ui| match tab {
                Tab::Sensors if info.waiting => {
                    let mut column = Column::new(ui);
                    column.named("Waiting for sensor data…");
                    column.finish();
                }
                Tab::Sensors if monitor => sensors::measured(ui, app),
                Tab::Sensors => observe = sensors::draw(ui, view, controls, state),
                Tab::Project => changed = project::draw(ui, view, info, app),
                Tab::Network => changed = network::draw(ui, view, controls, app, monitor),
                _ => changed = device::draw(ui, view, controls, app, state, info, &mut observe),
            });
    }
    if info.waiting {
        let mut footer = Column::at(ui, view.bottom());
        if footer.button("Back to demo", crate::kit::Style::Secondary) {
            view.action = Some(project::Action::Disconnect);
        }
    } else {
        changed |= screens::draw(ui, view, app);
    }
    if observe {
        if let Err(e) = app.observe(state) {
            eprintln!("simulator: {e}");
        }
    }
    changed | observe
}

/// A name with the choices of a control. Returns the one picked.
fn options<T: Choice>(column: &mut Column, name: &str, current: T) -> Option<T> {
    let labels: Vec<_> = T::ALL.iter().map(|(_, label)| *label).collect();
    let picked = column.choice(name, current.label(), &labels);
    picked.map(|i| T::ALL[i].0)
}
