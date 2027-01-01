#![forbid(unsafe_code)]
use air_display::input::geometry::point;
use air_display::ui::{BootLogo, BOOT_DURATION};
use air_display::{
    history, nav::Page, system::Supply, touch::Pointer, Pixel, Preview, Result, KEYS, SIDE,
};
use egui::{pos2, Pos2};
use notice::{Kind, Notices, Topic};
use serde_json::Value;
use softbuffer::{Context, Surface};
use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
    thread::JoinHandle,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{Key, NamedKey},
    window::{CursorIcon, Window, WindowId},
};

mod canvas;
mod contact;
mod controls;
mod kit;
mod log;
mod monitor;
mod notice;
mod overlay;
mod package;
mod project;
mod scale;
mod shell;
mod sidebar;
mod stand;
mod tour;
mod usb;

enum Source {
    Offline { day: Value, month: Value },
    Usb(Box<usb::Connection>),
}

/// The watch script started the simulator again after a change.
fn restarted() -> bool {
    std::env::var_os("LOCAL_AIR_RESTARTED").is_some()
}

/// What the side panel tells about the project.
fn info(project: &Option<project::Project>) -> sidebar::project::Info<'_> {
    sidebar::project::Info {
        path: project.as_ref().map(project::Project::path),
        folder: project.as_ref().is_some_and(|p| p.folder().is_some()),
        building: project.as_ref().is_some_and(project::Project::building),
        packing: project.as_ref().is_some_and(project::Project::packing),
        failed: project.as_ref().is_some_and(project::Project::failed),
        monitor: None,
        waiting: false,
    }
}

struct Demo {
    ui: Preview,
    /// The readings the demo shows, changed by the side panel and keys.
    state: Value,
    /// The reading the arrow keys change, in card order.
    reading: usize,
    /// The simulated device of the side panel. The tour and tests have none.
    controls: Option<controls::Controls>,
    weather: air_display::outdoor::Service,
    source: Source,
    /// The process of the add-on page.
    addon: Option<project::Project>,
    /// The monitor on USB, while the window shows it.
    monitor: Option<monitor::Watch>,
    notices: Notices,
    /// The add-on that is being taken off the monitor.
    removing: Option<(String, JoinHandle<std::result::Result<(), String>>)>,
    /// The pointer is over a notice.
    held: bool,
    /// The user knows that the monitor does not answer.
    missed: bool,
    /// The folder of the simulated day, to go back to.
    fixtures: PathBuf,
    /// The folder the user is choosing.
    choosing: Option<mpsc::Receiver<PathBuf>>,
    waiting_frame: Option<(kit::Waiting, bool)>,
    pixels: Vec<Pixel>,
}

impl Demo {
    fn usb() -> Result<Self> {
        let mut ui = Preview::new()?.with_shaders(local_air_shaders::Gl::default());
        ui.app.sync_display_time(None);
        ui.app.about.monitor_resources(|processes| {
            air_display::services::resources::Snapshot::usb(processes, |cmd| usb::shell(cmd).ok())
        });
        ui.app
            .editors
            .weather
            .load(air_display::weather_provider::Config::initial());
        Ok(Self {
            ui,
            state: Value::Null,
            reading: 2,
            controls: None,
            weather: Default::default(),
            source: Source::Usb(Box::new(usb::Connection::new())),
            addon: None,
            monitor: None,
            notices: Notices::default(),
            removing: None,
            held: false,
            missed: false,
            fixtures: PathBuf::new(),
            choosing: None,
            waiting_frame: None,
            pixels: vec![[0; 4]; SIDE * SIDE],
        })
    }

    /// Show the monitor on USB, or go back to the simulation.
    fn switch(&mut self, usb: bool) -> Result<()> {
        let mut next = match usb {
            true => Self::usb()?,
            false => Self::with_controls(&self.fixtures)?,
        };
        // The side panel stays, with nothing of the simulation changing.
        next.monitor = usb.then(Default::default);
        next.ui.app.screen.prefs.locale = self.ui.app.screen.prefs.locale;
        next.controls = next.controls.or(self.controls.take());
        next.fixtures = std::mem::take(&mut self.fixtures);
        next.notices = std::mem::take(&mut self.notices);
        next.removing = self.removing.take();
        let project = self.addon.take();
        *self = next;
        // The new display has none of the textures of the add-on.
        if let Some(project) = project {
            self.open_addon(&project.path().to_owned());
        }
        Ok(())
    }

