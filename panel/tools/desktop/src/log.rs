//! What happened to the add-on since the simulator started. The side panel
//! lists it under Logs, with the same problems the terminal prints.

/// Older entries leave the list.
const KEEP: usize = 200;

pub struct Entry {
    /// The local time as HH:MM:SS.
    pub time: String,
    pub title: &'static str,
    pub error: bool,
    /// Pairs of a line and its quieter second line, which may be empty.
    pub details: Vec<[String; 2]>,
}

pub fn push(log: &mut Vec<Entry>, entry: Entry) {
    if log.len() == KEEP {
        log.remove(0);
    }
    log.push(entry);
}

/// The local time of this computer. SQLite knows the time zone.
pub fn now() -> String {
    rusqlite::Connection::open_in_memory()
        .and_then(|db| db.query_row("SELECT time('now', 'localtime')", [], |row| row.get(0)))
        .unwrap_or_default()
}
