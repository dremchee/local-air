#![forbid(unsafe_code)]
use air_display::input::geometry::point;
use air_display::ui::{BootLogo, BOOT_DURATION};
use air_display::{
    history, nav::Page, system::Supply, touch::Pointer, Pixel, Preview, Result, SIDE,
};
use egui::{pos2, Pos2};
use serde_json::Value;
use softbuffer::{Context, Surface};
use std::{
    fs,
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{Window, WindowId},
};

mod addon;
mod controls;
mod log;
mod sidebar;
mod stand;
mod tour;
mod usb;

enum Source {
    Offline { day: Value, month: Value },
    Usb(Box<usb::Connection>),
}

struct Demo {
    ui: Preview,
    /// The readings the demo shows, changed by keys in the add-on emulator.
    state: Value,
    addon: Option<addon::Addon>,
    /// The simulated device of the side panel. The tour and tests have none.
    controls: Option<controls::Controls>,
    weather: air_display::outdoor::Service,
    source: Source,
    pixels: Vec<Pixel>,
}

impl Demo {
    fn usb() -> Result<Self> {
        let mut ui = Preview::new()?;
        ui.app.sync_display_time(None);
        ui.app
            .editors
            .weather
            .load(air_display::weather_provider::Config::initial());
        Ok(Self {
            ui,
            state: Value::Null,
            addon: None,
            controls: None,
            weather: Default::default(),
            source: Source::Usb(Box::new(usb::Connection::new())),
            pixels: vec![[0; 4]; SIDE * SIDE],
        })
    }

    fn label(&self) -> &'static str {
        match &self.source {
            Source::Offline { .. } => "Демо",
            Source::Usb(connection) => connection.label,
        }
    }

    fn poll(&mut self, now: Instant) -> bool {
        match &mut self.source {
            Source::Offline { .. } => {
                let reloaded = self
                    .addon
                    .as_mut()
                    .is_some_and(|addon| addon.poll(&mut self.ui, now));
                if reloaded {
                    return true;
                }
                if let Some(controls) = &mut self.controls {
                    if controls.tick(&mut self.ui.app, now) {
                        return true;
                    }
                }
                // Fixtures stay offline even when the editor is exercised.
                let nav = &mut self.ui.app;
                if let Some((ticket, _)) = nav.editors.weather.take_check() {
                    return nav.editors.weather.checked(ticket, false);
                }
                if nav.editors.weather.take_save().is_some() {
                    nav.weather_saved(true);
                    return true;
                }
                self.controls.is_none() && demo_wifi(nav)
            }
            Source::Usb(connection) => {
                let updated = connection.poll(&mut self.ui.app, now);
                self.weather.update(&mut self.ui.app, now) || updated
            }
        }
    }

    fn new(dir: &Path) -> Result<Self> {
        let (state, day, month) = Self::load(dir)?;
        let mut demo = Self::from_data(state, day, month)?;
        // The example extension packages, under Settings > Add-ons. The
        // tour and the tests leave them out, so the site screens stay stock.
        demo.ui
            .egui
            .load_packages(&mut demo.ui.app, &dir.join("packages"));
        Ok(demo)
    }

    /// The demo of the window, with the side panel.
    fn with_controls(dir: &Path) -> Result<Self> {
        let mut demo = Self::new(dir)?;
        demo.controls = Some(controls::Controls::new(
            &mut demo.ui.app,
            &demo.state,
            Instant::now(),
        ));
        Ok(demo)
    }

    /// The simulated day with the weather example moved to its end.
    fn load(dir: &Path) -> Result<(Value, Value, Value)> {
        let read = |name: &str| -> Result<Value> {
            Ok(serde_json::from_slice(&fs::read(dir.join(name))?)?)
        };
        let mut state = read("state.json")?;
        if state["simulated"] != true || state["now_ms"] != 86_400_000 {
            return Err("expected one simulated day".into());
        }
        // Move the weather example forward by the day of indoor history.
        let mut forecast = read("forecast/ready.json")?["forecast"].take();
        let advance = |v: &mut Value| -> Result<()> {
            *v = (v.as_i64().ok_or("missing forecast timestamp")? + 86_400).into();
            Ok(())
        };
        for key in ["clock_s", "issued_s"] {
            advance(&mut forecast[key])?;
        }
        for key in ["hourly", "daily"] {
            for item in forecast[key].as_array_mut().ok_or("missing forecast")? {
                advance(&mut item["at_s"])?;
            }
        }
        state["forecast"] = forecast;
        Ok((state, read("24h.json")?, read("30d.json")?))
    }

    fn from_data(state: Value, day: Value, month: Value) -> Result<Self> {
        let mut ui = Preview::new()?;
        ui.app.battery = Some(83);
        ui.app.supply = Some(Supply::Charging);
        ui.app.screen.prefs.pm25.enabled = true;
        ui.app.load_broker_profile(Default::default());
        ui.app.observe(&state)?;
        Ok(Self {
            ui,
            state,
            addon: None,
            controls: None,
            weather: Default::default(),
            source: Source::Offline { day, month },
            pixels: vec![[0; 4]; SIDE * SIDE],
        })
    }
    fn render(&mut self) -> Result<()> {
        if let (Source::Offline { day, month }, Some(window)) =
            (&self.source, self.ui.app.history_request())
        {
            self.ui.app.set_history(match window {
                history::Window::Day => day,
                history::Window::Month => month,
            })?;
        }
        self.ui.render(&mut self.pixels)
    }
    /// Change the reading the add-on emulator selected and show it.
    fn change_reading(&mut self, steps: i32) {
        let Some(addon) = &self.addon else { return };
        addon.change(&mut self.state, steps);
        if let Err(e) = self.ui.app.observe(&self.state) {
            eprintln!("preview: {e}");
        }
    }
    fn swipe(&mut self, right: bool, now: Duration) {
        let (from, to) = if right { (100., 620.) } else { (620., 100.) };
        let nav = &mut self.ui.app;
        nav.input_at(Pointer::button(from, 350., true), now);
        nav.input_at(Pointer::Move(point(to, 350.)), now);
        nav.input_at(Pointer::button(to, 350., false), now);
    }
}

