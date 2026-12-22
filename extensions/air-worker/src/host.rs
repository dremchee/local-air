//! The panel's side: one worker process, one question at a time.
use crate::wire::{self, Ask, Fault, Loaded, Reply, Request, Turn, Turned, View};
use crate::{package, Action, Inputs, Lines, Message, Tap, LOG, LOGS};
use air_package::api2::{self, Capability, Instance, Request as Permission};
use air_package::{Node, Package, Problem};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// How long a worker may think.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub load: Duration,
    pub turn: Duration,
    /// The worker reports a late callback itself. After this extra time it
    /// is killed.
    pub grace: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            load: Duration::from_secs(5),
            turn: Duration::from_secs(3),
            grace: Duration::from_secs(1),
        }
    }
}

/// A worker that failed this often within [`WINDOW`] stays off.
const FAILURES: usize = 3;
const WINDOW: Duration = Duration::from_secs(60);
/// Taps that wait for the next turn. More are dropped.
const TAPS: usize = 8;
/// A small message to a worker that does not read must not block the panel.
const WRITE: Duration = Duration::from_millis(100);

/// What came out of the worker.
#[derive(Debug)]
pub enum Event {
    /// The program ran and [`Host::package`] has its declarations.
    Loaded,
    /// The actions its handlers asked for and the screens it built, by index.
    Turned {
        actions: Vec<Action>,
        views: Vec<(usize, Node)>,
        problems: Vec<Problem>,
    },
    /// The program cannot be loaded.
    Failed(Vec<Problem>),
    /// The worker crashed or hung. With `restarts` a new one is starting,
    /// otherwise the add-on is off.
    Lost { problem: Problem, restarts: bool },
}

struct Worker {
    child: Child,
    socket: UnixStream,
    replies: Receiver<io::Result<Reply>>,
    /// The question without an answer and when its time is up.
    deadline: Option<Instant>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    fn start(command: &mut Command) -> io::Result<Self> {
        let (socket, theirs) = UnixStream::pair()?;
        socket.set_write_timeout(Some(WRITE))?;
        let child = command
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::from(OwnedFd::from(theirs)))
            .stdout(Stdio::null())
            .spawn()?;
        let (send, replies) = sync_channel(1);
        let worker = Self {
            child,
            socket,
            replies,
            deadline: None,
        };
        let mut reader = worker.socket.try_clone()?;
        // It ends when the worker does.
        std::thread::Builder::new()
            .name("add-on".into())
            .spawn(move || loop {
                let reply = wire::read(&mut reader);
                let last = reply.is_err();
                if send.send(reply).is_err() || last {
                    return;
                }
            })?;
        Ok(worker)
    }

    fn ask(&mut self, ask: Ask, limit: Duration, grace: Duration, now: Instant) {
        let limit_ms = limit.as_millis() as u64;
        let asked = wire::write(&mut self.socket, &Request { limit_ms, ask });
        // The next poll finds a worker lost that does not listen.
        self.deadline = Some(asked.map_or(now, |()| now + limit + grace));
    }
}

/// The program of one add-on.
pub struct Host {
    dir: PathBuf,
    command: Box<dyn Fn() -> Command>,
    limits: Limits,
    manifest: api2::Manifest,
    instance: Instance,
    /// Its bodies hold the last screens that passed the checks.
    package: Option<Package>,
    lines: Lines,
    worker: Option<Worker>,
    /// The program answered its first question.
    ready: bool,
    /// The last turn the worker got, without its taps.
    told: Option<Turn>,
    taps: Vec<Tap>,
    log: Vec<Message>,
    failures: Vec<Instant>,
}

impl Host {
    /// Check the manifest in `dir` and start to load its program in the
    /// worker of `command`. [`Host::poll`] tells how it went.
    pub fn start(
        dir: &Path,
        capabilities: &[Capability],
        limits: Limits,
        command: impl Fn() -> Command + 'static,
        now: Instant,
    ) -> Result<Self, Vec<Problem>> {
        let manifest = api2::Manifest::load(dir, capabilities)?;
        let mut host = Self {
            dir: dir.to_owned(),
            command: Box::new(command),
            limits,
            instance: Instance::new(&manifest, manifest.permissions.clone(), 0),
            lines: Lines {
                entry: manifest.entry.clone(),
                ..Default::default()
            },
            manifest,
            package: None,
            worker: None,
            ready: false,
            told: None,
            taps: Vec::new(),
            log: Vec::new(),
            failures: Vec::new(),
        };
        host.launch(now)
            .map_err(|error| vec![host.problem(0, format!("the add-on cannot start: {error}"))])?;
        Ok(host)
    }