    fn label(&self) -> &'static str {
        match &self.source {
            Source::Offline { .. } => "Демо",
            Source::Usb(connection) => match connection.link {
                usb::Link::Connecting => "Подключение по USB…",
                usb::Link::Offline => "Нет связи по USB",
                usb::Link::Online => "USB · онлайн",
            },
        }
    }

    fn open_addon(&mut self, path: &Path) {
        self.ui.app.addons.open_mut().close();
        match project::Project::open(path) {
            Ok(project) => self.addon = Some(project),
            Err(e) => {
                let text = format!("The folder did not open: {e}");
                self.notices.show(Topic::Build, Kind::Error, text);
                air_journal::report!("add-on {}: {e}", path.display());
                self.ui.app.addons.open_mut().show_message(&e.to_string());
                self.addon = None;
            }
        }
    }

    fn close_project(&mut self) {
        // Dropping the host stops its local process and its file watcher.
        self.addon = None;
        self.choosing = None;
        self.notices.close(Topic::Build);
        self.notices.close(Topic::Package);
        let app = &mut self.ui.app;
        let saver = app.screen.prefs.addon_saver;
        app.addons.open_mut().close();
        app.screen.prefs.addon_saver = false;
        if matches!(
            app.navigation.page,
            Page::AddonMenu
                | Page::Addons
                | Page::Addon(_)
                | Page::AddonInput(_)
                | Page::AddonHomeInput
                | Page::AddonHome(_)
        ) || (saver && app.screen.mode == air_display::screen::Mode::Saver)
        {
            app.screen.wake(app.navigation.motion.now);
            app.navigation.motion.cancel();
            app.navigation.page = Page::Sensors;
            app.navigation.scroll = 0.;
        } else if app.navigation.page == Page::Menu {
            app.navigation.scroll = app.navigation.scroll.min(air_display::nav::MAX_SCROLL);
        }
    }

    fn project_action(&mut self, action: sidebar::project::Action) {
        use sidebar::project::Action;
        match (action, &mut self.addon) {
            (Action::Open, _) => self.choose_addon(),
            (Action::Connect | Action::Disconnect | Action::Close, _) => {
                // Dropping a project would also lose the result of an upload.
                if self.addon.as_ref().is_some_and(project::Project::packing) {
                    let text = "Wait until the add-on is packed";
                    self.notices.show(Topic::Monitor, Kind::Info, text);
                    return;
                }
                if action == Action::Close {
                    self.close_project();
                    if let Err(e) = project::remember(None) {
                        self.notices.show(
                            Topic::Build,
                            Kind::Error,
                            format!("Could not clear the startup project: {e}"),
                        );
                    }
                    return;
                }
                let usb = action == Action::Connect;
                if let Err(e) = self.switch(usb) {
                    air_journal::report!("usb: {e}");
                    self.notices
                        .show(Topic::Monitor, Kind::Error, e.to_string());
                } else if usb {
                    self.notices.close(Topic::Monitor);
                } else {
                    let text = "Disconnected, back to the simulation";
                    self.notices.show(Topic::Monitor, Kind::Info, text);
                }
            }
            (Action::Remove(place), _) => {
                let listed = self.monitor.as_ref().map(|m| &m.monitor.addons);
                let Some((id, name)) = listed.and_then(|a| a.get(place)) else {
                    return;
                };
                if self.removing.is_some() {
                    let text = "Wait until the other add-on is removed";
                    self.notices.show(Topic::Monitor, Kind::Info, text);
                    return;
                }
                let text = format!("Removing {name}…");
                self.notices.show(Topic::Remove, Kind::Info, text);
                // The window stays alive when USB does not answer.
                let id = id.clone();
                let job = std::thread::spawn(move || package::remove(&id));
                self.removing = Some((name.clone(), job));
            }
            (Action::Rebuild, Some(project)) => project.rebuild(),
            (Action::Package, Some(project)) => project.pack(false, &mut self.notices),
            (Action::Upload, _) if self.removing.is_some() => {
                // It may be the same one.
                let text = "Wait until the add-on is removed";
                self.notices.show(Topic::Package, Kind::Info, text);
            }
            (Action::Upload, Some(project)) => {
                // The cable may be out since the button was drawn.
                if self.monitor.as_ref().is_some_and(|m| m.monitor.answers()) {
                    project.pack(true, &mut self.notices);
                }
            }
            (Action::Reveal, Some(project)) => {
                let dir = project.folder().unwrap_or(project.path());
                if let Err(e) = std::process::Command::new("open").arg(dir).spawn() {
                    air_journal::report!("open {}: {e}", dir.display());
                }
            }
            _ => {}
        }
    }

    /// Ask for the folder of a project without stopping the window.
    fn choose_addon(&mut self) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let script = "POSIX path of (choose folder with prompt \"Add-on project\")";
            let out = std::process::Command::new("osascript")
                .args(["-e", script])
                .output();
            // Cancel is an error of the script.
            if let Some(out) = out.ok().filter(|out| out.status.success()) {
                let path = String::from_utf8_lossy(&out.stdout);
                let _ = tx.send(PathBuf::from(path.trim_end()));
            }
        });
        self.choosing = Some(rx);
    }

    /// Say what became of the add-on that was being removed.
    fn finish_removal(&mut self) {
        let Some((name, job)) = self.removing.take_if(|(_, job)| job.is_finished()) else {
            return;
        };
        match job.join().unwrap_or_else(|_| Err("it stopped".into())) {
            Ok(()) => {
                let text = format!("{name} is off the monitor");
                self.notices.show(Topic::Remove, Kind::Success, text);
            }
            Err(e) => {
                air_journal::report!("add-on: {e}");
                let text = format!("{name} was not removed: {e}");
                self.notices.show(Topic::Remove, Kind::Error, text);
            }
        }
        if let Some(monitor) = &mut self.monitor {
            monitor.refresh();
        }
    }

    fn poll(&mut self, now: Instant) -> bool {
        self.finish_removal();
        let chosen = self.choosing.as_ref().and_then(|rx| rx.try_recv().ok());
        if let Some(path) = &chosen {
            self.choosing = None;
            self.open_addon(path);
            if self.addon.is_some() {
                if let Err(e) = project::remember(Some(path)) {
                    air_journal::report!("add-on folder not remembered: {e}");
                }
            }
            self.ui.app.navigation.page = Page::AddonMenu;
        }
        let app = &mut self.ui.app;
        let drew = match &mut self.addon {
            Some(project) => project.pump(app, &mut self.notices),
            None => {
                let missing =
                    app.navigation.page == Page::AddonMenu && app.addons.open().error.is_none();
                if missing {
                    app.addons
                        .open_mut()
                        .show_message("Open a folder in the Project tab");
                }
                missing
            }
        };
        let before = self.monitor.as_ref().map(|m| m.monitor.answers());
        let told = self.monitor.as_mut().is_some_and(|m| m.poll(now));
        self.tell_connection(before, told);
        if let Some(watch) = self.monitor.as_mut().filter(|_| told) {
            self.ui.app.battery = watch.monitor.battery;
            self.ui.app.supply = Supply::parse(&watch.monitor.supply);
            // Units, language, clock and the location of the weather.
            if let Some(settings) = watch.new_settings() {
                match serde_json::from_str::<air_display::app::preferences::Preferences>(settings) {
                    Ok(prefs) if prefs.valid() => {
                        if prefs.hidden_cards[self.ui.app.navigation.selected] {
                            self.ui.app.navigation.selected = prefs.card;
                        }
                        self.ui.app.screen.prefs = prefs;
                    }
                    Ok(_) => air_journal::report!("invalid monitor settings"),
                    Err(e) => air_journal::report!("monitor settings: {e}"),
                }
            }
        }
        let noticed = self.notices.tick(now, self.held);
        let source_changed = self.poll_source(now);
        let resources_changed = self.ui.app.poll_resources(now);
        resources_changed || source_changed || drew || told || noticed || chosen.is_some()
    }

    /// Say when the monitor on USB begins or stops to answer. `before` is
    /// whether it did, `told` that it was just asked.
    fn tell_connection(&mut self, before: Option<bool>, told: bool) {
        let Some(monitor) = self.monitor.as_ref().filter(|_| told).map(|m| &m.monitor) else {
            return;
        };
        if !monitor.answers() && self.waiting().is_none() {
            return;
        }
        let (kind, text) = match (before == Some(true), monitor.answers()) {
            (false, true) => {
                let at = monitor.address().map(|ip| format!(" at {ip}"));
                let text = format!("Connected to the monitor{}", at.unwrap_or_default());
                self.missed = false;
                (Kind::Success, text)
            }
            (true, false) => {
                self.missed = true;
                let text = "The monitor stopped answering. Check the cable.";
                (Kind::Warning, text.into())
            }
            (false, false) if !self.missed => {
                self.missed = true;
                let text = "No monitor answers. Check the cable and USB debugging.";
                (Kind::Warning, text.into())
            }
            _ => return,
        };
        self.notices.show(Topic::Monitor, kind, text);
    }

    fn poll_source(&mut self, now: Instant) -> bool {
        match &mut self.source {
            Source::Offline { .. } => {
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
                let was_online = connection.link == usb::Link::Online;
                let updated = connection.poll(&mut self.ui.app, now);
                // Recheck the slower device probe immediately on loss or recovery.
                if was_online != (connection.link == usb::Link::Online) {
                    if let Some(watch) = &mut self.monitor {
                        watch.refresh();
                    }
                }
                self.weather.update(&mut self.ui.app, now) || updated
            }
        }
    }

    fn new(dir: &Path) -> Result<Self> {
        let (state, day, month) = Self::load(dir)?;
        Self::from_data(state, day, month)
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
        let mut ui = Preview::new()?.with_shaders(local_air_shaders::Gl::default());
        ui.app.battery = Some(83);
        ui.app.supply = Some(Supply::Charging);
        ui.app.screen.prefs.pm25.enabled = true;
        ui.app.load_broker_profile(Default::default());
        ui.app.observe(&state)?;
        Ok(Self {
            ui,
            state,
            reading: 2,
            controls: None,
            weather: Default::default(),
            source: Source::Offline { day, month },
            monitor: None,
            notices: Notices::default(),
            removing: None,
            held: false,
            missed: false,
            fixtures: PathBuf::new(),
            addon: None,
            choosing: None,
            waiting_frame: None,
            pixels: vec![[0; 4]; SIDE * SIDE],
        })
    }
    fn waiting(&self) -> Option<kit::Waiting> {
        let Source::Usb(connection) = &self.source else {
            return None;
        };
        match connection.link {
            usb::Link::Online => None,
            _ if self
                .monitor
                .as_ref()
                .is_some_and(|watch| watch.monitor.answers()) =>
            {
                Some(kit::Waiting::Readings)
            }
            usb::Link::Connecting => Some(kit::Waiting::Connecting),
            usb::Link::Offline => Some(kit::Waiting::Disconnected),
        }
    }

    fn render(&mut self) -> Result<()> {
        if let Some(waiting) = self.waiting() {
            let russian = self.ui.app.screen.prefs.locale == air_display::locale::Locale::Ru;
            if self.waiting_frame != Some((waiting, russian)) {
                self.pixels = waiting.draw(russian);
                self.waiting_frame = Some((waiting, russian));
            }
            waiting.animate(&mut self.ui, &mut self.pixels);
            return Ok(());
        }
        self.waiting_frame = None;
        if let Source::Offline { day, .. } = &self.source {
            if self.ui.app.addon_needs_history() {
                self.ui.app.set_addon_history(day);
            }
        }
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
    /// What the bars of the simulator window say.
    fn bars(&self) -> shell::Bars {
        let log = log::entries();
        let last = log.last();
        let monitor = self.monitor.as_ref().map(|watch| {
            let monitor = &watch.monitor;
            match (monitor.answers(), monitor.address()) {
                (false, _) if self.waiting().is_none() => ("USB connected".into(), true),
                (false, _) => (monitor.silence().into(), false),
                (true, Some(ip)) => (format!("USB connected · {ip}"), true),
                (true, None) => ("USB connected".into(), true),
            }
        });
        shell::Bars {
            name: if monitor.is_some() { "Monitor" } else { "Demo" }.into(),
            monitor: monitor.unwrap_or_default(),
            event: last.map(log::Entry::line).unwrap_or_default(),
        }
    }

    /// Change the selected reading by `steps` of its step and show it, or
    /// take its data away and give it back with `steps == 0`.
    fn change_reading(&mut self, steps: i32) {
        let key = KEYS[self.reading];
        let sensor = &mut self.state["sensors"][key];
        let step = match key {
            "temperature" => 0.5,
            "humidity" => 2.,
            "pm25" => 5.,
            _ => 50.,
        };
        let value = match (steps, sensor["value"].as_f64()) {
            (0, Some(_)) => Value::Null,
            (0, None) => sensor["raw"].clone(),
            (_, Some(value)) => (value + step * f64::from(steps)).max(0.).into(),
            (_, None) => return,
        };
        if !value.is_null() {
            sensor["raw"] = value.clone();
        }
        sensor["value"] = value;
        if let Err(e) = self.ui.app.observe(&self.state) {
            air_journal::report!("readings: {e}");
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
    /// The simulator window. The USB and stand views show the display only.
    shell: Option<shell::Shell>,
    sidebar: Option<sidebar::Sidebar>,
    overlay: overlay::Overlay,
    /// The pointer on the display and in the window.
    cursor: Option<Pos2>,
    pointer: Option<Pos2>,
    /// When the size last changed, until the window settles.
    resized: Option<Instant>,
    /// The size the window settled at.
    settled: egui::Vec2,
    down: bool,
    contact: contact::Contact,
    /// The pointer is over the side panel, or a drag began there.
    aside: bool,
    aside_down: bool,
    pointing: bool,
    pinch: Option<(f32, f32)>,
    last_title: Option<String>,
}
impl App {
    fn draw(&mut self, window: &Window) -> Result<()> {
        let size = window.inner_size();
        let (Ok(w), Ok(h)) = (size.width.try_into(), size.height.try_into()) else {
            return Ok(());
        };
        let place = self.place(window);
        if let (Some(sidebar), Backend::Local(demo)) = (&mut self.sidebar, &mut self.backend) {
            let [_, _, width, height] = place.panel;
            let stale = sidebar.canvas.pixels.len() != width * height;
            let waiting = demo.waiting().is_some();
            if let Some(controls) = &mut demo.controls {
                let log = log::entries();
                let mut info = info(&demo.addon);
                info.waiting = waiting;
                let app = &mut demo.ui.app;
                info.monitor = demo.monitor.as_ref().map(|m| &m.monitor);
                let stale = sidebar.changed(controls, app, &demo.state, &log, info) || stale;
                if stale || sidebar.canvas.pending(Instant::now()) {
                    let size = [width, height];
                    let state = &mut demo.state;
                    sidebar.draw(size, place.scale, controls, app, state, &log, info);
                    if let Some(action) = sidebar.take_action() {
                        demo.project_action(action);
                    }
                }
            }
        }
        if let (Some(sidebar), Backend::Local(demo)) = (&mut self.sidebar, &mut self.backend) {
            let scale = window.scale_factor() as f32;
            if let Some((topic, touched)) = self.overlay.draw(scale, demo.notices.list()) {
                demo.notices.close(topic);
                if touched == kit::Touched::Logs {
                    sidebar.open_errors(&log::entries());
                }
            }
            demo.held = self.overlay.held();
        }
        if let (Some(shell), Backend::Local(demo)) = (&mut self.shell, &self.backend) {
            let size = [size.width as usize, size.height as usize];
            let scale = window.scale_factor() as f32;
            let layout = Self::layout(window);
            shell.draw(size, scale, layout, demo.bars());
            let pointing = if self.overlay.held() {
                self.overlay.pointing()
            } else if self.aside {
                self.sidebar.as_ref().is_some_and(|s| s.canvas.pointing)
            } else {
                !self.down && self.pointer.is_some_and(|p| layout.status(p))
            };
            if self.pointing != pointing {
                self.pointing = pointing;
                window.set_cursor(if pointing {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                });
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
        let color = |[b, g, r, _]: Pixel| u32::from_le_bytes([b, g, r, 0]);
        if let Some(shell) = &self.shell {
            for (to, from) in buffer.iter_mut().zip(shell.pixels()) {
                *to = color(*from);
            }
        }
        let [left, top, side, _] = place.display;
        scale::copy(pixels, side, |x, y, pixel| {
            buffer[(top + y) * width + left + x] = color(pixel);
        });
        self.contact
            .draw(&mut buffer, width, place.display, self.start.elapsed());
        if let Some(sidebar) = &self.sidebar {
            let [left, top, wide, _] = place.panel;
            for (y, from) in sidebar.canvas.pixels.chunks_exact(wide.max(1)).enumerate() {
                let row = &mut buffer[(top + y) * width + left..][..wide];
                for (to, from) in row.iter_mut().zip(from) {
                    *to = color(*from);
                }
            }
        }
        if self.shell.is_some() {
            self.overlay
                .blend(&mut buffer, width, Self::layout(window).corner());
        }
        buffer.present()?;
        if self.boot.is_some() {
            return Ok(());
        }
        let Backend::Local(demo) = &self.backend else {
            return Ok(());
        };
        let full = if self.shell.is_some() {
            // Hidden in the window, shown by Mission Control and the Dock.
            format!("Local Air / {}", demo.bars().name)
        } else {
            let title = match demo.ui.app.navigation.page {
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
/// How long the size of the window must stay before it settles.
const SETTLE: Duration = Duration::from_millis(250);

/// Where the parts of the window are, in physical pixels: left, top, width
/// and height.
struct Place {
    /// Physical pixels in a point of the side panel.
    scale: f32,
    display: [usize; 4],
    panel: [usize; 4],
}

impl App {
    fn layout(window: &Window) -> shell::Layout {
        let size = window.inner_size().to_logical::<f32>(window.scale_factor());
        let size = egui::vec2(size.width, size.height);
        shell::Layout::new(size, window.fullscreen().is_some())
    }

    fn place(&self, window: &Window) -> Place {
        let size = window.inner_size();
        if self.shell.is_none() {
            let side = size.width.min(size.height) as usize;
            return Place {
                scale: size.height as f32 / SIDE as f32,
                display: [0, 0, side, side],
                panel: [0; 4],
            };
        }
        let scale = window.scale_factor() as f32;
        let layout = Self::layout(window);
        let place = |rect: egui::Rect| {
            let to = |v: f32, end: u32| (v * scale).round().clamp(0., end as f32) as usize;
            let left = to(rect.min.x, size.width);
            let top = to(rect.min.y, size.height);
            let right = to(rect.max.x, size.width);
            let bottom = to(rect.max.y, size.height);
            [left, top, right - left, bottom - top]
        };
        let mut display = place(layout.display);
        display[2] = display[2].min(display[3]);
        Place {
            scale: scale * layout.zoom,
            display,
            panel: place(layout.panel),
        }
    }

    /// Once the user stopped dragging an edge, give the window the size that
    /// its parts fill.
    fn settle(&mut self, window: &Window) {
        if self.resized.is_none_or(|at| at.elapsed() < SETTLE) {
            return;
        }
        self.resized = None;
        if window.fullscreen().is_some() {
            return;
        }
        let size = Self::layout(window).size;
        let most = window.current_monitor().map_or(size, |monitor| {
            let most = monitor.size().to_logical::<f32>(monitor.scale_factor());
            egui::vec2(most.width, most.height)
        });
        let fit = shell::fit(size, self.settled, most);
        self.settled = fit;
        if (fit - size).length() >= 1. {
            // A refusal keeps the size the user gave.
            let _ = window.request_inner_size(LogicalSize::new(fit.x, fit.y));
        }
    }

    /// Give the side panel the events over it. True when it took `event`.
    fn sidebar_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let layout = Self::layout(window);
        let Some(sidebar) = &mut self.sidebar else {
            return false;
        };
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let scale = window.scale_factor();
                let point = pos2((position.x / scale) as f32, (position.y / scale) as f32);
                self.pointer = Some(point);
                let free = !self.down && !self.aside_down;
                if free && self.overlay.moved(point, layout.corner()) {
                    if std::mem::take(&mut self.aside) {
                        sidebar.canvas.input(egui::Event::PointerGone);
                    }
                    return true;
                }
                let at = ((point - layout.panel.min) / layout.zoom).to_pos2();
                let over = layout.panel.contains(point);
                let aside = self.aside_down || (over && !self.down);
                let left = self.aside && !aside;
                self.aside = aside;
                if left {
                    sidebar.canvas.input(egui::Event::PointerGone);
                }
                // Idle pointer motion over the LCD normally needs no frame.
                if left || (self.pointing && layout.display.contains(point)) {
                    window.request_redraw();
                }
                if aside {
                    sidebar.canvas.input(egui::Event::PointerMoved(at));
                }
                // The display takes a drag that began on it anywhere.
                aside || !(self.down || layout.display.contains(point))
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if self.overlay.held()
                && self.pointer.is_some_and(|at| {
                    let pressed = *state == ElementState::Pressed;
                    self.overlay.pressed(at, layout.corner(), pressed)
                }) =>
            {
                true
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if self.aside => {
                let Some(point) = self.pointer else {
                    return true;
                };
                let at = ((point - layout.panel.min) / layout.zoom).to_pos2();
                self.aside_down = *state == ElementState::Pressed;
                sidebar.canvas.input(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: self.aside_down,
                    modifiers: Default::default(),
                });
                true
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } if self.pointer.is_some_and(|at| !layout.display.contains(at)) => {
                if self.pointer.is_some_and(|at| layout.title(at)) {
                    // The window stays where it is if the system refuses.
                    let _ = window.drag_window();
                } else if self.pointer.is_some_and(|at| layout.status(at)) {
                    sidebar.open_log();
                }
                true
            }
            WindowEvent::MouseWheel { delta, .. } if self.aside => {
                let (unit, delta) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        (egui::MouseWheelUnit::Line, egui::vec2(*x, *y))
                    }
                    MouseScrollDelta::PixelDelta(by) => (
                        egui::MouseWheelUnit::Point,
                        egui::vec2(by.x as f32, by.y as f32)
                            / (window.scale_factor() as f32 * layout.zoom),
                    ),
                };
                sidebar.canvas.input(egui::Event::MouseWheel {
                    unit,
                    delta,
                    phase: egui::TouchPhase::Move,
                    modifiers: Default::default(),
                });
                true
            }
            WindowEvent::CursorLeft { .. } if !self.aside_down => {
                self.pointer = None;
                self.overlay.left();
                if std::mem::take(&mut self.aside) {
                    sidebar.canvas.input(egui::Event::PointerGone);
                }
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
        let (mut width, mut height) = (SIDE as f32, SIDE as f32);
        if matches!(&self.backend, Backend::Local(demo) if demo.controls.is_some()) {
            self.sidebar = Some(sidebar::Sidebar::new());
            self.shell = Some(shell::Shell::new());
            (width, height) = (shell::SIZE.x, shell::SIZE.y);
        }
        let mut attrs = Window::default_attributes()
            .with_title(match &self.backend {
                Backend::Local(demo) => format!("Local Air  ·  {}", demo.label()),
                Backend::Stand(_) => {
                    "CGS1  ·  Docker ARMv7     —     Пробел  ·  часы      Esc  ·  показания".into()
                }
            })
            .with_inner_size(LogicalSize::new(width, height))
            .with_resizable(self.shell.is_some())
            // A restart after a change leaves the keyboard where it is.
            .with_active(!restarted());
        #[cfg(target_os = "macos")]
        if self.shell.is_some() {
            use winit::platform::macos::WindowAttributesExtMacOS;
            // The system keeps its buttons, the shell draws the rest.
            attrs = attrs
                .with_min_inner_size(LogicalSize::new(shell::LEAST.x, shell::LEAST.y))
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true);
        }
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
            WindowEvent::Resized(_) if self.shell.is_some() => {
                self.resized = Some(Instant::now());
                window.request_redraw();
                return;
            }
            _ if self.boot.is_some() => return,
            WindowEvent::CursorMoved { position, .. } => {
                let [left, top, side, _] = self.place(&window).display;
                let on = |v: f64, from: usize| {
                    ((v - from as f64) * SIDE as f64 / side.max(1) as f64) as f32
                };
                let point = pos2(on(position.x, left), on(position.y, top));
                self.cursor = Some(point);
                if !self.down {
                    return;
                }
                Pointer::Move(point.into())
            }
            _ if matches!(&self.backend, Backend::Local(demo) if demo.waiting().is_some()) => {
                return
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
                if let Some(sidebar) = self.sidebar.as_mut().filter(|_| pressed) {
                    sidebar.canvas.close_popups();
                    window.request_redraw();
                }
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
                        self.contact = Default::default();
                        self.down = false;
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
                        if demo.controls.is_some() =>
                    {
                        demo.change_reading(if dir == NamedKey::ArrowUp { 1 } else { -1 });
                    }
                    Key::Character(ref text) if demo.controls.is_some() => match text.as_str() {
                        "0" => demo.change_reading(0),
                        digit @ ("1" | "2" | "3" | "4" | "5") => {
                            demo.reading = digit.parse::<usize>().unwrap_or(1) - 1;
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
                self.contact.input(input, now);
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
        if let Some(window) = self.window.clone() {
            self.settle(&window);
        }
        let aside = self
            .sidebar
            .as_ref()
            .is_some_and(|sidebar| sidebar.canvas.pending(Instant::now()))
            || self.overlay.pending(Instant::now());
        let (redraw, interval) = match &mut self.backend {
            Backend::Local(demo) => {
                let changed = demo.poll(Instant::now());
                let waiting = demo.waiting();
                if waiting.is_some() && (self.down || self.pinch.is_some()) {
                    self.down = false;
                    self.pinch = None;
                    self.contact = Default::default();
                    demo.ui.app.input_at(Pointer::Cancel, self.start.elapsed());
                }
                let active = demo.ui.app.tick_ui(self.start.elapsed())
                    || demo.ui.egui.saver_animating(&demo.ui.app)
                    || self.down
                    || self.contact.fading();
                (
                    changed || active || aside || waiting.is_some(),
                    if waiting.is_some() && !aside {
                        if waiting == Some(kit::Waiting::Disconnected) {
                            66
                        } else {
                            33
                        }
                    } else if active
                        || aside
                        || matches!(
                            demo.ui.app.navigation.page,
                            Page::Addon(_) | Page::AddonHome(_)
                        )
                    {
                        16
                    } else {
                        100
                    },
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
        Some("--stand") => Backend::Stand(stand::Stand::connect(
            &args.next().ok_or("missing container ID")?,
        )?),
        _ => {
            log::listen();
            let mut demo = Demo::with_controls(&dir)?;
            demo.fixtures = dir.clone();
            if let Some(path) = project::at_start() {
                demo.open_addon(&path);
            }
            Backend::Local(Box::new(demo))
        }
    };
    let mut app = App {
        backend,
        start: Instant::now(),
        boot: None,
        window: None,
        surface: None,
        shell: None,
        sidebar: None,
        overlay: overlay::Overlay::new(),
        cursor: None,
        pointer: None,
        resized: None,
        settled: shell::SIZE,
        down: false,
        contact: Default::default(),
        aside: false,
        aside_down: false,
        pointing: false,
        pinch: None,
        last_title: None,
    };
    let mut events = EventLoop::builder();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        // Coming to the front switches to the screen of the window.
        events.with_activate_ignoring_other_apps(!restarted());
    }
    events.build()?.run_app(&mut app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
    fn replay_navigation() -> Result<()> {
        let dir = std::env::var_os("DEMO_DATA").expect("DEMO_DATA names the simulated day");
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

    #[test]
    fn keys_change_a_reading_and_take_its_data_away() {
        let state = serde_json::json!({"version":1,"now_ms":86_400_000,"sensors":{
            "co2":{"status":"collecting","value":600.0,"raw":600.0}}});
        let mut demo = Demo::from_data(state, Value::Null, Value::Null).unwrap();
        let co2 = |demo: &Demo| demo.state["sensors"]["co2"]["value"].as_f64();
        demo.change_reading(2);
        assert_eq!(co2(&demo), Some(700.));
        demo.change_reading(0);
        assert_eq!(co2(&demo), None);
        // Nothing to change without data.
        demo.change_reading(1);
        assert_eq!(co2(&demo), None);
        demo.change_reading(0);
        assert_eq!(co2(&demo), Some(700.));
    }

    fn replay(mut demo: Demo) -> Result<()> {
        let mut now = Duration::from_secs(1);
        demo.render()?;
        assert_eq!(demo.ui.app.navigation.page, Page::Sensors);
        tap(&mut demo, &mut now, 180., 635.)?;
        now += Duration::from_secs(1);
        demo.ui.app.tick_ui(now);
        demo.render()?;
        assert_eq!(KEYS[demo.ui.app.navigation.selected], "temperature");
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
            assert_eq!(KEYS[demo.ui.app.navigation.selected], "temperature");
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
