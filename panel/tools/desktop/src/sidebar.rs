//! The side panel of the simulator window. It draws the controls with egui
//! in the scale of the display and changes `Controls` and the readings.
//! The tabs hold groups that fold. The screens stay at the bottom.
use crate::{
    canvas::Canvas,
    controls::{Choice, Controls, Sensor},
    log::Entry,
};
use air_display::{
    app::{installation::Phase, App},
    locale::Locale,
    nav::Page,
    screen::Mode,
    system::Power,
    KEYS,
};
use egui::{pos2, vec2, Color32, Pos2, Rect, ScrollArea, Ui, UiBuilder};
use serde_json::Value;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::Instant,
};

mod monitor;
pub mod project;
#[cfg(test)]
mod tests;
mod widgets;
use widgets::*;
pub use widgets::{button, Style, BUTTON, DIVIDER, LABEL, NAME, TEXT, WIDTH};

/// The line under the tabs.
const TOP: f32 = 60.;
/// The grid of the panel: the name of a group, a control in a row of its own,
/// a slider under its name and a button among others. Text stands in the middle
/// of a row, its baseline `BASE` below the middle.
const HEAD: f32 = 40.;
const ROW: f32 = 48.;
const SLIDER: f32 = 72.;
const LINK: f32 = 40.;
const BASE: f32 = 5.;
/// The height of the screens, with the group open and folded.
const SCREENS: [f32; 2] = [HEAD + 3. * LINK + 16., HEAD];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    Sensors,
    Network,
    Device,
    Logs,
    Project,
}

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
        self.height - SCREENS[usize::from(self.folded.contains(&"Screens"))]
    }

    /// Draw the heading of a group. True when the group is open.
    fn group(&mut self, ui: &Ui, baseline: f32, name: &'static str, color: Color32) -> bool {
        let open = !self.folded.contains(&name);
        if heading(ui, baseline, name, color, open) {
            if open {
                self.folded.push(name);
            } else {
                self.folded.retain(|folded| *folded != name);
            }
            ui.ctx().request_repaint();
        }
        // A line between the name of a group and its controls.
        if open {
            divider(ui, baseline - BASE + UNDER, FAINT);
        }
        open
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
        shown_screen(app).hash(&mut hasher);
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
    tabs(ui, &mut view.tab);
    let mut observe = false;
    let mut changed = false;
    if view.tab == Tab::Logs {
        logs(ui, view, log, info.monitor.map(|m| m.log.as_slice()));
    } else {
        let tab = view.tab;
        let area = Rect::from_min_max(pos2(0., TOP), pos2(WIDTH, view.bottom()));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
        ui.set_clip_rect(area);
        ScrollArea::vertical()
            .id_salt(tab)
            .auto_shrink(false)
            .show(&mut ui, |ui| match tab {
                Tab::Sensors if info.monitor.is_some() => monitor::readings(ui, app),
                Tab::Sensors => observe = sensors(ui, view, controls, state),
                Tab::Project => changed = project::draw(ui, view, info, app),
                // The simulated device is out of the picture.
                Tab::Network if info.monitor.is_some() => {
                    let top = ui.max_rect().top();
                    let note = "The monitor's network is on its own screen: \
                                open Settings there.";
                    wrapped(ui, LEFT, top + 39., note, LABEL);
                }
                Tab::Network => changed = network(ui, view, controls, app),
                _ => {
                    let top = ui.max_rect().top();
                    let height = monitor::group(ui, view, info, top);
                    if info.monitor.is_some() {
                        fill(ui, height);
                    } else {
                        divider(ui, top + height, DIVIDER);
                        let rest = Rect::from_min_max(pos2(0., top + height), ui.max_rect().max);
                        fill(ui, height);
                        let mut ui = ui.new_child(UiBuilder::new().max_rect(rest));
                        changed = device(&mut ui, view, controls, app, state, &mut observe);
                        let below = ui.min_rect().height();
                        ui.advance_cursor_after_rect(Rect::from_min_size(
                            rest.min,
                            vec2(0., below),
                        ));
                    }
                }
            });
    }
    changed |= screens(ui, view, app);
    if observe {
        if let Err(e) = app.observe(state) {
            eprintln!("simulator: {e}");
        }
    }
    changed | observe
}

/// The name of a tab over the line at `bottom`, which is white under the
/// chosen one. True on a click.
fn tab_name(ui: &Ui, x: f32, baseline: f32, bottom: f32, name: &str, chosen: bool) -> bool {
    if chosen {
        let line = Rect::from_min_size(pos2(x, bottom - 1.5), vec2(width(ui, name), 2.));
        ui.painter().rect_filled(line, 0., Color32::WHITE);
    }
    let color = if chosen { Color32::WHITE } else { LABEL };
    link(ui, x, baseline, name, color)
}

