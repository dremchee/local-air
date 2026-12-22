//! The side of the worker process: answers the questions of an
//! [`air_worker::Host`] with one add-on.
use crate::{Action, Addon, Problem};
use air_worker::wire::{self, Ask, Fault, Loaded, Reply, Request, Turn, Turned};
use std::io;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    mpsc::{channel, RecvTimeoutError},
    Arc, Mutex,
};
use std::time::Duration;

/// Answer on the socket that is the standard input until the panel closes it.
pub fn serve() -> io::Result<()> {
    let mut socket = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    let out = Arc::new(Mutex::new(socket.try_clone()?));
    let line = Arc::new(AtomicU32::new(0));
    // The time of each question, then a message without one for its answer.
    let (watch, watched) = channel::<Option<Duration>>();
    let (late, at) = (out.clone(), line.clone());
    std::thread::spawn(move || {
        while let Ok(limit) = watched.recv() {
            let Some(limit) = limit else { continue };
            if watched.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
                // A callback that hangs cannot be stopped, only its process.
                // This also ends a worker whose panel is gone.
                let line = at.load(Ordering::Relaxed);
                if let Ok(mut out) = late.lock() {
                    let _ = wire::write(&mut *out, &Reply::Stuck { line });
                    std::process::exit(1);
                }
            }
        }
    });
    let mut running: Option<Running> = None;
    loop {
        let request: Request = match wire::read(&mut socket) {
            Ok(request) => request,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(error) => return Err(error),
        };
        let _ = watch.send(Some(Duration::from_millis(request.limit_ms)));
        let reply = match (request.ask, &mut running) {
            (Ask::Load(dir), _) => {
                let mut log = Vec::new();
                match Addon::load_with(&dir, line.clone(), &mut log) {
                    Ok(mut addon) => {
                        let loaded = Loaded {
                            declared: addon.tables.clone(),
                            lines: addon.lines.settings.clone(),
                            log: addon.take_log(),
                        };
                        running = Some(Running { addon, shown: None });
                        Reply::Loaded(loaded)
                    }
                    Err(problems) => Reply::Failed {
                        problems: problems.into_iter().map(Fault::from).collect(),
                        log,
                    },
                }
            }
            (Ask::Turn(turn), Some(running)) => Reply::Turned(running.turn(turn)),
            (Ask::Turn(_), None) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "a turn before the add-on",
                ))
            }
        };
        let mut out = out
            .lock()
            .map_err(|_| io::Error::other("the watch failed"))?;
        let _ = watch.send(None);
        wire::write(&mut *out, &reply)?;
    }
}

struct Running {
    addon: Addon,
    /// The screen on the display, which gets `show`, `hide` and events.
    shown: Option<usize>,
}

impl Running {
    fn turn(&mut self, turn: Turn) -> Turned {
        let addon = &mut self.addon;
        let screens = addon.package.screens.len();
        let shown = turn.shown.filter(|&screen| screen < screens);
        let mut results: Vec<Result<Vec<Action>, Problem>> = Vec::new();
        if shown == self.shown {
            results.push(addon.update(turn.inputs, shown.is_some()));
        } else {
            if let Some(screen) = self.shown {
                results.push(addon.hide(screen));
            }
            results.push(addon.update(turn.inputs, false));
            if let Some(screen) = shown {
                results.push(addon.show(screen));
            }
            self.shown = shown;
        }
        for tap in turn.taps {
            if tap.screen < screens {
                results.push(addon.tap(tap.screen, &tap.id, tap.at));
            }
        }
        let mut turned = Turned::default();
        for result in results {
            match result {
                Ok(actions) => turned.actions.extend(actions),
                Err(problem) => turned.problems.push(problem.into()),
            }
        }
        // A neighbour shows during a swipe, so all screens stay current.
        if addon.dirty() {
            for screen in 0..screens {
                match addon.build(screen) {
                    Ok(view) => turned.views.push(view),
                    Err(problems) => turned
                        .problems
                        .extend(problems.into_iter().map(Fault::from)),
                }
            }
        }
        turned.log = addon.take_log();
        turned
    }
}

#[cfg(test)]
mod tests;
