//! Runs an add-on as a process of its own. It can crash or
//! hang without taking the panel with it: there is one input in flight at a
//! time, and a thread reads the answers.
use crate::{app::App, nav::Page, screen::Mode, system::Power, KEYS, SENSORS};
use air_addon::wire::{self, Data, Frame, Input, Manifest, Reading, View};
use std::{
    collections::BTreeMap,
    io::{self, BufReader},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant, SystemTime},
};

/// Longer than any frame of a working add-on, including the first one.
const HUNG: Duration = Duration::from_secs(3);

pub struct Host {
    path: PathBuf,
    modified: Option<SystemTime>,
    run: Option<Run>,
    started: Instant,
    /// The settings of the add-on as they are in the file next to it.
    saved: BTreeMap<String, u32>,
}

struct Run {
    child: Child,
    input: ChildStdin,
    messages: Receiver<io::Result<Message>>,
    /// When the input without an answer was sent.
    sent: Option<Instant>,
    /// When the add-on wants a frame without input.
    due: Option<Instant>,
    view: View,
    data: Data,
    /// The version of the protocol the add-on speaks.
    version: u32,
    /// The add-on has the widths of the characters.
    told: bool,
}

enum Message {
    Hello(u32, Manifest),
    Frame(Frame),
}

impl Drop for Run {
    fn drop(&mut self) {
        // It may have exited already.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Run {
    fn start(path: &PathBuf) -> io::Result<Self> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::Error::other("no pipes"));
        };
        let (tx, messages) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            let hello = wire::read_hello(&mut output)
                .map(|(version, manifest)| Message::Hello(version, manifest));
            let failed = hello.is_err();
            if tx.send(hello).is_err() || failed {
                return;
            }
            loop {
                let frame = Frame::read(&mut output).map(Message::Frame);
                let failed = frame.is_err();
                if tx.send(frame).is_err() || failed {
                    return;
                }
            }
        });
        Ok(Self {
            child,
            input,
            messages,
            // The hello is the first answer.
            sent: Some(Instant::now()),
            due: None,
            view: View::Hidden,
            data: Data::default(),
            version: wire::OLDEST,
            told: false,
        })
    }

    /// Takes the answer, then asks for the next frame when there is a reason.
    /// True when there is something new to draw.
    fn pump(&mut self, app: &mut App, now_ms: u64) -> Result<bool, String> {
        let now = Instant::now();
        let mut changed = false;
        match self.messages.try_recv() {
            Ok(Ok(Message::Hello(version, manifest))) => {
                self.sent = None;
                self.version = version;
                app.addon.manifest = Some(manifest);
                // A new build may have dropped the page in sight.
                if app.navigation.page == Page::AddonHome && app.first_home() > -2 {
                    app.navigation.page = Page::Sensors;
                    app.navigation.motion.cancel();
                }
                changed = true;
            }
            Ok(Ok(Message::Frame(frame))) => {
                if self.sent.take().is_none() {
                    return Err("sent a frame nobody asked for".into());
                }
                self.due = (frame.repaint_ms != wire::NEVER)
                    .then(|| now + Duration::from_millis(frame.repaint_ms.into()));
                app.addon.receive(frame);
                changed = true;
            }
            Ok(Err(e)) if e.kind() == io::ErrorKind::UnexpectedEof => return Err("stopped".into()),
            Ok(Err(e)) => return Err(e.to_string()),
            Err(TryRecvError::Disconnected) => return Err("stopped".into()),
            Err(TryRecvError::Empty) => {}
        }
        if let Some(sent) = self.sent {
            return match sent.elapsed() > HUNG {
                true => Err("stopped responding".into()),
                false => Ok(changed),
            };
        }
        let view = view(app);
        let data = data(app);
        let moved = view != self.view;
        if moved {
            // What was drawn belongs to the view that was left.
            app.addon.draws.clear();
            app.addon.touches.clear();
            self.view = view;
            changed = true;
        }
        let idle = app.addon.touches.is_empty()
            && data == self.data
            && self.due.is_none_or(|due| now < due);
        if view == View::Hidden || (idle && !moved) {
            return Ok(changed);
        }
        self.data = data.clone();
        let tell = self.version >= 2 && !std::mem::replace(&mut self.told, true);
        let metrics = tell.then(crate::ui::metrics).transpose();
        let metrics = metrics.map_err(|e| e.to_string())?;
        Input {
            metrics,
            now_ms,
            view,
            touches: std::mem::take(&mut app.addon.touches),
            data,
        }
        .write(&mut self.input, self.version)
        .map_err(|_| "stopped")?;
        self.sent = Some(now);
        Ok(changed)
    }
}

fn view(app: &App) -> View {
    let open = app.power == Power::Closed;
    match app.navigation.page {
        Page::Addon(screen) if open && app.screen.mode == Mode::Active => {
            View::Screen(screen.into())
        }
        page if open && app.screen.mode == Mode::Active && page.is_home() => {
            // It is in sight during a swipe too, and past the last page when
            // the pages wrap around.
            let at = app.navigation.motion.position(page.home_index());
            let shown = at < -1. || (app.screen.prefs.wrap && at > 1.);
            match shown && app.first_home() < -1 {
                true => View::Home,
                false => View::Hidden,
            }
        }
        _ if open && app.screen.mode == Mode::Saver && app.addon_saver_active() => View::Saver,
        _ => View::Hidden,
    }
}