fn tabs(ui: &Ui, active: &mut Tab) {
    divider(ui, TOP, DIVIDER);
    let tabs = [
        (Tab::Sensors, "Sensors"),
        (Tab::Network, "Network"),
        (Tab::Device, "Device"),
        (Tab::Logs, "Logs"),
        (Tab::Project, "Project"),
    ];
    let widths = tabs.map(|(_, name)| width(ui, name));
    let gap = (RIGHT - LEFT - widths.iter().sum::<f32>()) / (tabs.len() - 1) as f32;
    let mut x = LEFT;
    for ((tab, name), width) in tabs.into_iter().zip(widths) {
        if tab_name(ui, x, 36., TOP, name, tab == *active) {
            *active = tab;
            ui.ctx().request_repaint();
        }
        x += width + gap;
    }
}

/// A drop-down list with a name on the left.
fn pick<T: Choice>(ui: &Ui, baseline: f32, name: &str, current: T) -> Option<T> {
    text(ui, LEFT, baseline, name, LABEL);
    options(ui, baseline, name, current)
}

fn options<T: Choice>(ui: &Ui, baseline: f32, id: &str, current: T) -> Option<T> {
    let labels: Vec<_> = T::ALL.iter().map(|(_, label)| *label).collect();
    menu(ui, id, baseline, current.label(), &labels).map(|i| T::ALL[i].0)
}

/// Tell the scroll area how much of it the tab fills.
fn fill(ui: &mut Ui, height: f32) {
    ui.allocate_space(vec2(RIGHT - LEFT, height));
}

fn sensors(ui: &mut Ui, view: &mut View, controls: &mut Controls, state: &mut Value) -> bool {
    let mut observe = false;
    let top = ui.max_rect().top();
    let mut y = top;
    for (i, key) in KEYS.into_iter().enumerate() {
        let (name, unit, range, step) = match key {
            "pm25" => ("PM2.5", "µg/m³", 0.0..=500., 1.),
            "tvoc" => ("tVOC", "ppb", 0.0..=5000., 1.),
            "co2" => ("CO₂", "ppm", 400.0..=5000., 1.),
            "humidity" => ("Humidity", "%", 0.0..=100., 1.),
            _ => ("Temperature", "°C", -10.0..=50., 0.1),
        };
        if i > 0 {
            divider(ui, y, DIVIDER);
        }
        let current = Controls::sensor(state, i);
        // The arrow keys change the same number.
        if let Some(value) = reading(state, i) {
            controls.live[i] = value;
        }
        let live = current == Sensor::Live && reading(state, i).is_some();
        let value = if live {
            let decimals = usize::from(step < 1.);
            format!("{:.decimals$} {unit}", controls.live[i])
        } else {
            format!("-- {unit}")
        };
        if !view.group(ui, title(y), name, NAME) {
            // A folded sensor still says what it reads.
            let value = if live { &value } else { current.label() };
            text_right(ui, RIGHT - 26., title(y), value, LABEL);
            y += HEAD;
            continue;
        }
        y += HEAD;
        let at = row(ui, &mut y, true);
        text(ui, LEFT, at, "State", LABEL);
        // Every sensor has its own lists and sliders.
        let picked = options(ui, at, name, current);
        let moved = measure(
            ui,
            &mut y,
            "Value",
            name,
            controls.live[i],
            range,
            step,
            live,
            &value,
        );
        if let Some(value) = moved {
            controls.live[i] = value;
        }
        if let Some(sensor) = picked.or(moved.map(|_| Sensor::Live)) {
            controls.set_sensor(state, i, sensor);
            observe = true;
        }
    }
    fill(ui, y - top);
    observe
}

/// From the middle of the name of a group down to its line, and as much up.
const UNDER: f32 = HEAD / 2.;

/// The baseline of the name of a group that starts at `top`.
fn title(top: f32) -> f32 {
    top + HEAD - UNDER + BASE
}

/// The place of the next control: its baseline in a row of `height` at `y`,
/// with a thin line after the one before.
fn row(ui: &Ui, y: &mut f32, first: bool) -> f32 {
    if !first {
        separator(ui, *y);
    }
    let baseline = *y + ROW / 2. + BASE;
    *y += ROW;
    baseline
}

