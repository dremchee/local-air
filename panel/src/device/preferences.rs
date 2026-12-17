//! Persist the most recent settled display preferences. Use the existing
//! panel loop's monotonic clock, even when the station has no wall time.
use air_display::{nav::Navigation, screen::Preferences, system::Power};
use std::{path::Path, time::Duration};

struct Failure {
    profile: Preferences,
    // Failed explicit resets are not pending ordinary edits.
    retry: Option<(Duration, Duration)>,
}

pub(super) struct Writer {
    pub saved: Preferences,
    failed: Option<Failure>,
    writable: bool,
    station: bool,
}

impl Writer {
    pub fn new(saved: Preferences, writable: bool, station: bool) -> Self {
        Self {
            saved,
            writable,
            station,
            failed: None,
        }
    }

    pub fn commit_reset(&mut self, nav: &mut Navigation, dir: &Path) -> bool {
        if !self.writable || !nav.reset_pending {
            return false;
        }
        match nav.commit_reset(dir) {
            Ok(true) => {
                self.saved = nav.screen.prefs;
                self.failed = None;
                // Keep the stored opt-in, but grey the switch until the worker is ready.
                if self.station && !nav.can_pm25 {
                    nav.screen.prefs.pm25_enabled = false;
                }
            }
            Ok(false) => return false,
            Err(error) => {
                self.failed = Some(Failure {
                    profile: self.target(nav),
                    retry: None,
                });
                eprintln!("reset display preferences: {error}");
            }
        }
        true
    }

    /// The panel can start before the worker publishes its session marker.
    /// Never commit the temporary, greyed-out switch when it reappears.
    pub fn pm25_ready(&self, nav: &mut Navigation, ready: bool) -> bool {
        let changed = nav.can_pm25 != ready;
        nav.can_pm25 = ready;
        if changed || !ready {
            let previous = nav.screen.prefs.pm25_enabled;
            nav.screen.prefs.pm25_enabled = ready && self.saved.pm25_enabled;
            nav.screen.prefs.pm25_run = self.saved.pm25_run;
            return changed || previous != nav.screen.prefs.pm25_enabled;
        }
        false
    }

    fn target(&self, nav: &Navigation) -> Preferences {
        let mut p = nav.screen.prefs;
        // A temporary loss of hardware must not erase the stored opt-in.
        if self.station && !nav.can_pm25 {
            p.pm25_enabled = self.saved.pm25_enabled;
            p.pm25_run = self.saved.pm25_run;
        }
        p
    }

    pub fn is_saved(&self, nav: &Navigation) -> bool {
        self.writable && !nav.screen.save_error && !nav.touching() && self.target(nav) == self.saved
    }

    pub fn flush(&mut self, nav: &mut Navigation, dir: &Path, now: Duration) -> bool {
        if !self.writable || nav.touching() {
            return false;
        }
        let p = self.target(nav);
        if p == self.saved && !nav.screen.save_error {
            return false;
        }
        let delay = match self.failed.as_ref().filter(|f| f.profile == p) {
            Some(f) => match f.retry {
                None => return false,
                Some((due, _)) if now < due && nav.power != Power::Requested => return false,
                Some((_, prior)) => (prior * 2).min(Duration::from_secs(300)),
            },
            None => Duration::from_secs(5),
        };
        match p.save(dir) {
            Ok(()) => {
                self.saved = p;
                self.failed = None;
                nav.screen.save_error = false;
                true
            }
            Err(error) => {
                let redraw = !nav.screen.save_error;
                nav.screen.save_error = true;
                self.failed = Some(Failure {
                    profile: p,
                    retry: Some((now.saturating_add(delay), delay)),
                });
                eprintln!("display preferences: {error}");
                redraw
            }
        }
    }
}
#[cfg(test)]
mod tests;
