//! What happened to the add-on since the simulator started. The side panel
//! lists it under Logs, with the same problems the terminal prints.

/// The list with the text of the install button under it.
pub struct Events<'a> {
    pub entries: &'a [Entry],
    pub install: Option<String>,
}

/// Older entries leave the list.
const KEEP: usize = 200;

pub struct Entry {
    /// The local time as HH:MM:SS.
    pub time: String,
    /// The first line: what happened and to which file.
    pub event: String,
    /// The second line.
    pub details: String,
    pub error: bool,
}

impl Entry {
    /// The entry in one line for the status bar.
    pub fn line(&self) -> String {
        format!("{} at {}: {}", self.event, self.time, self.details)
    }
}

/// Add an entry with the time of this computer.
pub fn push(log: &mut Vec<Entry>, event: String, details: String, error: bool) {
    if log.len() == KEEP {
        log.remove(0);
    }
    log.push(Entry {
        time: now(),
        event,
        details,
        error,
    });
}

/// Add a problem of the add-on after `event`, such as `Load failed`.
pub fn problem(log: &mut Vec<Entry>, event: &str, problem: &air_package::Problem) {
    let place = if problem.path.is_empty() {
        String::new()
    } else {
        format!("{}: ", problem.path)
    };
    let event = format!("{event}, {}", problem.file);
    push(log, event, place + &problem.message, true);
}

/// The local time of this computer. SQLite knows the time zone.
fn now() -> String {
    rusqlite::Connection::open_in_memory()
        .and_then(|db| db.query_row("SELECT time('now', 'localtime')", [], |row| row.get(0)))
        .unwrap_or_default()
}
