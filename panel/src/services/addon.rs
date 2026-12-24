//! Runs an add-on as a process of its own. It can crash or
//! hang without taking the panel with it: there is one input in flight at a
//! time, and a thread reads the answers.
use crate::app::addon::Addon;
use crate::app::forecast::data::Sky;
use crate::locale::Key;
use crate::{app::App, nav::Page, screen::Mode, system::Power, KEYS, SENSORS};
use air_addon::wire::{self, Data, Frame, Input, Manifest, Reading, View, Weather};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime},
};

/// Longer than any frame of a working add-on, including the first one.
const HUNG: Duration = Duration::from_secs(3);

pub struct Host {
    id: String,
    path: PathBuf,
    modified: Option<SystemTime>,
    run: Option<Run>,
    started: Instant,
    /// The settings of the add-on as they are in the file next to it.
    saved: BTreeMap<String, u32>,
    /// What its process held when last looked at, and all it held then.
    resident: usize,
    held: usize,
    /// It was stopped for the memory it took.
    stopped: bool,
}

struct Run {
    child: Child,
    /// To the thread that writes to the add-on. The pipe of one that does not
    /// read fills up, and writing here would stop the panel.
    input: SyncSender<Vec<u8>>,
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
        let (Some(mut stdin), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::Error::other("no pipes"));
        };
        // Nothing waits in between, so there is one unread message at most.
        let (tx, messages) = mpsc::sync_channel(0);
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
        let (input, inputs) = mpsc::sync_channel::<Vec<u8>>(1);
        std::thread::spawn(move || {
            // Ends with the process or with the panel's side of the channel.
            while let Ok(bytes) = inputs.recv() {
                if stdin.write_all(&bytes).is_err() {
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

    /// Never waits. An add-on that answers has read its input, so a second one
    /// in the queue means that it does not read.
    fn send(&self, bytes: Vec<u8>) -> Result<(), &'static str> {
        self.input.try_send(bytes).map_err(|e| match e {
            TrySendError::Full(_) => "stopped responding",
            TrySendError::Disconnected(_) => "stopped",
        })
    }

    /// Takes the answer, then asks for the next frame when there is a reason.
    /// True when there is something new to draw.
    fn pump(&mut self, app: &mut App, id: &str, now_ms: u64) -> Result<bool, String> {
        let now = Instant::now();
        let mut changed = false;
        match self.messages.try_recv() {
            Ok(Ok(Message::Hello(version, manifest))) => {
                self.sent = None;
                self.version = version;
                app.addons.entry(id).manifest = Some(manifest);
                if app.navigation.page == Page::AddonMenu {
                    let limit = app.addons.open().scroll_limit();
                    app.navigation.scroll = app.navigation.scroll.min(limit);
                }
                // A new build may have dropped the page in sight.
                if matches!(app.navigation.page, Page::AddonHome(_))
                    && app.navigation.page.home_index() < app.first_home()
                {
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
                app.addons.entry(id).receive(frame);
                if app.addons.open_id() == id {
                    app.open_addon_keyboard();
                }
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
        let view = view(app, id);
        app.addons.entry(id);
        let data = data(app, id);
        let moved = view != self.view;
        let addon = app.addons.entry(id);
        if moved {
            // What was drawn belongs to the view that was left.
            addon.draws.clear();
            addon.inner = None;
            addon.touches.clear();
            self.view = view;
            changed = true;
        }
        // It waits for the screen it was typed for.
        let text = match view {
            View::Screen(_) => addon.typed.take(),
            _ => None,
        };
        let idle = text.is_none()
            && addon.touches.is_empty()
            && data == self.data
            && self.due.is_none_or(|due| now < due);
        if view == View::Hidden || (idle && !moved) {
            return Ok(changed);
        }
        self.data = data.clone();
        let tell = self.version >= 2 && !std::mem::replace(&mut self.told, true);
        let metrics = tell.then(crate::ui::metrics).transpose();
        let metrics = metrics.map_err(|e| e.to_string())?;
        let lifted = |t: &wire::Touch| matches!(t, wire::Touch::Up(..));
        addon.tapped = addon.touches.iter().any(lifted);
        let mut bytes = Vec::new();
        Input {
            text,
            metrics,
            now_ms,
            view,
            touches: std::mem::take(&mut addon.touches),
            data,
        }
        .write(&mut bytes, self.version)
        .map_err(|e| e.to_string())?;
        self.send(bytes)?;
        self.sent = Some(now);
        Ok(changed)
    }
}

fn view(app: &App, id: &str) -> View {
    let open = app.power == Power::Closed;
    match app.navigation.page {
        Page::Addon(screen)
            if open && app.screen.mode == Mode::Active && app.addons.open_id() == id =>
        {
            View::Screen(screen.into())
        }
        page if open && app.screen.mode == Mode::Active && page.is_home() => {
            // It is in sight during a swipe too, and past the last page when
            // the pages wrap around.
            match app.addons.home_of(id) {
                Some(place) if in_sight(app, page, Page::AddonHome(place)) => View::Home,
                _ => View::Hidden,
            }
        }
        _ if open && app.screen.mode == Mode::Saver => {
            match app.addon_saver().is_some_and(|a| a.id == id) {
                true => View::Saver,
                false => View::Hidden,
            }
        }
        _ => View::Hidden,
    }
}

fn in_sight(app: &App, page: Page, own: Page) -> bool {
    let first = f32::from(app.first_home());
    let own = f32::from(own.home_index());
    if own < first {
        return false;
    }
    let mut apart = app.navigation.motion.position(page.home_index()) - own;
    if app.screen.prefs.wrap {
        // The pages from the first to the quick panel make a ring.
        let count = 2. - first;
        apart = (apart + count / 2.).rem_euclid(count) - count / 2.;
    }
    apart.abs() < 1.
}

fn data(app: &App, id: &str) -> Data {
    let none = Addon::default();
    let addon = app.addons.get(id).unwrap_or(&none);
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
        history: addon.history.clone(),
        weather: weather(app),
        values: addon
            .manifest
            .iter()
            .flat_map(|m| &m.settings)
            .map(|s| (s.key.clone(), addon.value(s)))
            .collect(),
    }
}

fn weather(app: &App) -> Option<Weather> {
    let report = app.forecast.home_report(&app.screen)?;
    let prefs = &app.screen.prefs;
    let degrees = |n: i16| prefs.units.convert(crate::Sensor::Temperature, n.into()) as f32;
    let now = report.hourly.first()?;
    Some(Weather {
        city: report
            .place_name
            .clone()
            .unwrap_or_else(|| report.city.label(prefs.locale).into()),
        temp: degrees(now.temp),
        sky: match now.sky {
            Sky::Unknown => air_addon::Sky::Unknown,
            Sky::Sun => air_addon::Sky::Sun,
            Sky::Moon => air_addon::Sky::Moon,
            // Keep the v1 add-on vocabulary compatible.
            Sky::Cloud | Sky::Fog | Sky::Wind | Sky::Haze => air_addon::Sky::Cloud,
            Sky::Rain => air_addon::Sky::Rain,
            Sky::Snow | Sky::Sleet => air_addon::Sky::Snow,
            Sky::PartlyCloudy => air_addon::Sky::PartlyCloudy,
            Sky::PartlyCloudyNight => air_addon::Sky::PartlyCloudyNight,
        },
        range: report
            .daily
            .first()
            .map(|d| (degrees(d.low), degrees(d.high))),
        uv: report.uv,
        aqi: now.aqi,
    })
}

/// Asks the station for the last day while the add-on wants it: at once, then
/// every quarter of an hour.
#[derive(Default)]
pub struct History {
    job: Option<JoinHandle<Option<Value>>>,
    next: Option<Instant>,
}

impl History {
    /// Call on every turn of the panel with the way to ask the station.
    pub fn poll(&mut self, app: &mut App, get: fn(&str) -> crate::Result<Value>) {
        if let Some(job) = self.job.take_if(|job| job.is_finished()) {
            if let Ok(Some(day)) = job.join() {
                app.set_addon_history(&day);
            }
        }
        let asks = app.addon_asks_history();
        let due = app.addon_needs_history() || self.next.is_some_and(|n| Instant::now() >= n);
        let waits = self.next.is_some_and(|n| Instant::now() < n);
        if !asks || self.job.is_some() || !due || (app.addon_needs_history() && waits) {
            return;
        }
        // Soon again when it failed, the station may still be starting.
        let pause = if app.addon_needs_history() { 10 } else { 900 };
        self.next = Some(Instant::now() + Duration::from_secs(pause));
        let path = app.addon_history_path();
        self.job = std::thread::Builder::new()
            .name("add-on history".into())
            .spawn(move || get(&path).ok())
            .ok();
    }
}

/// The add-ons somebody put on the monitor, while their files are there. Each
/// has a folder of its own with its program, settings and data.
pub struct Installed {
    folder: PathBuf,
    hosts: Vec<Host>,
    looked: Option<Instant>,
}

/// How often the panel looks for an add-on put on it or taken off, and at the
/// memory of those that run.
const LOOK: Duration = Duration::from_secs(1);

/// The memory all add-ons have together: their processes and the pictures the
/// panel keeps for them. The CGS1 has 220 MB and no swap, and about 90 MB of
/// them are free beside the panel.
pub const MEMORY: usize = 48 << 20;

impl Installed {
    pub fn new(folder: PathBuf) -> Self {
        // The simulator looks for this marker before it uploads a program.
        air_journal::report!("air-addons-host: {}", folder.display());
        Self {
            folder,
            hosts: Vec::new(),
            looked: None,
        }
    }

    /// The programs there are, by the name of their folder.
    fn found(&self) -> Vec<(String, PathBuf)> {
        let mut found: Vec<_> = std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let id = entry.file_name().into_string().ok()?;
                Some((id, entry.path().join("addon")))
            })
            .filter(|(_, program)| program.is_file())
            .collect();
        found.sort();
        found
    }

    /// Start the new ones and stop those that are gone. True when one went.
    fn look(&mut self, app: &mut App) -> bool {
        let found = self.found();
        let mut gone = false;
        self.hosts.retain(|host| {
            let there = found.iter().any(|(id, _)| *id == host.id);
            if !there {
                // The page may belong to it.
                let open = app.addons.open_id() == host.id;
                app.addons.remove(&host.id);
                leave(app, open);
                gone = true;
            }
            there
        });
        if gone {
            // Its memory is free for one that did not fit.
            self.hosts.iter_mut().for_each(Host::try_again);
        }
        for (id, program) in found {
            if !self.hosts.iter().any(|host| host.id == id) {
                self.hosts.push(Host::named(id, program));
            }
        }
        gone
    }

    /// Call on every turn of the panel. True when the display needs a new
    /// frame.
    pub fn pump(&mut self, app: &mut App) -> bool {
        let due = self.looked.is_none_or(|at| at.elapsed() >= LOOK);
        let mut changed = false;
        if due {
            self.looked = Some(Instant::now());
            changed = self.look(app);
        }
        for host in &mut self.hosts {
            changed |= host.pump(app);
            if due {
                host.resident = host.run.as_ref().map_or(0, |run| resident(&run.child));
            }
        }
        changed | self.keep_within(app, MEMORY)
    }

    /// Stop add-ons until the rest fits into `budget`. True when one stopped.
    fn keep_within(&mut self, app: &mut App, budget: usize) -> bool {
        let held: Vec<(usize, usize)> = self
            .hosts
            .iter()
            .map(|host| {
                let pictures = app.addons.get(&host.id).map_or(0, Addon::pictures);
                let now = match host.run {
                    Some(_) => host.resident + pictures,
                    None => 0,
                };
                (now, now.saturating_sub(host.held))
            })
            .collect();
        let over = over(&held, budget);
        for (host, (now, _)) in self.hosts.iter_mut().zip(held) {
            host.held = now;
        }
        for &at in &over {
            let why = app.screen.prefs.locale.text(Key::AddOnMemory);
            let host = &mut self.hosts[at];
            host.fail(app, why);
            host.stopped = true;
        }
        !over.is_empty()
    }

    /// When an idle panel has to look again for an answer or a new frame.
    pub fn deadline(&self) -> Option<Instant> {
        self.hosts.iter().filter_map(Host::deadline).min()
    }
}

/// Which to stop so that the rest fits into `budget`, of what each holds and
/// how much that grew: first the one that overflowed it.
fn over(held: &[(usize, usize)], budget: usize) -> Vec<usize> {
    let mut total: usize = held.iter().map(|&(now, _)| now).sum();
    let mut order: Vec<usize> = (0..held.len()).collect();
    order.sort_by_key(|&at| std::cmp::Reverse((held[at].1, held[at].0)));
    order.retain(|&at| {
        let stop = total > budget && held[at].0 > 0;
        if stop {
            total -= held[at].0;
        }
        stop
    });
    order
}

/// The memory a process has in use. A Mac does not tell, so the simulator
/// counts the pictures only.
fn resident(child: &Child) -> usize {
    let pages = std::fs::read_to_string(format!("/proc/{}/statm", child.id()));
    let pages = pages.ok().and_then(|text| {
        let resident = text.split_whitespace().nth(1)?;
        resident.parse::<usize>().ok()
    });
    pages.unwrap_or(0) * 4096
}

/// Step off a page that shows nothing any more.
fn leave(app: &mut App, open: bool) {
    let page = app.navigation.page;
    let lost = match page {
        Page::AddonHome(_) => page.home_index() < app.first_home(),
        Page::AddonMenu | Page::Addon(_) | Page::AddonInput(_) => open,
        Page::Addons => app.addons.listed().next().is_none(),
        _ => false,
    };
    if lost {
        app.navigation.page = Page::Sensors;
        app.navigation.motion.cancel();
    }
}

impl Host {
    /// The only add-on, as a project of the simulator has it.
    pub fn new(path: PathBuf) -> Self {
        Self::named(String::new(), path)
    }

    fn named(id: String, path: PathBuf) -> Self {
        Self {
            id,
            path,
            modified: None,
            run: None,
            started: Instant::now(),
            saved: BTreeMap::new(),
            resident: 0,
            held: 0,
            stopped: false,
        }
    }

    /// Start it once more, if it was stopped for its memory.
    fn try_again(&mut self) {
        if std::mem::take(&mut self.stopped) {
            self.modified = None;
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
        app.addons.entry(&self.id).values = self.saved.clone();
    }

    fn save(&mut self, app: &App) {
        let Some(addon) = app.addons.get(&self.id) else {
            return;
        };
        if addon.values == self.saved {
            return;
        }
        self.saved.clone_from(&addon.values);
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

    /// When an idle panel has to look again for an answer or a new frame.
    pub fn deadline(&self) -> Option<Instant> {
        let run = self.run.as_ref()?;
        let soon = Instant::now() + Duration::from_millis(8);
        if run.sent.is_some() {
            return Some(soon);
        }
        // Readings change while it is in sight.
        let later = Instant::now() + Duration::from_millis(200);
        (run.view != View::Hidden).then(|| run.due.map_or(later, |due| due.clamp(soon, later)))
    }

    /// Call often. It starts the add-on and starts it again when its file
    /// changes. True when the display needs a new frame.
    pub fn pump(&mut self, app: &mut App) -> bool {
        let modified = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        if self.modified.is_some() {
            self.save(app);
        }
        if self.modified.is_none() || modified != self.modified {
            // Another program may have come with other files, or with none.
            self.load(app);
            self.modified = Some(modified.unwrap_or(SystemTime::UNIX_EPOCH));
            self.run = None;
            self.stopped = false;
            (self.resident, self.held) = (0, 0);
            app.addons.entry(&self.id).restart();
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
        match run.pump(app, &self.id, now_ms) {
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
        let addon = app.addons.entry(&self.id);
        addon.restart();
        addon.error = Some(why.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_overflows_the_shared_memory_is_stopped() {
        assert_eq!(over(&[(10, 0), (30, 0)], 40), [0usize; 0]);
        // The one that grew, not the largest.
        assert_eq!(over(&[(30, 0), (15, 15)], 40), [1]);
        // All at once, as at a start of the panel: the largest first.
        assert_eq!(over(&[(10, 10), (30, 30), (25, 25)], 20), [1, 2]);
        // One that is stopped holds nothing.
        assert_eq!(over(&[(0, 0), (50, 0)], 40), [1]);
    }

    #[cfg(unix)]
    #[test]
    fn an_add_on_that_does_not_read_cannot_block_the_panel() {
        use std::os::unix::fs::PermissionsExt;
        let name = format!("air-addon-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let run = Run::start(&path).unwrap();
        let began = Instant::now();
        // More than a pipe holds: the thread waits with the first one.
        let mut sent = Ok(());
        for _ in 0..3 {
            sent = sent.and_then(|()| run.send(vec![0; 1 << 20]));
        }
        let took = began.elapsed();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(sent, Err("stopped responding"));
        assert!(took < HUNG);
    }

    #[test]
    fn an_add_on_gets_the_weather_and_the_last_day() {
        let mut ui = crate::Preview::new().unwrap();
        let day = serde_json::json!({"sensors": {"co2": [400.0, null, 420.0]}});
        ui.app.addons.entry("").manifest = Some(Manifest {
            history: true,
            ..Default::default()
        });
        ui.app.set_addon_history(&day);
        ui.app.screen.prefs.location = crate::location::Selection::from_key("Europe/Moscow");
        let feed = crate::app::forecast::tests::live();
        ui.app.sync_display_time(feed["issued_s"].as_i64());
        ui.app.outdoor_update(Some(Ok(&feed)));
        let data = data(&ui.app, "");
        assert_eq!(
            data.history,
            [("co2".into(), vec![Some(400.), None, Some(420.)])]
        );
        assert!(data.weather.is_some_and(|w| !w.city.is_empty()));
    }
}
