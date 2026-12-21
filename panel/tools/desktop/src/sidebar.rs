//! The side panel of the simulator window. It draws the controls with egui
//! in the scale of the display and changes `Controls` and the readings.
use crate::controls::{Choice, Controls, Sensor};
use air_display::{app::App, locale::Locale, nav::Page, system::Power, Pixel, KEYS};
use egui::{
    vec2, Align, CentralPanel, CollapsingHeader, Color32, ComboBox, Context, Event, FontData,
    FontDefinitions, FontFamily, Frame, Layout, Pos2, RawInput, Rect, ScrollArea, Slider, Ui,
    ViewportId, Visuals,
};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use serde_json::Value;
use std::time::{Duration, Instant};

pub const WIDTH: f32 = 320.;
const FIELD: f32 = 172.;
const BACKGROUND: Color32 = Color32::from_rgb(30, 32, 34);
const FONT: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");

pub struct Sidebar {
    ctx: Context,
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
        Self {
            ctx,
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
                .frame(Frame::new().fill(BACKGROUND).inner_margin(12.))
                .show_inside(ui, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        changed |= contents(ui, controls, app, state);
                    });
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

/// A label on the left and a control on the right.
fn row<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), add)
            .inner
    })
    .inner
}

/// A drop-down list. Returns the option picked now, the shown one included,
/// so a finished state can be started again.
fn pick<T: Choice>(ui: &mut Ui, name: &str, current: T) -> Option<T> {
    row(ui, name, |ui| {
        let mut picked = None;
        ComboBox::from_id_salt(name)
            .width(FIELD)
            .height(420.)
            .selected_text(current.label())
            .show_ui(ui, |ui| {
                for (choice, label) in T::ALL {
                    if ui.selectable_label(*choice == current, *label).clicked() {
                        picked = Some(*choice);
                    }
                }
            });
        picked
    })
}

fn section(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    CollapsingHeader::new(name)
        .default_open(true)
        .show_unindented(ui, add);
    ui.add_space(4.);
}

/// The title, range and shown decimals of a sensor.
fn scale(key: &str) -> (&'static str, std::ops::RangeInclusive<f64>, usize) {
    match key {
        "pm25" => ("PM2.5", 0.0..=500., 0),
        "tvoc" => ("tVOC", 0.0..=5000., 0),
        "co2" => ("CO2", 400.0..=5000., 0),
        "humidity" => ("Humidity", 0.0..=100., 0),
        _ => ("Temperature", -10.0..=50., 1),
    }
}