/// A name, its slider below and the value next to it.
#[allow(clippy::too_many_arguments)]
fn measure(
    ui: &Ui,
    y: &mut f32,
    name: &str,
    id: &str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    step: f64,
    enabled: bool,
    shown: &str,
) -> Option<f64> {
    separator(ui, *y);
    let top = *y;
    *y += SLIDER;
    text(ui, LEFT, top + 27., name, LABEL);
    let moved = slider(ui, id, top + 48., value, range, step, enabled);
    text_right(ui, RIGHT, top + 53., shown, TEXT);
    moved
}

fn network(ui: &mut Ui, view: &mut View, controls: &mut Controls, app: &mut App) -> bool {
    let mut changed = false;
    let top = ui.max_rect().top();
    let mut y = top;
    if view.group(ui, title(y), "Wi-Fi", NAME) {
        y += HEAD;
        let at = row(ui, &mut y, true);
        if let Some(link) = pick(ui, at, "Signal", controls.link) {
            controls.set_link(app, link, Instant::now());
            changed = true;
        }
        let at = row(ui, &mut y, false);
        if let Some(scan) = pick(ui, at, "Scan results", controls.scan) {
            controls.scan = scan;
        }
        let at = row(ui, &mut y, false);
        if let Some(join) = pick(ui, at, "Joining", controls.join) {
            controls.join = join;
        }
    } else {
        y += HEAD;
    }
    divider(ui, y, DIVIDER);
    if view.group(ui, title(y), "Services", NAME) {
        y += HEAD;
        let at = row(ui, &mut y, true);
        if let Some(broker) = pick(ui, at, "MQTT", controls.broker) {
            controls.set_broker(app, broker);
            changed = true;
        }
        let at = row(ui, &mut y, false);
        if let Some(web) = pick(ui, at, "Web access", controls.web) {
            controls.set_web(app, web);
            changed = true;
        }
        let at = row(ui, &mut y, false);
        if let Some(update) = pick(ui, at, "Update", controls.update) {
            controls.set_update(app, update);
            changed = true;
        }
    } else {
        y += HEAD;
    }
    fill(ui, y - top);
    changed
}

fn device(
    ui: &mut Ui,
    view: &mut View,
    controls: &mut Controls,
    app: &mut App,
    state: &mut Value,
    observe: &mut bool,
) -> bool {
    let mut changed = false;
    let top = ui.max_rect().top();
    let mut y = top;
    if view.group(ui, title(y), "Power", NAME) {
        y += HEAD;
        let at = row(ui, &mut y, true);
        if let Some(supply) = pick(ui, at, "Power source", controls.supply) {
            controls.set_supply(app, supply);
            changed = true;
        }
        let battery = app.battery.unwrap_or_default();
        let level = f64::from(battery);
        let shown = format!("{battery} %");
        let name = "Battery level";
        let moved = measure(
            ui,
            &mut y,
            name,
            "battery",
            level,
            0.0..=100.,
            1.,
            true,
            &shown,
        );
        if let Some(level) = moved {
            app.battery = Some(level as u8);
            changed = true;
        }
    } else {
        y += HEAD;
    }
    divider(ui, y, DIVIDER);
    if view.group(ui, title(y), "Time & language", NAME) {
        y += HEAD;
        let mut clock = !app.screen.clock_unavailable;
        let at = row(ui, &mut y, true);
        let toggled = checkbox(ui, at, "Clock is set", clock);
        clock ^= toggled;
        let hours = controls.clock;
        let shown = format!("{hours:.2} h");
        let name = "Time offset";
        let moved = measure(
            ui,
            &mut y,
            name,
            "offset",
            hours,
            0.0..=24.,
            0.25,
            clock,
            &shown,
        );
        if toggled || moved.is_some() {
            controls.set_clock(state, moved.unwrap_or(hours), clock);
            *observe = true;
        }
        // The LCD font of the simulator has no Chinese characters.
        let locales: Vec<_> = Locale::ALL.into_iter().filter(|l| !l.chinese()).collect();
        let names: Vec<_> = locales.iter().map(|locale| locale.name()).collect();
        let current = app.screen.prefs.locale.name();
        let at = row(ui, &mut y, false);
        text(ui, LEFT, at, "Language", LABEL);
        if let Some(i) = menu(ui, "Language", at, current, &names) {
            app.screen.prefs.locale = locales[i];
            changed = true;
        }
        let error = &mut app.screen.save_error;
        let at = row(ui, &mut y, false);
        if checkbox(ui, at, "Settings cannot be saved", *error) {
            *error = !*error;
            changed = true;
        }
    } else {
        y += HEAD;
    }
    fill(ui, y - top);
    changed
}

