//! The side panel of the simulator window. It draws the controls with egui
//! in the scale of the display and changes `Controls` and the readings.
//! The tabs hold groups that fold. The screens stay at the bottom.
use crate::{
    controls::{Choice, Controls, Sensor},
    log::Entry,
};
use air_display::{
    app::{installation::Phase, App},
    locale::Locale,
    nav::Page,
    screen::Mode,
    system::Power,
    Pixel, KEYS,
};
use egui::{
    pos2, vec2, CentralPanel, Color32, Context, Event, FontData, FontDefinitions, FontFamily,
    Frame, Pos2, RawInput, Rect, ScrollArea, Ui, UiBuilder, ViewportId, Visuals,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use serde_json::Value;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;
mod widgets;
use widgets::*;

pub use widgets::WIDTH;
/// The line under the tabs.
const TOP: f32 = 60.;
/// The line above the screens, with the group open and folded.
const SCREENS: [f32; 2] = [520., 656.];
/// The height of a folded group, and of a sensor open and folded.
const FOLDED: f32 = 68.;
const SENSOR: [f32; 2] = [92., 60.];
const FONT: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    Sensors,
    Network,
    Device,
    Logs,
}

/// What the panel shows besides the device.
struct View {
    tab: Tab,
    /// The names of the folded groups.
    folded: Vec<&'static str>,
    errors_only: bool,
    /// The log entry shown in full.
    unfolded: Option<usize>,
}

impl View {
    /// The line above the screens.
    fn bottom(&self) -> f32 {
        SCREENS[usize::from(self.folded.contains(&"Screens"))]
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
        open
    }
}

pub struct Sidebar {
    ctx: Context,
    view: View,
    /// A hash of the values drawn last.
    shown: u64,
    engine: EguiSoftwareRender,
    pub pixels: Vec<Pixel>,
    events: Vec<Event>,
    start: Instant,
    /// When egui wants another frame, for hover and folding animations.
    repaint: Option<Instant>,
}

impl Sidebar {
    pub fn new() -> Self {
        let ctx = Context::default();
        let mut fonts = FontDefinitions::empty();
        fonts
            .font_data
            .insert("roboto".into(), FontData::from_static(FONT).into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.insert(family, vec!["roboto".into()]);
        }
        ctx.set_fonts(fonts);
        ctx.set_visuals(Visuals::dark());
        ctx.all_styles_mut(|style| style.animation_time = 0.);
        Self {
            ctx,
            view: View {
                tab: Tab::Sensors,
                folded: Vec::new(),
                errors_only: false,
                unfolded: None,
            },
            shown: 0,
            engine: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
            pixels: Vec::new(),
            events: Vec::new(),
            start: Instant::now(),
            repaint: Some(Instant::now()),
        }
    }

    pub fn input(&mut self, event: Event) {
        self.events.push(event);
    }

    /// True when a value changed since the last call: by a key, on the
    /// display or in a running update.
    pub fn changed(
        &mut self,
        controls: &Controls,
        app: &App,
        state: &Value,
        log: Option<&[Entry]>,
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
        log.map(<[_]>::len).hash(&mut hasher);
        log.and_then(|log| log.last())
            .map(|entry| (&entry.time, &entry.details))
            .hash(&mut hasher);
        let shown = hasher.finish();
        std::mem::replace(&mut self.shown, shown) != shown
    }

    /// True when the panel has something new to draw.
    pub fn pending(&self, now: Instant) -> bool {
        !self.events.is_empty() || self.repaint.is_some_and(|at| now >= at)
    }

