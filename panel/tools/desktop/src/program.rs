//! Shows an add-on with API 2, whose code runs in a process of its own: sends
//! it the readings, settings and taps of the simulator and draws its answers.
use crate::log::{self, Entry};
use air_display::{
    app::packages::{CarouselScreen, Registry},
    history::Window,
    locale::Locale,
    nav::Page,
    Preview, SENSORS,
};
use air_package::{Problem, Value};
use air_worker::{Action, Event, Host, Inputs, Limits, Reading, Status, Tap};
use std::{path::Path, process::Command, time::Instant};

/// The argument that makes this program the worker of an add-on.
pub const WORKER: &str = "--addon-worker";

pub struct Program {
    host: Host,
    /// What takes the place of the current add-on after its first turn.
    registry: Option<Registry>,
    /// The last error, reported once until the add-on runs again.
    error: Option<Problem>,
}

/// How far a new version is.
pub enum Progress {
    Waiting,
    Ready,
    Failed(Vec<Problem>),
}

/// This program again, as a worker.
#[cfg(not(test))]
fn worker() -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap_or_default());
    command.arg(WORKER);
    command
}

/// The test program again, with only the test that is a worker.
#[cfg(test)]
fn worker() -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", "program::tests::worker_process", "--ignored"]);
    command
}

fn inputs(ui: &Preview, values: &[Value]) -> Inputs {
    let app = &ui.app;
    let reading = |card: usize| {
        let (value, state) = app.package_reading(card);
        let status = match (value, state) {
            (Some(_), _) => Status::Ok,
            (None, "collecting" | "preparing" | "initializing") => Status::Warming,
            (None, "stale") => Status::Stale,
            (None, _) => Status::Missing,
        };
        Reading { status, value }
    };
    Inputs {
        sensors: SENSORS
            .iter()
            .enumerate()
            .map(|(card, &sensor)| (sensor, reading(card)))
            .collect(),
        settings: values.to_vec(),
        russian: app.screen.prefs.locale == Locale::Ru,
        clock: ui.egui.clock_texts(app),
    }
}

/// The add-on screen on the display. The simulator has one add-on.
fn shown(ui: &Preview) -> Option<usize> {
    ui.app.package_screen_at().map(|at| at.screen)
}

fn at(screen: usize) -> CarouselScreen {
    CarouselScreen { package: 0, screen }
}

impl Program {
    /// Start the add-on in `dir` in a process of its own.
    pub fn start(dir: &Path, now: Instant) -> Result<Self, Vec<Problem>> {
        let limits = Limits::default();
        Ok(Self {
            host: Host::start(dir, &air_lua::CAPABILITIES, limits, worker, now)?,
            registry: None,
            error: None,
        })
    }

    /// Whether the display waits for the add-on.
    pub fn busy(&self) -> bool {
        self.host.busy()
    }

    /// Load the add-on, draw its screens and only then put it in place of
    /// the current one. The display goes on meanwhile.
    pub fn prepare(
        &mut self,
        store: &Path,
        ui: &mut Preview,
        log: &mut Vec<Entry>,
        now: Instant,
    ) -> Progress {
        let event = self.host.poll(now);
        messages(&mut self.host, log);
        match event {
            None => Progress::Waiting,
            Some(Event::Failed(problems)) => Progress::Failed(problems),
            Some(Event::Lost { problem, .. }) => Progress::Failed(vec![problem]),
            Some(Event::Loaded) => {
                let mut registry = Registry::default();
                if let Some(package) = self.host.package() {
                    registry.add(package.clone());
                }
                // The stored settings decide what the first view shows.
                registry.store_in(store);
                let inputs = inputs(ui, &registry.installed[0].values);
                self.registry = Some(registry);
                self.host.turn(inputs, None, now);
                Progress::Waiting
            }
            Some(Event::Turned {
                views, problems, ..
            }) => {
                if !problems.is_empty() {
                    return Progress::Failed(problems);
                }
                let Some(mut registry) = self.registry.take() else {
                    return Progress::Waiting;
                };
                let check = ui.egui.package_check();
                let package = &mut registry.installed[0].package;
                for (screen, body) in views {
                    package.screens[screen].body = body;
                    // The screens after this one are still empty.
                    let problems = check(package);
                    if !problems.is_empty() {
                        return Progress::Failed(self.host.lines().locate_all(screen, problems));
                    }
                }
                place(ui, registry);
                Progress::Ready
            }
        }
    }

