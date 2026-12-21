//! Best-effort LCD transitions in the private directory validated by Session::station.
use air_display::{app::App, nav::Page, screen::Mode};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

const LIMIT: usize = 24;

// Page contains only screen variants, timer selectors and sensor indices.
// Keep editors, entered text and live data out of this snapshot.
#[derive(PartialEq)]
struct View(Page, Mode, &'static str, &'static str, bool, &'static str);

pub(super) struct Trace {
    directory: PathBuf,
    header: String,
    previous: Option<View>,
    sequence: u64,
    lines: VecDeque<String>,
}

impl Trace {
    #[cfg(target_os = "linux")]
    pub(super) fn trial(directory: &Path) -> Option<Self> {
        Self::new(directory, &std::env::var("LOCAL_AIR_PANEL_SHA256").ok()?)
    }

    fn new(directory: &Path, hash: &str) -> Option<Self> {
        if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        Some(Self {
            directory: directory.into(),
            header: format!("v1 {hash} {}\n", std::process::id()),
            previous: None,
            sequence: 0,
            lines: VecDeque::with_capacity(LIMIT),
        })
    }

    pub(super) fn record(&mut self, nav: &App, start: Instant) {
        let metric = if matches!(nav.navigation.page, Page::History | Page::Legend) {
            nav.history_metric().key()
        } else {
            air_display::KEYS.get(nav.navigation.selected).copied()
        };
        let web = if nav.connectivity.web.failed {
            "failed"
        } else if !nav.screen.prefs.web_enabled {
            "off"
        } else if nav.connectivity.web.pending.is_some() {
            "pending"
        } else {
            "enabled"
        };
        let view = View(
            nav.navigation.page,
            nav.screen.mode,
            metric.unwrap_or("unknown"),
            nav.history.window.name(),
            nav.screen.save_error,
            web,
        );
        if self.previous.as_ref() == Some(&view) {
            return;
        }
        self.sequence += 1;
        if self.lines.len() == LIMIT {
            self.lines.pop_front();
        }
        let View(page, mode, selected, window, error, web) = view;
        self.lines.push_back(format!(
            "{} {} {page:?} {mode:?} {selected} {window} {} {web}\n",
            self.sequence,
            start.elapsed().as_millis(),
            u8::from(error)
        ));
        self.previous = Some(view);

        let mut text = self.header.clone();
        for line in &self.lines {
            text.push_str(line);
        }
        let next = self.directory.join("panel.events.next");
        if fs::write(&next, text).is_ok() {
            let _ = fs::rename(next, self.directory.join("panel.events"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_lowercase_trial_hashes() {
        for hash in [
            String::new(),
            "a".repeat(63),
            "A".repeat(64),
            "z".repeat(64),
            "0".repeat(65),
        ] {
            assert!(Trace::new(Path::new("."), &hash).is_none());
        }
    }

    #[test]
    fn unchanged_frames_skip_writes_and_transitions_roll_over() {
        let directory = std::env::temp_dir().join(format!("panel-trace-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let file = directory.join("panel.events");
        let hash = "ab".repeat(32);
        let mut trace = Trace::new(&directory, &hash).unwrap();
        let mut nav = App::default();
        let start = Instant::now();
        trace.record(&nav, start);
        fs::remove_file(&file).unwrap();
        trace.record(&nav, start);
        assert!(!file.exists());

        nav.navigation.page = Page::Wifi(air_display::wifi::View::Password);
        nav.navigation.selected = 2;
        nav.history.window = air_display::history::Window::Month;
        nav.screen.prefs.web_enabled = true;
        nav.connectivity.web.address = "must not appear in debug output".into();
        for _ in 0..25 {
            nav.screen.save_error = !nav.screen.save_error;
            trace.record(&nav, start);
        }
        let data = fs::read_to_string(&file).unwrap();
        fs::remove_file(file).unwrap();
        fs::remove_dir(directory).unwrap();
        let mut lines = data.lines();
        assert_eq!(
            lines.next().unwrap(),
            format!("v1 {hash} {}", std::process::id())
        );
        for seq in 3..=26 {
            let mut fields = lines.next().unwrap().splitn(3, ' ');
            assert_eq!(fields.next().unwrap(), seq.to_string());
            fields.next().unwrap().parse::<u64>().unwrap();
            assert_eq!(
                fields.next().unwrap(),
                format!("Wifi(Password) Active co2 30d {} enabled", (seq + 1) % 2)
            );
        }
        assert!(lines.next().is_none());
    }
}