fn contents(ui: &mut Ui, controls: &mut Controls, app: &mut App, state: &mut Value) -> bool {
    ui.spacing_mut().slider_width = 104.;
    let now = Instant::now();
    let mut changed = false;
    let mut observe = false;
    section(ui, "Sensors", |ui| {
        for (i, key) in KEYS.into_iter().enumerate() {
            let (name, range, decimals) = scale(key);
            let current = Controls::sensor(state, i);
            if let Some(sensor) = pick(ui, name, current) {
                controls.set_sensor(state, i, sensor);
                observe = true;
            }
            if current != Sensor::Live {
                continue;
            }
            // The arrow keys of the add-on emulator change the same number.
            if let Some(value) = state["sensors"][key]["value"].as_f64() {
                controls.live[i] = value;
            }
            // The slider rounds what it shows. Keep the recorded reading
            // until the slider moves to another number.
            let scale = 10_f64.powi(decimals as i32);
            let rounded = (controls.live[i] * scale).round() / scale;
            let mut shown = rounded;
            let slider = Slider::new(&mut shown, range).fixed_decimals(decimals);
            row(ui, "", |ui| ui.add(slider));
            if shown != rounded {
                controls.live[i] = shown;
                controls.set_sensor(state, i, Sensor::Live);
                observe = true;
            }
        }
    });
    section(ui, "Network", |ui| {
        if let Some(link) = pick(ui, "Wi-Fi", controls.link) {
            controls.set_link(app, link, now);
            changed = true;
        }
        if let Some(scan) = pick(ui, "Scan finds", controls.scan) {
            controls.scan = scan;
        }
        if let Some(join) = pick(ui, "Joining", controls.join) {
            controls.join = join;
        }
        if let Some(broker) = pick(ui, "MQTT", controls.broker) {
            controls.set_broker(app, broker);
            changed = true;
        }
        if let Some(web) = pick(ui, "Web access", controls.web) {
            controls.set_web(app, web);
            changed = true;
        }
        if let Some(update) = pick(ui, "Update", controls.update) {
            controls.set_update(app, update);
            changed = true;
        }
    });
    section(ui, "Device", |ui| {
        if let Some(supply) = pick(ui, "Power", controls.supply) {
            controls.set_supply(app, supply);
            changed = true;
        }
        let mut battery = app.battery.unwrap_or_default();
        if row(ui, "Battery, %", |ui| {
            ui.add(Slider::new(&mut battery, 0..=100))
        })
        .changed()
        {
            app.battery = Some(battery);
            changed = true;
        }
        let mut hours = controls.clock;
        let mut clock = !app.screen.clock_unavailable;
        let moved = row(ui, "Clock, +h", |ui| {
            ui.add_enabled(clock, Slider::new(&mut hours, 0.0..=24.).step_by(0.25))
        });
        if moved.changed() | ui.checkbox(&mut clock, "Clock is set").changed() {
            controls.set_clock(state, hours, clock);
            observe = true;
        }
        changed |= language(ui, app);
        let error = &mut app.screen.save_error;
        changed |= ui.checkbox(error, "Settings cannot be saved").changed();
    });
    section(ui, "Show", |ui| {
        ui.horizontal_wrapped(|ui| {
            let mut show = |name: &str, act: &mut dyn FnMut(&mut App)| {
                if ui.button(name).clicked() {
                    app.power = Power::Closed;
                    let now = app.navigation.motion.now;
                    app.screen.wake(now);
                    app.navigation.motion.cancel();
                    act(app);
                    changed = true;
                }
            };
            show("Home", &mut |app| {
                app.navigation.page = Page::Sensors;
                app.navigation.scroll = 0.;
            });
            show("Screen saver", &mut |app| app.screen.show_saver());
            show("Screen off", &mut |app| {
                app.screen.mode = air_display::screen::Mode::Off;
            });
            show("Power button", &mut |app| app.power = Power::Menu);
            show("First setup", &mut App::begin_guide);
            show("USB install", &mut Controls::offer_install);
        });
    });
    if observe {
        if let Err(e) = app.observe(state) {
            eprintln!("simulator: {e}");
        }
    }
    changed | observe
}

fn language(ui: &mut Ui, app: &mut App) -> bool {
    let current = app.screen.prefs.locale;
    row(ui, "Language", |ui| {
        let mut changed = false;
        ComboBox::from_id_salt("language")
            .width(FIELD)
            .selected_text(current.name())
            .show_ui(ui, |ui| {
                // The bundled font has no Chinese characters.
                for locale in Locale::ALL.into_iter().filter(|l| !l.chinese()) {
                    if ui
                        .selectable_label(locale == current, locale.name())
                        .clicked()
                    {
                        app.screen.prefs.locale = locale;
                        changed = true;
                    }
                }
            });
        changed
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Demo;
    use egui::{pos2, PointerButton};
    use std::path::Path;

    #[test]
    fn a_click_picks_an_option_and_changes_the_reading() {
        let Some(dir) = std::env::var_os("DEMO_DATA") else {
            eprintln!("Run scripts/preview-mac.sh --check with the simulated day");
            return;
        };
        let mut demo = Demo::with_controls(Path::new(&dir)).unwrap();
        let mut controls = demo.controls.take().unwrap();
        let mut sidebar = Sidebar::new();
        let mut draw = |sidebar: &mut Sidebar| {
            sidebar.draw(
                [320, 720],
                1.,
                &mut controls,
                &mut demo.ui.app,
                &mut demo.state,
            )
        };
        // Drawing alone leaves the recorded readings as they are.
        assert!(!draw(&mut sidebar));
        // Open the first list, PM2.5, and click down through its options
        // until one of them reports a change.
        let mut click = |sidebar: &mut Sidebar, at| {
            let mut changed = false;
            sidebar.input(Event::PointerMoved(at));
            changed |= draw(sidebar);
            for pressed in [true, false] {
                sidebar.input(Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
                changed |= draw(sidebar);
            }
            changed
        };
        assert!(!click(&mut sidebar, pos2(200., 42.)));
        // The second option is below the first one.
        assert!(click(&mut sidebar, pos2(200., 85.)));
        assert!(Controls::sensor(&demo.state, 0) != Sensor::Live);
    }
}