    /// Show what the add-on answered and pass it what happened since. True
    /// when the display may have changed.
    pub fn tick(&mut self, ui: &mut Preview, log: &mut Vec<Entry>, now: Instant) -> bool {
        let mut changed = false;
        while let Some(event) = self.host.poll(now) {
            // What it logged comes before what went wrong after that.
            changed |= messages(&mut self.host, log);
            changed |= self.answered(event, ui, log);
        }
        for tap in std::mem::take(&mut ui.app.packages.taps) {
            if let Some((id, point)) = ui.egui.package_target(tap) {
                self.host.tap(Tap {
                    screen: tap.at.screen,
                    id,
                    at: point,
                });
            }
        }
        if let Some(installed) = ui.app.packages.installed.first() {
            let inputs = inputs(ui, &installed.values);
            self.host.turn(inputs, shown(ui), now);
        }
        changed
    }

    fn answered(&mut self, event: Event, ui: &mut Preview, log: &mut Vec<Entry>) -> bool {
        let (actions, views, mut problems) = match event {
            Event::Loaded => return false,
            Event::Turned {
                actions,
                views,
                problems,
            } => (actions, views, problems),
            Event::Lost { problem, restarts } => {
                let event = if restarts {
                    "Stopped, starting again"
                } else {
                    "Turned off after repeated failures"
                };
                eprintln!("{event}: {problem}");
                log::problem(log, event, &problem);
                self.error = Some(problem);
                return true;
            }
            // Only a program that never ran fails, and that one is not here.
            Event::Failed(_) => return false,
        };
        let drawn = !views.is_empty();
        let mut changed = drawn || !actions.is_empty();
        for action in actions {
            act(ui, action);
        }
        for (screen, body) in views {
            let set = ui.egui.set_package_screen(&mut ui.app, at(screen), body);
            if let Err(found) = set {
                problems.extend(self.host.lines().locate_all(screen, found));
            }
        }
        if let Some(problem) = problems.into_iter().next() {
            if self.error.as_ref() != Some(&problem) {
                eprintln!("The add-on failed: {problem}");
                log::problem(log, "Error", &problem);
                self.error = Some(problem);
                changed = true;
            }
        } else if drawn && self.error.take().is_some() {
            log::push(log, "Running again".into(), String::new(), false);
        }
        changed
    }
}

/// Install the new version and stay on the screen the author works on.
fn place(ui: &mut Preview, registry: Registry) {
    let before = shown(ui).map(|screen| {
        let old = &ui.app.packages.installed[0].package.screens[screen];
        (old.id.clone(), ui.app.navigation.page)
    });
    ui.egui.replace_packages(&mut ui.app, registry);
    let Some((id, page)) = before else { return };
    let screens = &ui.app.packages.installed[0].package.screens;
    let same = screens.iter().position(|screen| screen.id == id);
    ui.app.navigation.page = match (same, page) {
        (Some(screen), Page::PackageScreen(..)) => Page::PackageScreen(0, screen as u8),
        (Some(screen), _) => {
            let carousel = ui.app.packages.carousel();
            let place = carousel.iter().position(|&shown| shown == at(screen));
            place.map_or(Page::Sensors, |place| Page::Carousel(place as u8))
        }
        (None, Page::PackageScreen(..)) => Page::Addons,
        (None, _) => Page::Sensors,
    };
}

/// Copy the messages of `air.log`. True when there were some.
fn messages(host: &mut Host, log: &mut Vec<Entry>) -> bool {
    let messages = host.take_log();
    let any = !messages.is_empty();
    for message in messages {
        eprintln!("{}: {}", message.place, message.text);
        log::push(log, message.place, message.text, false);
    }
    any
}

fn act(ui: &mut Preview, action: Action) {
    match action {
        Action::Open(screen) => ui.app.open_package_screen(at(screen)),
        Action::Back => ui.app.leave_package_screen(),
        Action::OpenHistory { sensor, period } => {
            let window = match period {
                air_package::api2::Period::Day => Window::Day,
                air_package::api2::Period::Month => Window::Month,
            };
            ui.app
                .open_package_history(air_display::card(sensor), window);
        }
    }
}

#[cfg(test)]
mod tests;
