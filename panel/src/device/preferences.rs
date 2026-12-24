//! Persist the most recent settled display preferences. Use the existing
//! panel loop's monotonic clock, even when the station has no wall time.
use air_display::{app::preferences::Preferences, app::App, system::Power};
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

    pub fn commit_reset(&mut self, nav: &mut App, dir: &Path) -> bool {
        if !self.writable || !nav.maintenance.reset_pending {
            return false;
        }
        let page = nav.navigation.page;
        match nav.commit_reset(dir) {
            Ok(true) => {
                self.saved = nav.screen.prefs;
                self.failed = None;
                // Keep the stored opt-in, but grey the switch until the worker is ready.
                if self.station && !nav.sensors.can_pm25 {
                    self.pm25_ready(nav, false);
                }
            }
            Ok(false) => return nav.navigation.page != page,
            Err(error) => {
                self.failed = Some(Failure {
                    profile: self.target(nav),
                    retry: None,
                });
                air_journal::report!("reset display preferences: {error}");
            }
        }
        true
    }

    /// The panel can start before the worker publishes its session marker.
    /// Never commit the temporary, greyed-out switch when it reappears.
    pub fn pm25_ready(&self, nav: &mut App, ready: bool) -> bool {
        nav.sync_pm25(ready, &self.saved)
    }

    fn target(&self, nav: &App) -> Preferences {
        let mut p = nav.screen.prefs;
        // A temporary loss of hardware must not erase the stored opt-in.
        if self.station && !nav.sensors.can_pm25 && !nav.maintenance.reset_pending {
            p.pm25.enabled = self.saved.pm25.enabled;
            p.pm25.run = self.saved.pm25.run;
        }
        p
    }

    pub fn is_saved(&self, nav: &App) -> bool {
        self.writable && !nav.screen.save_error && !nav.touching() && self.target(nav) == self.saved
    }

    pub fn flush(&mut self, nav: &mut App, dir: &Path, now: Duration) -> bool {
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
                air_journal::report!("display preferences: {error}");
                redraw
            }
        }
    }

    /// Pass on a requested power off, after `flush` has tried to save. A full
    /// or damaged disk must not leave pulling the battery as the only way.
    pub fn shutdown(&self, nav: &mut App, request: impl FnOnce() -> bool) -> bool {
        // Settings are not saved under a finger. Lifting it comes first.
        if nav.power != Power::Requested || nav.touching() {
            return false;
        }
        if !self.is_saved(nav) {
            air_journal::report!("power off without the latest display preferences");
        }
        nav.power = if request() {
            Power::Waiting
        } else {
            Power::Failed
        };
        true
    }
}
#[cfg(test)]
mod tests;