/// `theirs` is the journal of the monitor while the display shows it.
fn logs(ui: &mut Ui, view: &mut View, ours: &[Entry], theirs: Option<&[Entry]>) {
    if !view.group(ui, title(TOP), "Messages", NAME) {
        return;
    }
    let mut top = TOP + HEAD;
    if theirs.is_some() {
        let bottom = top + HEAD;
        divider(ui, bottom, FAINT);
        let mut x = LEFT;
        for (own, name) in [(false, "Monitor"), (true, "Simulator")] {
            let baseline = top + HEAD / 2. + BASE;
            if tab_name(ui, x, baseline, bottom, name, view.own_log == own) {
                view.own_log = own;
                view.unfolded = None;
                ui.ctx().request_repaint();
            }
            x += width(ui, name) + 24.;
        }
        top = bottom + 1.;
    }
    let log = theirs.filter(|_| !view.own_log).unwrap_or(ours);
    let area = Rect::from_min_max(pos2(0., top), pos2(WIDTH, view.bottom()));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
    // Nothing that scrolls away shows over the line.
    ui.set_clip_rect(area);
    if log.is_empty() {
        let note = "No messages yet. Write one from the code of a screen with air_journal::report!";
        wrapped(&ui, LEFT, area.top() + 21., note, LABEL);
        return;
    }
    ScrollArea::vertical()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(&mut ui, |ui| {
            let top = ui.max_rect().top();
            let mut y = top;
            for (i, entry) in log.iter().enumerate() {
                if i > 0 {
                    divider(ui, y, FAINT);
                }
                let open = view.unfolded == Some(i);
                let (height, clicked) = log_entry(ui, i, y, entry, open);
                if clicked {
                    view.unfolded = (!open).then_some(i);
                    ui.ctx().request_repaint();
                }
                y += height;
            }
            fill(ui, y - top);
        });
}

const NAMES: [&str; 6] = [
    "Home",
    "Power menu",
    "Screen saver",
    "First setup",
    "Screen off",
    "USB install",
];

/// The place in `NAMES` of the screen the display shows.
fn shown_screen(app: &App) -> Option<usize> {
    let page = app.navigation.page;
    let offer = app.maintenance.installation.phase == Phase::Offer;
    match app.screen.mode {
        Mode::Saver => Some(2),
        Mode::Off => Some(4),
        Mode::Active if app.power != Power::Closed => Some(1),
        Mode::Active if page == Page::Installation || offer => Some(5),
        Mode::Active if page == Page::Sensors => Some(0),
        Mode::Active if app.guide_pending() => Some(3),
        Mode::Active => None,
    }
}

/// The name of the screen on the display: one of the list, else its page.
pub fn screen_name(app: &App) -> String {
    if let Some(shown) = shown_screen(app) {
        return NAMES[shown].into();
    }
    // `DateTime(Zone)` becomes `Date time`.
    let page = format!("{:?}", app.navigation.page);
    let mut name = String::new();
    for c in page.chars().take_while(char::is_ascii_alphanumeric) {
        if c.is_ascii_uppercase() && !name.is_empty() {
            name.push(' ');
            name.push(c.to_ascii_lowercase());
        } else {
            name.push(c);
        }
    }
    name
}

fn screens(ui: &Ui, view: &mut View, app: &mut App) -> bool {
    let top = view.bottom();
    divider(ui, top, DIVIDER);
    if !view.group(ui, title(top), "Screens", NAME) {
        return false;
    }
    let shown = shown_screen(app);
    let mut picked = None;
    for (i, name) in NAMES.into_iter().enumerate() {
        let row = top + HEAD + 8. + LINK * (i / 2) as f32;
        let style = match shown == Some(i) {
            true => Style::Primary,
            false => Style::Secondary,
        };
        if button(ui, cell(i % 2, 2, row + LINK / 2.), name, style) {
            picked = Some(i);
        }
    }
    let Some(picked) = picked else {
        return false;
    };
    wake(app);
    match picked {
        0 => {
            app.navigation.page = Page::Sensors;
            app.navigation.scroll = 0.;
        }
        1 => app.power = Power::Menu,
        2 => app.screen.show_saver(),
        3 => app.begin_guide(),
        4 => app.screen.mode = Mode::Off,
        _ => Controls::offer_install(app),
    }
    true
}

/// Leave whatever covers the pages before opening one.
fn wake(app: &mut App) {
    app.power = Power::Closed;
    app.maintenance.installation.phase = Phase::Hidden;
    let now = app.navigation.motion.now;
    app.screen.wake(now);
    app.navigation.motion.cancel();
}