    fn launch(&mut self, now: Instant) -> io::Result<()> {
        self.ready = false;
        self.told = None;
        self.taps.clear();
        let mut worker = Worker::start(&mut (self.command)())?;
        // The worker starts in another folder.
        let ask = Ask::Load(std::path::absolute(&self.dir)?);
        worker.ask(ask, self.limits.load, self.limits.grace, now);
        self.worker = Some(worker);
        Ok(())
    }

    fn problem(&self, line: u32, message: impl Into<String>) -> Problem {
        let entry = &self.manifest.entry;
        Problem {
            code: "lua",
            file: if line == 0 {
                entry.clone()
            } else {
                format!("{entry}:{line}")
            },
            path: String::new(),
            message: message.into(),
        }
    }

    /// The declarations of the program, once it loaded.
    pub fn package(&self) -> Option<&Package> {
        self.package.as_ref()
    }

    /// The lines of the source for problems the panel finds in a screen.
    pub fn lines(&self) -> &Lines {
        &self.lines
    }

    /// The messages of `air.log` since the last call.
    pub fn take_log(&mut self) -> Vec<Message> {
        std::mem::take(&mut self.log)
    }

    /// Whether an answer is on its way.
    pub fn busy(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| worker.deadline.is_some())
    }

    /// The process of the worker, while it runs.
    pub fn process(&self) -> Option<u32> {
        self.worker.as_ref().map(|worker| worker.child.id())
    }

    /// A tap for the next turn.
    pub fn tap(&mut self, tap: Tap) {
        if self.ready && self.taps.len() < TAPS {
            self.taps.push(tap);
        }
    }

    /// Tell the program what changed, unless it still works on the last turn.
    /// Then the next call sends the state of that moment.
    pub fn turn(&mut self, inputs: Inputs, shown: Option<usize>, now: Instant) {
        if !self.ready || self.busy() {
            return;
        }
        let mut turn = Turn {
            inputs,
            shown,
            taps: Vec::new(),
        };
        if self.taps.is_empty() && self.told.as_ref() == Some(&turn) {
            return;
        }
        self.told = Some(turn.clone());
        turn.taps = std::mem::take(&mut self.taps);
        let Limits {
            turn: limit, grace, ..
        } = self.limits;
        if let Some(worker) = &mut self.worker {
            worker.ask(Ask::Turn(turn), limit, grace, now);
        }
    }

    /// What happened since the last call. Never waits.
    pub fn poll(&mut self, now: Instant) -> Option<Event> {
        let worker = self.worker.as_mut()?;
        let reply = match worker.replies.try_recv() {
            Ok(Ok(reply)) if worker.deadline.is_some() => reply,
            Ok(Ok(_)) => return Some(self.lost(0, "the add-on answers without a question", now)),
            Ok(Err(error)) if error.kind() == io::ErrorKind::InvalidData => {
                return Some(self.lost(0, "the add-on sent a broken answer", now))
            }
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                return Some(self.lost(0, "the add-on stopped unexpectedly", now))
            }
            Err(TryRecvError::Empty) => {
                let late = worker.deadline.is_some_and(|deadline| now >= deadline);
                return late.then(|| self.lost(0, "the add-on does not answer", now));
            }
        };
        worker.deadline = None;
        Some(match (reply, self.ready) {
            (Reply::Loaded(loaded), false) => self.loaded(loaded, now),
            (Reply::Failed { problems, log }, false) => {
                self.keep(log);
                self.refuse(problems.into_iter().map(Problem::from).collect(), now)
            }
            (Reply::Turned(turned), true) => self.turned(turned),
            (Reply::Stuck { line }, _) => {
                self.lost(line, "the add-on takes too long and was stopped", now)
            }
            _ => self.lost(0, "the add-on sent a wrong answer", now),
        })
    }

    fn keep(&mut self, log: Vec<Message>) {
        // Every callback of a turn may write.
        let room = (LOGS * 10).saturating_sub(self.log.len());
        let short = |text: String| text.chars().take(LOG).collect();
        self.log
            .extend(log.into_iter().take(room).map(|message| Message {
                place: short(message.place),
                text: short(message.text),
            }));
    }

    fn loaded(&mut self, loaded: Loaded, now: Instant) -> Event {
        self.keep(loaded.log);
        self.lines.settings = loaded.lines;
        match package(&self.dir, &self.manifest, &loaded.declared, &self.lines) {
            // After a restart the panel still shows the first package.
            Ok(package) => {
                let same = |old: &Package| {
                    let ids = |p: &Package| -> Vec<String> {
                        p.screens.iter().map(|screen| screen.id.clone()).collect()
                    };
                    old.settings == package.settings && ids(old) == ids(&package)
                };
                if self.package.as_ref().is_some_and(|old| !same(old)) {
                    return self.lost(0, "the add-on changed, load it again", now);
                }
                self.package.get_or_insert(package);
                self.ready = true;
                Event::Loaded
            }
            Err(problems) => self.refuse(problems, now),
        }
    }

    /// The program does not load. One that ran before is lost instead.
    fn refuse(&mut self, problems: Vec<Problem>, now: Instant) -> Event {
        if self.package.is_some() {
            let first = problems.into_iter().next();
            let problem = first.unwrap_or_else(|| self.problem(0, "the add-on does not load"));
            return self.fail(problem, now);
        }
        self.worker = None;
        Event::Failed(problems)
    }

    fn turned(&mut self, turned: Turned) -> Event {
        self.keep(turned.log);
        let mut problems: Vec<Problem> = turned.problems.into_iter().map(Fault::into).collect();
        let requests: Vec<_> = turned
            .actions
            .iter()
            .filter_map(|action| match *action {
                Action::OpenHistory { sensor, period } => {
                    Some(Permission::OpenHistory { sensor, period })
                }
                _ => None,
            })
            .collect();
        let screens = self.package.as_ref().map_or(0, |p| p.screens.len());
        let mut actions = turned.actions;
        if self.instance.check(0, &requests).is_err() {
            problems.push(self.problem(0, "the add-on asked for something it may not do"));
            actions.clear();
        }
        actions.retain(|action| !matches!(action, Action::Open(screen) if *screen >= screens));
        let mut views = Vec::new();
        for view in turned.views.into_iter().take(screens) {
            let screen = view.screen;
            match self.view(view) {
                Ok(node) => views.push((screen, node)),
                Err(found) => problems.extend(found),
            }
        }
        Event::Turned {
            actions,
            views,
            problems,
        }
    }

    /// Check a built screen as if it came from a file.
    fn view(&mut self, view: View) -> Result<Node, Vec<Problem>> {
        let entry = self.manifest.entry.clone();
        let wrong = vec![self.problem(0, "the add-on sent a broken screen")];
        let Some(package) = &mut self.package else {
            return Err(wrong);
        };
        if view.screen >= package.screens.len() || !view.canvases.iter().all(|c| c.fits()) {
            return Err(wrong);
        }
        let built = Node::build(&entry, &view.tree, &package.settings, &view.canvases);
        self.lines.screens.insert(view.screen, view.lines);
        let node = built.map_err(|found| self.lines.locate_all(view.screen, found))?;
        // Icon files are checked against the tree that names them.
        let body = &mut package.screens[view.screen].body;
        let before = std::mem::replace(body, node.clone());
        let icons = package.icon_problems();
        if icons.is_empty() {
            return Ok(node);
        }
        package.screens[view.screen].body = before;
        Err(self.lines.locate_all(view.screen, icons))
    }

    fn lost(&mut self, line: u32, message: &str, now: Instant) -> Event {
        let problem = self.problem(line, message);
        if self.package.is_none() {
            // It never ran, so another try would only repeat the wait.
            self.worker = None;
            return Event::Failed(vec![problem]);
        }
        self.fail(problem, now)
    }

    fn fail(&mut self, problem: Problem, now: Instant) -> Event {
        self.worker = None;
        self.ready = false;
        self.failures.retain(|&at| now < at + WINDOW);
        self.failures.push(now);
        let restarts = self.failures.len() < FAILURES && self.launch(now).is_ok();
        Event::Lost { problem, restarts }
    }
}
