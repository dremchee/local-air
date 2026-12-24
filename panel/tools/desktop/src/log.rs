//! Messages of the panel since the simulator started. `air_journal::report!`
//! and `note!` in the panel's code write them, on the device into the debug
//! journal and here into the side panel, under Logs.
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Older entries leave the list.
const KEEP: usize = 200;

static LOG: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

#[derive(Hash)]
pub struct Entry {
    /// The local time as HH:MM:SS.
    pub time: String,
    /// The first line: the module the message comes from.
    pub area: String,
    /// The second line.
    pub message: String,
}

impl Entry {
    /// The entry in one line for the status bar.
    pub fn line(&self) -> String {
        let first = self.message.lines().next().unwrap_or_default();
        format!("{} at {}: {first}", self.area, self.time)
    }
}

/// Listen to the messages of the panel from now on.
pub fn listen() {
    air_journal::listen(push);
}

pub fn entries() -> MutexGuard<'static, Vec<Entry>> {
    LOG.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Add an entry with the time of this computer.
pub fn push(area: &str, message: &str) {
    let entry = Entry {
        time: now(),
        area: area.into(),
        message: message.into(),
    };
    let mut log = entries();
    if log.len() == KEEP {
        log.remove(0);
    }
    log.push(entry);
}

/// The local time of this computer. SQLite knows the time zone.
fn now() -> String {
    rusqlite::Connection::open_in_memory()
        .and_then(|db| db.query_row("SELECT time('now', 'localtime')", [], |row| row.get(0)))
        .unwrap_or_default()
}
