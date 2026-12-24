//! Opt-in debug journal of the CGS1 programs.
//!
//! Unlike the stock firmware, which writes about 2 MB of logs to flash every
//! day, nothing is written until the owner turns the journal on. Each process
//! keeps its own file and one rotated copy, so the journal never exceeds
//! `2 × LIMIT` per process. Every record opens the file again: clearing works
//! while another process keeps writing. Records hold status words, counters
//! and errors only, never network names, keys or passwords.
#![forbid(unsafe_code)]
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

/// Directory of the journal under the Local Air root.
pub const DIR: &str = "debug";
/// Present while the journal is on.
const MARKER: &str = "enabled";
/// Size of one file before it replaces the rotated copy.
pub const LIMIT: u64 = 128 * 1024;
/// Longest message kept in one record.
const MESSAGE: usize = 400;

struct Journal {
    dir: PathBuf,
    process: &'static str,
    lock: Mutex<()>,
}

static JOURNAL: OnceLock<Journal> = OnceLock::new();
static LISTENER: OnceLock<fn(&str, &str)> = OnceLock::new();

/// Pass every record to `listener` with its area. The simulator shows them.
pub fn listen(listener: fn(&str, &str)) {
    let _ = LISTENER.set(listener);
}

/// Whether anyone keeps the records.
pub fn active() -> bool {
    JOURNAL.get().is_some() || LISTENER.get().is_some()
}

/// Called once by a program running on the device. Without it, records only
/// go to standard error, as in tests, previews and on a Mac.
pub fn init(root: &Path, process: &'static str) {
    let _ = JOURNAL.set(Journal {
        dir: root.join(DIR),
        process,
        lock: Mutex::new(()),
    });
}

/// The journal directory of this process, if it runs on the device.
pub fn dir() -> Option<&'static Path> {
    JOURNAL.get().map(|j| j.dir.as_path())
}

pub fn enabled(dir: &Path) -> bool {
    dir.join(MARKER).is_file()
}

/// Turn the journal on or off. Turning it off keeps the records.
pub fn set_enabled(dir: &Path, on: bool) -> io::Result<()> {
    let marker = dir.join(MARKER);
    if on {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        private(&marker)?;
        record("journal", "on");
        Ok(())
    } else {
        record("journal", "off");
        match fs::remove_file(marker) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Delete every record and keep the switch as it is.
pub fn clear(dir: &Path) -> io::Result<()> {
    for path in files(dir)? {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => (),
        }
    }
    Ok(())
}

/// Bytes the records take on flash.
pub fn size(dir: &Path) -> u64 {
    files(dir)
        .unwrap_or_default()
        .iter()
        .filter_map(|p| fs::symlink_metadata(p).ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// All records of every process, oldest first.
pub fn read(dir: &Path) -> io::Result<String> {
    let mut lines = Vec::new();
    for path in files(dir)? {
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() || meta.len() > 2 * LIMIT {
            continue;
        }
        let text = String::from_utf8_lossy(&fs::read(&path)?).into_owned();
        lines.extend(text.lines().map(str::to_owned));
    }
    // Every line starts with a UTC time of the same width, and the sort is
    // stable, so the records of one process keep their order.
    lines.sort_by(|a, b| a.get(..24).cmp(&b.get(..24)));
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

// The rotated copy first, so that a stable sort keeps a process in order.
fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with(".log") || n.ends_with(".log.1"))
            })
            .collect::<Vec<_>>(),
    };
    found.sort_by_key(|p| (!p.to_string_lossy().ends_with(".1"), p.clone()));
    Ok(found)
}

fn private(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}

/// Append one record while the journal is on. Errors are ignored: the
/// journal must never disturb the program it describes.
pub fn record(area: &str, message: &str) {
    if let Some(listener) = LISTENER.get() {
        listener(short(area), message);
    }
    let Some(journal) = JOURNAL.get() else {
        return;
    };
    if !enabled(&journal.dir) {
        return;
    }
    let line = line(now(), journal.process, area, message);
    let _guard = journal.lock.lock();
    let _ = write(&journal.dir, journal.process, &line);
}

fn write(dir: &Path, process: &str, line: &str) -> io::Result<()> {
    let path = dir.join(format!("{process}.log"));
    let len = fs::symlink_metadata(&path).map_or(0, |m| m.len());
    if len > 0 && len + line.len() as u64 > LIMIT {
        fs::rename(&path, dir.join(format!("{process}.log.1")))?;
    }
    private(&path)?.write_all(line.as_bytes())
}

fn now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

fn line(millis: u128, process: &str, area: &str, message: &str) -> String {
    let mut text: String = message
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MESSAGE)
        .collect();
    text.truncate(text.trim_end().len());
    let area = short(area);
    format!("{} {process} {area}: {text}\n", time(millis))
}

/// A module path without its crate.
fn short(area: &str) -> &str {
    area.split_once("::").map_or(area, |(_, rest)| rest)
}

/// UTC in ISO 8601 with milliseconds, 24 characters.
fn time(millis: u128) -> String {
    let secs = (millis / 1000) as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Days to a civil date, after Howard Hinnant's algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60,
        millis % 1000
    )
}

/// Print to standard error and keep the line in the journal.
#[macro_export]
macro_rules! report {
    ($($arg:tt)*) => {{
        let line = format!($($arg)*);
        eprintln!("{line}");
        $crate::record(module_path!(), &line);
    }};
}

/// Keep a routine step in the journal only.
#[macro_export]
macro_rules! note {
    ($($arg:tt)*) => {{
        if $crate::active() {
            $crate::record(module_path!(), &format!($($arg)*));
        }
    }};
}

#[cfg(test)]
mod tests;