enum Backend {
    Local(Box<Demo>),
    Stand(stand::Stand),
}

struct App {
    backend: Backend,
    start: Instant,
    boot: Option<(Instant, BootLogo)>,
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    sidebar: Option<sidebar::Sidebar>,
    cursor: Option<Pos2>,
    down: bool,
    /// The pointer is over the side panel, or a drag began there.
    aside: bool,
    aside_down: bool,
    pinch: Option<(f32, f32)>,
    last_title: Option<String>,
}
impl App {
    fn draw(&mut self, window: &Window) -> Result<()> {
        let size = window.inner_size();
        let (Ok(w), Ok(h)) = (size.width.try_into(), size.height.try_into()) else {
            return Ok(());
        };
        // The square display fills the height. The side panel takes the rest.
        let side = if self.sidebar.is_some() {
            size.height.min(size.width) as usize
        } else {
            size.width as usize
        };
        if let (Some(sidebar), Backend::Local(demo)) = (&mut self.sidebar, &mut self.backend) {
            let panel = [size.width as usize - side, size.height as usize];
            let stale = sidebar.pixels.len() != panel[0] * panel[1];
            if let Some(controls) = &mut demo.controls {
                let log = demo.addon.as_ref().map(|addon| addon.log.as_slice());
                let app = &mut demo.ui.app;
                let stale = sidebar.changed(controls, app, &demo.state, log) || stale;
                if panel[0] > 0 && (stale || sidebar.pending(Instant::now())) {
                    let scale = size.height as f32 / SIDE as f32;
                    sidebar.draw(panel, scale, controls, app, &mut demo.state, log);
                }
            }
        }
        let pixels = match &mut self.backend {
            Backend::Local(demo) => {
                if self.boot.is_none() {
                    demo.render()?;
                }
                &demo.pixels
            }
            Backend::Stand(lcd) => &lcd.pixels,
        };
        let surface = self.surface.as_mut().unwrap();
        surface.resize(w, h)?;
        let mut buffer = surface.buffer_mut()?;
        let width = size.width as usize;
        for (y, row) in buffer.chunks_exact_mut(width).enumerate() {
            let start = y * SIDE / size.height as usize * SIDE;
            let (display, panel) = row.split_at_mut(side);
            for (x, pixel) in display.iter_mut().enumerate() {
                let [b, g, r, _] = pixels[start + x * SIDE / side];
                *pixel = u32::from_le_bytes([b, g, r, 0]);
            }
            if let Some(sidebar) = &self.sidebar {
                let from = y * (width - side);
                for (pixel, [b, g, r, _]) in panel.iter_mut().zip(&sidebar.pixels[from..]) {
                    *pixel = u32::from_le_bytes([*b, *g, *r, 0]);
                }
            }
        }
        buffer.present()?;
        if self.boot.is_some() {
            return Ok(());
        }
        let Backend::Local(demo) = &self.backend else {
            return Ok(());
        };
        let page = demo.ui.app.navigation.page;
        let full = if let Some(addon) = &demo.addon {
            format!(
                "Local Air emulator   /   {}     —     {}   ·   1–5 reading, ↑↓ value, 0 no data, Esc home",
                addon.status,
                addon.reading_line(&demo.state)
            )
        } else {
            let title = match page {
                Page::Sensors => "Показания   ·   ← меню    → сводка",
                Page::Quick => "Быстрое меню   ·   → показания",
                Page::Summary => "Сводка   ·   ← показания",
                Page::History => "Масштаб двумя пальцами   ·   Esc на главный экран",
                _ => "Esc  ·  на главный экран",
            };
            format!("Local Air   /   {}     —     {title}", demo.label())
        };
        if self.last_title.as_ref() != Some(&full) {
            window.set_title(&full);
            self.last_title = Some(full);
        }
        Ok(())
    }
}
impl App {
    /// Give the side panel the events over it. True when it took `event`.
    fn sidebar_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let Some(sidebar) = &mut self.sidebar else {
            return false;
        };
        let scale = window.inner_size().height.max(1) as f64 / SIDE as f64;
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let at = pos2(
                    (position.x / scale) as f32 - SIDE as f32,
                    (position.y / scale) as f32,
                );
                let aside = self.aside_down || (at.x >= 0. && !self.down);
                let left = self.aside && !aside;
                self.aside = aside;
                self.cursor = Some(pos2(at.x + SIDE as f32, at.y));
                if left {
                    sidebar.input(egui::Event::PointerGone);
                    window.request_redraw();
                }
                if aside {
                    sidebar.input(egui::Event::PointerMoved(at));
                }
                aside
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if self.aside => {
                let Some(at) = self.cursor else { return true };
                self.aside_down = *state == ElementState::Pressed;
                sidebar.input(egui::Event::PointerButton {
                    pos: pos2(at.x - SIDE as f32, at.y),
                    button: egui::PointerButton::Primary,
                    pressed: self.aside_down,
                    modifiers: Default::default(),
                });
                true
            }
            WindowEvent::MouseWheel { delta, .. } if self.aside => {
                let (unit, delta) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        (egui::MouseWheelUnit::Line, egui::vec2(*x, *y))
                    }
                    MouseScrollDelta::PixelDelta(by) => (
                        egui::MouseWheelUnit::Point,
                        egui::vec2((by.x / scale) as f32, (by.y / scale) as f32),
                    ),
                };
                sidebar.input(egui::Event::MouseWheel {
                    unit,
                    delta,
                    phase: egui::TouchPhase::Move,
                    modifiers: Default::default(),
                });
                true
            }
            WindowEvent::CursorLeft { .. } if self.aside && !self.aside_down => {
                self.aside = false;
                sidebar.input(egui::Event::PointerGone);
                true
            }
            _ => false,
        }
    }
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut width = SIDE as f32;
        if matches!(&self.backend, Backend::Local(demo) if demo.controls.is_some()) {
            self.sidebar = Some(sidebar::Sidebar::new());
            width += sidebar::WIDTH;
        }
        let attrs = Window::default_attributes()
            .with_title(match &self.backend {
                Backend::Local(demo) => format!("Local Air  ·  {}", demo.label()),
                Backend::Stand(_) => {
                    "CGS1  ·  Docker ARMv7     —     Пробел  ·  часы      Esc  ·  показания".into()
                }
            })
            .with_inner_size(LogicalSize::new(width, SIDE as f32))
            .with_resizable(false);
        let window = Rc::new(el.create_window(attrs).expect("preview window"));
        let context = Context::new(window.clone()).expect("window context");
        self.surface = Some(Surface::new(&context, window.clone()).expect("display surface"));
        if let Backend::Local(demo) = &mut self.backend {
            let logo = BootLogo::new(&mut demo.pixels).expect("boot logo");
            self.boot = Some((Instant::now(), logo));
        }
        window.request_redraw();
        self.window = Some(window);
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(window) = self.window.clone() else {
            return;
        };
        if self.boot.is_none() && self.sidebar_event(&window, &event) {
            window.request_redraw();
            return;
        }
        let now = self.start.elapsed();
        let input = match event {
            WindowEvent::CloseRequested => {
                el.exit();
                return;
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.draw(&window) {
                    eprintln!("preview: {e}");
                    el.exit();
                }
                return;
            }
            _ if self.boot.is_some() => return,
            WindowEvent::CursorMoved { position, .. } => {
                let size = window.inner_size();
                let point = pos2(
                    (position.x * SIDE as f64 / size.height.max(1) as f64) as f32,
                    (position.y * SIDE as f64 / size.height.max(1) as f64) as f32,
                );
                self.cursor = Some(point);
                if !self.down {
                    return;
                }
                Pointer::Move(point.into())
            }
            WindowEvent::PinchGesture { delta, phase, .. } if !self.down => {
                let Backend::Local(demo) = &mut self.backend else {
                    return;
                };
                let nav = &mut demo.ui.app;
                if phase == TouchPhase::Started {
                    let Some(point) = self.cursor else { return };
                    self.pinch = nav
                        .begin_pinch(point.into(), 1., now)
                        .then_some((point.x, 1.));
                }
                if let Some((x, span)) = &mut self.pinch {
                    if delta.is_finite() && delta != 0. && phase != TouchPhase::Cancelled {
                        *span *= (1. + delta as f32).clamp(0.1, 10.);
                        nav.pinch_to(*x, *span, now);
                    }
                    if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                        nav.end_pinch();
                        self.pinch = None;
                    }
                    window.request_redraw();
                }
                return;
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                let Some(point) = self.cursor else { return };
                let pressed = state == ElementState::Pressed;
                if self.down == pressed {
                    return;
                }
                self.down = pressed;
                Pointer::button(point.x, point.y, pressed)
            }
            WindowEvent::Focused(false) if self.down || self.pinch.is_some() => {
                self.pinch = None;
                self.down = false;
                Pointer::Cancel
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed() && !event.repeat && !self.down =>
            {
                let demo = match &mut self.backend {
                    Backend::Local(demo) => demo,
                    Backend::Stand(lcd) => {
                        let command = match event.logical_key {
                            Key::Named(NamedKey::Escape) => "home",
                            Key::Named(NamedKey::Space) => "flip",
                            _ => return,
                        };
                        if let Err(e) = lcd.key(command) {
                            eprintln!("stand: {e}");
                            el.exit();
                        }
                        return;
                    }
                };
                match event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        let nav = &mut demo.ui.app;
                        nav.screen.wake(now);
                        nav.input_at(Pointer::Cancel, now);
                        nav.navigation.motion.cancel();
                        nav.navigation.page = Page::Sensors;
                        nav.navigation.scroll = 0.;
                    }
                    Key::Named(dir @ (NamedKey::ArrowRight | NamedKey::ArrowLeft))
                        if demo.ui.app.navigation.page.is_home() =>
                    {
                        demo.swipe(dir == NamedKey::ArrowRight, now);
                    }
                    Key::Named(dir @ (NamedKey::ArrowUp | NamedKey::ArrowDown))
                        if demo.addon.is_some() =>
                    {
                        demo.change_reading(if dir == NamedKey::ArrowUp { 1 } else { -1 });
                    }
                    Key::Character(ref text) if demo.addon.is_some() => match text.as_str() {
                        "0" => demo.change_reading(0),
                        digit @ ("1" | "2" | "3" | "4" | "5") => {
                            if let Some(addon) = &mut demo.addon {
                                addon.reading = digit.parse::<usize>().unwrap_or(1) - 1;
                            }
                        }
                        _ => return,
                    },
                    _ => return,
                }
                window.request_redraw();
                return;
            }
            _ => return,
        };
        match &mut self.backend {
            Backend::Local(demo) => {
                demo.ui.app.input_at(input, now);
                window.request_redraw();
            }
            Backend::Stand(lcd) => {
                if let Err(e) = lcd.pointer(input) {
                    eprintln!("stand: {e}");
                    el.exit();
                }
            }
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let (Some((start, logo)), Backend::Local(demo)) = (&mut self.boot, &mut self.backend) {
            let elapsed = start.elapsed();
            if elapsed < BOOT_DURATION {
                if logo.advance(&mut demo.pixels, elapsed).expect("boot frame") {
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
                el.set_control_flow(ControlFlow::WaitUntil(*start + logo.next_frame()));
                return;
            }
            self.boot = None;
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        let aside = self
            .sidebar
            .as_ref()
            .is_some_and(|sidebar| sidebar.pending(Instant::now()));
        let (redraw, interval) = match &mut self.backend {
            Backend::Local(demo) => {
                let active = demo.ui.app.tick_ui(self.start.elapsed())
                    || demo.ui.egui.saver_animating(&demo.ui.app)
                    || self.down;
                (
                    demo.poll(Instant::now()) || active || aside,
                    if active || aside { 16 } else { 100 },
                )
            }
            Backend::Stand(lcd) => match lcd.poll() {
                Ok(changed) => (changed, 8),
                Err(e) => {
                    eprintln!("stand: {e}");
                    el.exit();
                    return;
                }
            },
        };
        if redraw {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(interval),
        ));
    }
}

