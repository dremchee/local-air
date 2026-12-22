//! Runs the add-on of the open page as a process of its own. It can crash or
//! hang without taking the panel with it: there is one input in flight at a
//! time, and a thread reads the answers.
use crate::{app::App, nav::Page, screen::Mode, system::Power, KEYS, SENSORS};
use air_addon::wire::{self, Data, Frame, Input, Reading};
use std::{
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
}

struct Run {
    child: Child,
    input: ChildStdin,
    frames: Receiver<io::Result<Frame>>,
    /// When the input without an answer was sent.
    sent: Option<Instant>,
    /// When the add-on wants a frame without input.
    due: Option<Instant>,
    data: Data,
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
        let (tx, frames) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            if let Err(e) = wire::read_hello(&mut output) {
                let _ = tx.send(Err(e));
                return;
            }
            loop {
                let frame = Frame::read(&mut output);
                let failed = frame.is_err();
                if tx.send(frame).is_err() || failed {
                    return;
                }
            }
        });
        Ok(Self {
            child,
            input,
            frames,
            sent: None,
            due: Some(Instant::now()),
            data: Data::default(),
        })
    }

    /// Takes the answer, then asks for the next frame when there is a reason.
    /// True when there is something new to draw.
    fn pump(&mut self, app: &mut App, now_ms: u64) -> Result<bool, String> {
        let now = Instant::now();
        let mut changed = false;
        match self.frames.try_recv() {
            Ok(Ok(frame)) => {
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
        let data = data(app);
        if app.addon.touches.is_empty() && data == self.data && self.due.is_none_or(|due| now < due)
        {
            return Ok(changed);
        }
        self.data = data.clone();
        Input {
            now_ms,
            touches: std::mem::take(&mut app.addon.touches),
            data,
        }
        .write(&mut self.input)
        .map_err(|_| "stopped")?;
        self.sent = Some(now);
        Ok(changed)
    }
}

fn data(app: &App) -> Data {
    let prefs = &app.screen.prefs;
    Data {
        locale: serde_json::to_value(prefs.locale)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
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
    }
}

impl Host {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            modified: None,
            run: None,
            started: Instant::now(),
        }
    }

    /// Call often. It starts the add-on when its page opens, stops it when
    /// the page closes and starts it again when its file changes. True when
    /// the display needs a new frame.
    pub fn pump(&mut self, app: &mut App) -> bool {
        if app.navigation.page != Page::Addon {
            if self.run.take().is_some() || app.addon.error.is_some() {
                app.addon.restart();
            }
            self.modified = None;
            return false;
        }
        if app.screen.mode != Mode::Active || app.power != Power::Closed {
            return false;
        }
        let modified = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        if self.modified.is_none() || modified != self.modified {
            self.modified = Some(modified.unwrap_or(SystemTime::UNIX_EPOCH));
            self.run = None;
            app.addon.restart();
            app.addon.name = self
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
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