    /// Draw the panel into `pixels`, `size` physical pixels large. Returns
    /// true when a control changed the device.
    pub fn draw(
        &mut self,
        size: [usize; 2],
        scale: f32,
        controls: &mut Controls,
        app: &mut App,
        state: &mut Value,
        log: Option<&[Entry]>,
    ) -> bool {
        self.pixels.clear();
        self.pixels.resize(
            size[0] * size[1],
            [BACKGROUND.b(), BACKGROUND.g(), BACKGROUND.r(), 255],
        );
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(size[0] as f32, size[1] as f32) / scale,
            )),
            time: Some(self.start.elapsed().as_secs_f64()),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        input
            .viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(scale);
        let mut changed = false;
        let out = self.ctx.run_ui(input, |ui| {
            CentralPanel::default()
                .frame(Frame::new().fill(BACKGROUND))
                .show_inside(ui, |ui| {
                    changed = contents(ui, &mut self.view, controls, app, state, log);
                });
        });
        self.repaint = out
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .filter(|delay| *delay < Duration::from_secs(60))
            .map(|delay| Instant::now() + delay);
        let jobs = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        self.engine.render(
            &mut BufferMutRef::new(&mut self.pixels, size[0], size[1]),
            &jobs,
            &out.textures_delta,
            out.pixels_per_point,
        );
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
    log: Option<&[Entry]>,
) -> bool {
    let edge = Rect::from_min_size(Pos2::ZERO, vec2(0.8, ui.max_rect().height()));
    ui.painter().rect_filled(edge, 0., DIVIDER);
    tabs(ui, &mut view.tab);
    let mut observe = false;
    let mut changed = false;
    if view.tab == Tab::Logs {
        logs(ui, view, log);
    } else {
        let tab = view.tab;
        let area = Rect::from_min_max(pos2(0., TOP), pos2(WIDTH, view.bottom()));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
        ScrollArea::vertical()
            .id_salt(tab)
            .auto_shrink(false)
            .show(&mut ui, |ui| match tab {
                Tab::Sensors => observe = sensors(ui, view, controls, state),
                Tab::Network => changed = network(ui, view, controls, app),
                _ => changed = device(ui, view, controls, app, state, &mut observe),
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

fn tabs(ui: &Ui, active: &mut Tab) {
    divider(ui, TOP, DIVIDER);
    let tabs = [
        (Tab::Sensors, "Sensors"),
        (Tab::Network, "Network"),
        (Tab::Device, "Device"),
        (Tab::Logs, "Logs"),
    ];
    let widths = tabs.map(|(_, name)| width(ui, name));
    let gap = (RIGHT - LEFT - widths.iter().sum::<f32>()) / (tabs.len() - 1) as f32;
    let mut x = LEFT;
    for ((tab, name), width) in tabs.into_iter().zip(widths) {
        let color = if tab == *active {
            let line = Rect::from_min_size(pos2(x, TOP - 1.5), vec2(width, 2.));
            ui.painter().rect_filled(line, 0., Color32::WHITE);
            Color32::WHITE
        } else {
            LABEL
        };
        if link(ui, x, 36., name, color) {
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
            divider(ui, y, FAINT);
        }
        let current = Controls::sensor(state, i);
        // The arrow keys of the add-on emulator change the same number.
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
        let open = view.group(ui, y + 35., name, LABEL);
        if !open {
            let value = if live { &value } else { current.label() };
            text_right(ui, RIGHT, y + 35., value, TEXT);
            y += SENSOR[1];
            continue;
        }
        let picked = options(ui, y + 35., name, current);
        let moved = slider(ui, name, y + 62., controls.live[i], range, step, live);
        text_right(ui, RIGHT, y + 67., &value, if live { TEXT } else { LABEL });
        if let Some(value) = moved {
            controls.live[i] = value;
        }
        if let Some(sensor) = picked.or(moved.map(|_| Sensor::Live)) {
            controls.set_sensor(state, i, sensor);
            observe = true;
        }
        y += SENSOR[0];
    }
    fill(ui, y - top);
    observe
}

fn network(ui: &mut Ui, view: &mut View, controls: &mut Controls, app: &mut App) -> bool {
    let mut changed = false;
    let top = ui.max_rect().top();
    let mut y = top;
    if view.group(ui, y + 39., "Wi-Fi", NAME) {
        if let Some(link) = pick(ui, y + 89., "Signal", controls.link) {
            controls.set_link(app, link, Instant::now());
            changed = true;
        }
        if let Some(scan) = pick(ui, y + 143., "Scan results", controls.scan) {
            controls.scan = scan;
        }
        if let Some(join) = pick(ui, y + 197., "Joining", controls.join) {
            controls.join = join;
        }
        y += 230.;
    } else {
        y += FOLDED;
    }
    divider(ui, y, DIVIDER);
    if view.group(ui, y + 39., "Services", NAME) {
        if let Some(broker) = pick(ui, y + 89., "MQTT", controls.broker) {
            controls.set_broker(app, broker);
            changed = true;
        }
        if let Some(web) = pick(ui, y + 143., "Web access", controls.web) {
            controls.set_web(app, web);
            changed = true;
        }
        if let Some(update) = pick(ui, y + 197., "Update", controls.update) {
            controls.set_update(app, update);
            changed = true;
        }
        y += 230.;
    } else {
        y += FOLDED;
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
    if view.group(ui, y + 39., "Power", NAME) {
        if let Some(supply) = pick(ui, y + 85., "Power source", controls.supply) {
            controls.set_supply(app, supply);
            changed = true;
        }
        text(ui, LEFT, y + 131., "Battery level", LABEL);
        let battery = app.battery.unwrap_or_default();
        let level = f64::from(battery);
        if let Some(level) = slider(ui, "battery", y + 158., level, 0.0..=100., 1., true) {
            app.battery = Some(level as u8);
            changed = true;
        }
        text_right(ui, RIGHT, y + 163., &format!("{battery} %"), TEXT);
        y += 190.;
    } else {
        y += FOLDED;
    }
    divider(ui, y, DIVIDER);
    if view.group(ui, y + 39., "Time & language", NAME) {
        let mut clock = !app.screen.clock_unavailable;
        let toggled = checkbox(ui, y + 85., "Clock is set", clock);
        clock ^= toggled;
        text(ui, LEFT, y + 131., "Time offset", LABEL);
        let hours = controls.clock;
        let moved = slider(ui, "offset", y + 158., hours, 0.0..=24., 0.25, clock);
        text_right(ui, RIGHT, y + 163., &format!("{hours:.2} h"), TEXT);
        if toggled || moved.is_some() {
            controls.set_clock(state, moved.unwrap_or(hours), clock);
            *observe = true;
        }
        // The LCD font of the simulator has no Chinese characters.
        let locales: Vec<_> = Locale::ALL.into_iter().filter(|l| !l.chinese()).collect();
        let names: Vec<_> = locales.iter().map(|locale| locale.name()).collect();
        let current = app.screen.prefs.locale.name();
        text(ui, LEFT, y + 203., "Language", LABEL);
        if let Some(i) = menu(ui, "Language", y + 203., current, &names) {
            app.screen.prefs.locale = locales[i];
            changed = true;
        }
        let error = &mut app.screen.save_error;
        if checkbox(ui, y + 245., "Settings cannot be saved", *error) {
            *error = !*error;
            changed = true;
        }
        y += 270.;
    } else {
        y += FOLDED;
    }
    fill(ui, y - top);
    changed
}

fn logs(ui: &mut Ui, view: &mut View, log: Option<&[Entry]>) {
    const FILTERS: [&str; 2] = ["All events", "Errors"];
    let bottom = view.bottom();
    let filter = FILTERS[usize::from(view.errors_only)];
    if let Some(i) = menu(ui, "events", TOP + 39., filter, &FILTERS) {
        view.errors_only = i == 1;
        ui.ctx().request_repaint();
    }
    if !view.group(ui, TOP + 39., "Add-on", NAME) {
        return;
    }
    let area = Rect::from_min_max(pos2(0., TOP + FOLDED), pos2(WIDTH, bottom));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area));
    let entries: Vec<_> = log
        .unwrap_or_default()
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.error || !view.errors_only)
        .collect();
    if entries.is_empty() {
        let note = match log {
            None => "No add-on is open. Start the simulator with lair dev and a folder.",
            Some(_) => "No errors since the start.",
        };
        wrapped(&ui, LEFT, area.top() + 21., note, LABEL);
        return;
    }
    ScrollArea::vertical()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(&mut ui, |ui| {
            let top = ui.max_rect().top();
            let mut y = top;
            for (i, entry) in entries {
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

fn screens(ui: &Ui, view: &mut View, app: &mut App) -> bool {
    let top = view.bottom();
    divider(ui, top, DIVIDER);
    if !view.group(ui, top + 37., "Screens", NAME) {
        return false;
    }
    let shown = shown_screen(app);
    let mut picked = None;
    for (i, name) in NAMES.into_iter().enumerate() {
        let x = if i % 2 == 0 { LEFT } else { 172. };
        let y = top + 79. + 40. * (i / 2) as f32;
        let color = if shown == Some(i) {
            let dot = pos2(x + width(ui, name) + 10.4, y - 5.);
            ui.painter().circle_filled(dot, 2.6, Color32::WHITE);
            Color32::WHITE
        } else {
            NAME
        };
        if link(ui, x, y, name, color) {
            picked = Some(i);
        }
    }
    let Some(picked) = picked else {
        return false;
    };
    app.power = Power::Closed;
    app.maintenance.installation.phase = Phase::Hidden;
    let now = app.navigation.motion.now;
    app.screen.wake(now);
    app.navigation.motion.cancel();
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