// Sample networks for the offline demo; joining or forgetting is unavailable.
fn demo_wifi(nav: &mut air_display::app::App) -> bool {
    use air_display::wifi::{Command, Event, Failure, Network, Security};
    let event = match nav.connectivity.wifi.take_request() {
        None => return false,
        Some(Command::Scan) => {
            let network = |ssid: &str, signal, connected, away| Network {
                ssid: ssid.into(),
                signal,
                security: Security::Wpa2,
                saved: connected || away,
                connected,
                away,
                ..Default::default()
            };
            Event::Networks(vec![
                network("Home Wi-Fi", 4, true, false),
                network("Neighbour", 2, false, false),
                network("Dacha", 1, false, true),
            ])
        }
        Some(_) => Event::Error(Failure::Unavailable),
    };
    nav.wifi_reply(event)
}

fn main() -> Result<()> {
    let dir = std::env::current_exe()?
        .parent()
        .ok_or("missing executable")?
        .join("../Resources");
    let mut args = std::env::args().skip(1);
    let backend = match args.next().as_deref() {
        Some("--usb") => {
            let mut demo = Demo::usb()?;
            if args.next().as_deref() == Some("--month") {
                demo.ui.app.navigation.selected = 2;
                demo.ui.app.open_history(history::Window::Month);
            }
            Backend::Local(Box::new(demo))
        }
        Some("--tour") => {
            let mut path = || {
                args.next()
                    .map(std::path::PathBuf::from)
                    .ok_or("usage: --tour DATA SCRIPT OUT [SCENE]")
            };
            let (data, script, out) = (path()?, path()?, path()?);
            return tour::run(&data, &script, &out, args.next().as_deref());
        }
        Some("--addon") => {
            let folder = args.next().ok_or("usage: --addon DIR")?;
            let mut demo = Demo::with_controls(&dir)?;
            demo.addon = Some(addon::Addon::new(std::path::PathBuf::from(folder)));
            Backend::Local(Box::new(demo))
        }
        Some("--stand") => Backend::Stand(stand::Stand::connect(
            &args.next().ok_or("missing container ID")?,
        )?),
        _ => Backend::Local(Box::new(Demo::with_controls(&dir)?)),
    };
    let mut app = App {
        backend,
        start: Instant::now(),
        boot: None,
        window: None,
        surface: None,
        sidebar: None,
        cursor: None,
        down: false,
        aside: false,
        aside_down: false,
        pinch: None,
        last_title: None,
    };
    EventLoop::new()?.run_app(&mut app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_navigation() -> Result<()> {
        let Some(dir) = std::env::var_os("DEMO_DATA") else {
            eprintln!("Run scripts/preview-mac.sh --check with the simulated day");
            return Ok(());
        };
        replay(Demo::new(Path::new(&dir))?)
    }

    #[test]
    #[ignore = "requires a CGS1 on USB"]
    fn replay_usb() -> Result<()> {
        let mut demo = Demo::usb()?;
        wait_until(&mut demo, |d| cycle(d).is_some())?;
        replay(demo)
    }

    fn cycle(demo: &Demo) -> Option<u64> {
        match &demo.source {
            Source::Usb(connection) => connection.sequence("temperature"),
            Source::Offline { .. } => None,
        }
    }

    fn wait_until(demo: &mut Demo, mut ready: impl FnMut(&Demo) -> bool) -> Result<()> {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            demo.poll(Instant::now());
            if ready(demo) {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(format!("preview timed out ({})", demo.label()).into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn tap(demo: &mut Demo, now: &mut Duration, x: f32, y: f32) -> Result<()> {
        for down in [true, false] {
            *now += Duration::from_millis(32);
            demo.ui.app.input_at(Pointer::button(x, y, down), *now);
        }
        demo.render()
    }

    fn replay(mut demo: Demo) -> Result<()> {
        let mut now = Duration::from_secs(1);
        demo.render()?;
        assert_eq!(demo.ui.app.navigation.page, Page::Sensors);
        tap(&mut demo, &mut now, 180., 635.)?;
        now += Duration::from_secs(1);
        demo.ui.app.tick_ui(now);
        demo.render()?;
        assert_eq!(
            air_display::KEYS[demo.ui.app.navigation.selected],
            "temperature"
        );
        for (right, expected) in [
            (true, Page::Summary),
            (false, Page::Sensors),
            (false, Page::Quick),
            (true, Page::Sensors),
        ] {
            demo.swipe(right, now);
            now += Duration::from_secs(1);
            demo.ui.app.tick_ui(now);
            demo.render()?;
            assert_eq!(demo.ui.app.navigation.page, expected);
            if expected == Page::Summary {
                tap(&mut demo, &mut now, 360., 430.)?;
                assert_eq!(demo.ui.app.navigation.page, Page::Forecast);
                // A fresh device sample must not dismiss the weather screen,
                // even if there is no configured forecast server.
                if matches!(demo.source, Source::Usb(_)) {
                    let before = cycle(&demo).expect("first device sample");
                    wait_until(&mut demo, |d| cycle(d).is_some_and(|seq| seq > before))?;
                    demo.render()?;
                    assert_eq!(demo.ui.app.navigation.page, Page::Forecast);
                }
                tap(&mut demo, &mut now, 60., 60.)?;
                assert_eq!(demo.ui.app.navigation.page, Page::Summary);
            }
            assert_eq!(
                air_display::KEYS[demo.ui.app.navigation.selected],
                "temperature"
            );
        }
        let y = demo.ui.app.history_button_y() + 40.;
        for (x, y, period) in [
            (655., y, history::Window::Day),
            (530., 655., history::Window::Month),
            (170., 655., history::Window::Day),
        ] {
            tap(&mut demo, &mut now, x, y)?;
            assert_eq!(demo.ui.app.navigation.page, Page::History);
            assert_eq!(demo.ui.app.history.window, period);
            if matches!(demo.source, Source::Usb(_)) {
                wait_until(&mut demo, |d| d.ui.app.history_request().is_none())?;
                demo.render()?;
            }
            assert_eq!(demo.ui.app.history_request(), None);
            assert!(demo.ui.app.begin_pinch(pos2(360., 410.).into(), 1., now));
            assert!(demo.ui.app.pinch_to(360., 0.1, now));
            demo.render()?;
            assert_eq!(demo.ui.app.navigation.scroll, 0.);
            assert!(demo.ui.app.pinch_to(360., 1., now));
            demo.render()?;
            assert!(demo.ui.app.navigation.scroll > 0.);
            assert!(demo.ui.app.end_pinch());
            assert_eq!(demo.ui.app.history_request(), None);
        }
        Ok(())
    }
}
