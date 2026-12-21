//! Installs the add-on of the window on a real CGS1. The `lair` program that
//! opened the window does the work, with its saved session, so passwords and
//! network requests stay out of the simulator.
use crate::log::{self, Entry};
use air_package::Problem;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::mpsc::{channel, Receiver, TryRecvError},
    time::{Duration, Instant},
};

/// How long the question waits for the second click.
const WAIT: Duration = Duration::from_secs(8);
/// A double click does not answer the question it has not shown yet.
const PAUSE: Duration = Duration::from_millis(500);

type Answer = Receiver<std::io::Result<Output>>;

enum State {
    Idle,
    /// Asking `lair` which CGS1 it is signed in to.
    Asking(Answer),
    Confirm {
        host: String,
        since: Instant,
    },
    Installing {
        host: String,
        answer: Answer,
    },
}

pub struct Installer {
    lair: PathBuf,
    state: State,
}

fn start(lair: &Path, args: &[&std::ffi::OsStr]) -> Answer {
    let (send, answer) = channel();
    let mut command = Command::new(lair);
    command.args(args).stdin(Stdio::null());
    std::thread::spawn(move || {
        // The window may be gone when the answer comes.
        let _ = send.send(command.output());
    });
    answer
}

/// The answer once it is there. A lost thread is an error.
fn ready(answer: &Answer) -> Option<Result<Output, String>> {
    match answer.try_recv() {
        Ok(output) => Some(output.map_err(|e| format!("lair: {e}"))),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err("lair gave no answer".into())),
    }
}

/// What `lair` said when it failed.
fn reason(output: &Output) -> String {
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim();
    match said.strip_prefix("lair: ").unwrap_or(said) {
        "" => "lair stopped without a message".into(),
        said => said.into(),
    }
}

impl Installer {
    pub fn new(lair: PathBuf) -> Self {
        Self {
            lair,
            state: State::Idle,
        }
    }

    /// The text of the button.
    pub fn label(&self) -> String {
        match &self.state {
            State::Idle | State::Asking(_) => "Install on a CGS1".into(),
            State::Confirm { host, .. } => format!("Confirm: install on {host}"),
            State::Installing { host, .. } => format!("Installing on {host}…"),
        }
    }

    /// The first click finds the device, the second one installs the add-on
    /// in `dir` on it.
    pub fn click(&mut self, dir: &Path, now: Instant) {
        match &self.state {
            State::Idle => self.state = State::Asking(start(&self.lair, &["host".as_ref()])),
            State::Confirm { host, since } if now >= *since + PAUSE => {
                // The confirmed address, even after a login elsewhere.
                let args = [
                    "install".as_ref(),
                    dir.as_os_str(),
                    "--json".as_ref(),
                    "--host".as_ref(),
                    host.as_ref(),
                ];
                self.state = State::Installing {
                    answer: start(&self.lair, &args),
                    host: host.clone(),
                };
            }
            _ => {}
        }
    }

    /// Take the answer of `lair`. True when the button or the log changed.
    pub fn poll(&mut self, log: &mut Vec<Entry>, now: Instant) -> bool {
        self.state = match &self.state {
            State::Idle => return false,
            State::Confirm { since, .. } => {
                if now < *since + WAIT {
                    return false;
                }
                State::Idle
            }
            State::Asking(answer) => match ready(answer) {
                None => return false,
                Some(Ok(output)) if output.status.success() => State::Confirm {
                    host: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
                    since: now,
                },
                Some(failed) => {
                    let why = failed.map_or_else(|error| error, |output| reason(&output));
                    log::push(log, "Not installed".into(), why, true);
                    State::Idle
                }
            },
            State::Installing { host, answer } => match ready(answer) {
                None => return false,
                Some(result) => {
                    report(log, host, result);
                    State::Idle
                }
            },
        };
        true
    }
}