fn data(app: &App) -> Data {
    let prefs = &app.screen.prefs;
    Data {
        locale: serde_json::to_value(prefs.locale)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
        // To the minute, so that the add-on does not draw every second.
        time: (!app.screen.clock_unavailable).then(|| {
            let unix = app.screen.unix;
            let offset = prefs.clock.local(unix).offset().whole_seconds();
            (unix + i64::from(offset)).div_euclid(60) * 60
        }),
        readings: SENSORS
            .iter()
            .zip(KEYS)
            .zip(&app.station.values)
            .map(|((&sensor, key), reading)| Reading {
                key: key.into(),
                value: reading.value.map(|v| v as f32),
                text: match reading.value {
                    Some(_) => reading.display.clone(),
                    None => "--".into(),
                },
                unit: prefs.units.localized_label(sensor, prefs.locale).into(),
            })
            .collect(),
        values: app
            .addon
            .manifest
            .iter()
            .flat_map(|m| &m.settings)
            .map(|s| (s.key.clone(), app.addon.value(s)))
            .collect(),
    }
}

/// The add-on somebody put on the monitor, while the file is there.
pub struct Installed {
    path: PathBuf,
    host: Option<Host>,
}

impl Installed {
    pub fn new(path: PathBuf) -> Self {
        // The simulator looks for this marker before it uploads a program.
        air_journal::report!("air-addon-host: {}", path.display());
        Self { path, host: None }
    }

    /// Call on every turn of the panel. True when the display needs a new
    /// frame.
    pub fn pump(&mut self, app: &mut App) -> bool {
        if self.path.is_file() {
            let host = self
                .host
                .get_or_insert_with(|| Host::new(self.path.clone()));
            return host.pump(app);
        }
        if self.host.take().is_none() {
            return false;
        }
        app.addon.close();
        if matches!(
            app.navigation.page,
            Page::AddonHome | Page::AddonMenu | Page::Addon(_)
        ) {
            app.navigation.page = Page::Sensors;
            app.navigation.motion.cancel();
        }
        true
    }

    /// When an idle panel has to look again for an answer or a new frame.
    pub fn deadline(&self) -> Option<Instant> {
        let run = self.host.as_ref()?.run.as_ref()?;
        let soon = Instant::now() + Duration::from_millis(8);
        if run.sent.is_some() {
            return Some(soon);
        }
        // Readings change while it is in sight.
        let later = Instant::now() + Duration::from_millis(200);
        (run.view != View::Hidden).then(|| run.due.map_or(later, |due| due.clamp(soon, later)))
    }
}

impl Host {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            modified: None,
            run: None,
            started: Instant::now(),
            saved: BTreeMap::new(),
        }
    }

    /// The settings the user chose, kept across restarts of the panel.
    fn settings(&self) -> PathBuf {
        self.path.with_extension("settings")
    }

    fn load(&mut self, app: &mut App) {
        // No file is the usual case: nothing was changed yet.
        let text = std::fs::read(self.settings()).unwrap_or_default();
        self.saved = serde_json::from_slice(&text).unwrap_or_default();
        app.addon.values = self.saved.clone();
    }

    fn save(&mut self, app: &App) {
        if app.addon.values == self.saved {
            return;
        }
        self.saved.clone_from(&app.addon.values);
        let file = self.settings();
        let next = file.with_extension("settings.next");
        let written = serde_json::to_vec(&self.saved)
            .map_err(io::Error::from)
            .and_then(|text| std::fs::write(&next, text))
            .and_then(|()| std::fs::rename(&next, &file));
        if let Err(e) = written {
            air_journal::report!("add-on settings: {e}");
        }
    }

    /// Call often. It starts the add-on and starts it again when its file
    /// changes. True when the display needs a new frame.
    pub fn pump(&mut self, app: &mut App) -> bool {
        let modified = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        if self.modified.is_none() {
            self.load(app);
        }
        self.save(app);
        if self.modified.is_none() || modified != self.modified {
            self.modified = Some(modified.unwrap_or(SystemTime::UNIX_EPOCH));
            self.run = None;
            app.addon.restart();
            match Run::start(&self.path) {
                Ok(run) => self.run = Some(run),
                Err(e) => self.fail(app, &e.to_string()),
            }
            return true;
        }
        let now_ms = self.started.elapsed().as_millis() as u64;
        let Some(run) = &mut self.run else {
            return false;
        };
        match run.pump(app, now_ms) {
            Ok(changed) => changed,
            Err(e) => {
                self.fail(app, &e);
                true
            }
        }
    }

    fn fail(&mut self, app: &mut App, why: &str) {
        air_journal::report!("add-on {}: {why}", self.path.display());
        self.run = None;
        app.addon.restart();
        app.addon.error = Some(why.into());
    }
}