fn report(log: &mut Vec<Entry>, host: &str, result: Result<Output, String>) {
    let output = match result {
        Ok(output) => output,
        Err(error) => return log::push(log, "Not installed".into(), error, true),
    };
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let word = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    if output.status.success() && reply["ok"] == true {
        let details = format!("{} {}", word(&reply["id"]), word(&reply["version"]));
        return log::push(log, format!("Installed on {host}"), details, false);
    }
    let errors = reply["errors"].as_array().map_or(&[][..], Vec::as_slice);
    if errors.is_empty() {
        log::push(log, "Not installed".into(), reason(&output), true);
    }
    for error in errors {
        let problem = Problem {
            code: "",
            file: word(&error["file"]),
            path: word(&error["path"]),
            message: word(&error["message"]),
        };
        log::problem(log, "Not installed", &problem);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt};

    /// A stand-in for `lair` that runs `script` in a folder of its own.
    fn lair(test: &str, script: &str) -> (PathBuf, Installer) {
        let dir = std::env::temp_dir().join(format!("installer-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let program = dir.join("lair");
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        (dir, Installer::new(program))
    }

    fn wait(installer: &mut Installer, log: &mut Vec<Entry>, now: Instant) {
        let end = Instant::now() + Duration::from_secs(20);
        while !installer.poll(log, now) {
            assert!(Instant::now() < end, "no answer: {}", installer.label());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn lines(log: &[Entry]) -> Vec<String> {
        log.iter()
            .map(|entry| format!("{}|{}", entry.event, entry.details))
            .collect()
    }

    #[test]
    fn the_second_click_installs_on_the_shown_address() {
        let (dir, mut installer) = lair(
            "confirm",
            "case $1 in
            host) echo 192.168.1.20;;
            install) echo \"$@\" > \"$2/args\"; echo '{\"ok\":true,\"id\":\"home.a\",\"version\":\"0.1.0\"}';;
            esac",
        );
        let mut log = Vec::new();
        let now = Instant::now();
        installer.click(&dir, now);
        wait(&mut installer, &mut log, now);
        assert_eq!(installer.label(), "Confirm: install on 192.168.1.20");
        // The end of a double click is not an answer.
        installer.click(&dir, now);
        assert_eq!(installer.label(), "Confirm: install on 192.168.1.20");
        installer.click(&dir, now + PAUSE);
        assert_eq!(installer.label(), "Installing on 192.168.1.20…");
        wait(&mut installer, &mut log, now);
        assert_eq!(lines(&log), ["Installed on 192.168.1.20|home.a 0.1.0"]);
        assert_eq!(installer.label(), "Install on a CGS1");
        let args = fs::read_to_string(dir.join("args")).unwrap();
        let expected = format!("install {} --json --host 192.168.1.20", dir.display());
        assert_eq!(args.trim(), expected);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unanswered_question_goes_away() {
        let (dir, mut installer) = lair("late", "echo 192.168.1.20");
        let mut log = Vec::new();
        let now = Instant::now();
        installer.click(&dir, now);
        wait(&mut installer, &mut log, now);
        assert!(!installer.poll(&mut log, now + WAIT / 2));
        assert!(installer.poll(&mut log, now + WAIT));
        assert_eq!(installer.label(), "Install on a CGS1");
        assert!(log.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failure_says_why() {
        let now = Instant::now();
        let mut log = Vec::new();
        let (dir, mut installer) = lair("login", "echo 'lair: run lair login' >&2; exit 1");
        installer.click(&dir, now);
        wait(&mut installer, &mut log, now);
        assert_eq!(installer.label(), "Install on a CGS1");
        fs::remove_dir_all(dir).unwrap();

        let (dir, mut installer) = lair(
            "problems",
            "[ $1 = host ] && echo 10.0.0.2 && exit
            echo '{\"ok\":false,\"errors\":[{\"code\":\"x\",\"file\":\"settings.json\",\"path\":\"/items\",\"message\":\"bad\"}]}'; exit 1",
        );
        installer.click(&dir, now);
        wait(&mut installer, &mut log, now);
        installer.click(&dir, now + PAUSE);
        wait(&mut installer, &mut log, now);
        assert_eq!(
            lines(&log),
            [
                "Not installed|run lair login",
                "Not installed, settings.json|/items: bad"
            ]
        );
        assert!(log.iter().all(|entry| entry.error));
        fs::remove_dir_all(dir).unwrap();
    }
}
