//! Power is modal: cancellation must preserve the page, its cursor and its draft.
use crate::{app::App, nav::Page, screen::Mode, touch::Pointer, Result};
use device_paths::session::{valid_ticket, SHUTDOWN_REQUEST, SHUTDOWN_TOKEN};
use std::{fs, path::Path, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Supply {
    Charging,
    Full,
    Battery,
}

impl Supply {
    pub fn parse(status: &str) -> Option<Self> {
        match status.trim() {
            "Charging" => Some(Self::Charging),
            "Full" => Some(Self::Full),
            "Discharging" => Some(Self::Battery),
            _ => None,
        }
    }

    pub fn external(self) -> bool {
        self != Self::Battery
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    #[default]
    Closed,
    Menu,
    Requested,
    Waiting,
    Unavailable,
    Failed,
}

impl App {
    /// Consume the one-shot UI action. Only a committed file becomes live.
    pub fn commit_reset(&mut self, dir: &Path) -> Result<bool> {
        if !std::mem::take(&mut self.maintenance.reset_pending)
            || self.navigation.page != Page::Reset(crate::reset::View::Confirm)
            || self.screen.mode != Mode::Active
            || self.power != Power::Closed
            || self.touching()
            || self.screen.save_error
        {
            return Ok(false);
        }
        if let Err(e) = self.reset_settings(dir, |nav| nav.screen.prefs.save(dir)) {
            if crate::app::reset::busy(e.as_ref()) {
                // A retry must pass through the destructive confirmation again.
                self.navigation.page = Page::Reset(crate::reset::View::Busy);
                return Ok(false);
            }
            self.screen.save_error = true;
            return Err(e);
        }
        Ok(true)
    }
    pub fn hold_power(&mut self, now: Duration) -> bool {
        if !self.screen.held(now) || self.power != Power::Closed {
            return false;
        }
        self.input_at(Pointer::Cancel, now);
        self.screen.wake(now);
        self.navigation.motion.cancel();
        self.power = Power::Menu;
        true
    }
    pub fn power_key(&mut self, down: bool, now: Duration) -> bool {
        if matches!(self.power, Power::Requested | Power::Waiting) {
            return false;
        }
        if !down && self.hold_power(now) {
            return true;
        }
        if self.screen.power_key(down, now) {
            self.input_at(Pointer::Cancel, now);
            self.navigation.motion.cancel();
            if self.power != Power::Closed {
                self.power = Power::Closed;
                self.screen.wake(now);
            }
            return true;
        }
        false
    }
    pub fn sync_display_time(&mut self, raw: Option<i64>) {
        let had_summary = self.has_summary();
        self.screen.clock_unavailable = raw.is_none();
        if raw.is_none() && had_summary {
            self.reconcile_summary();
        }
        let chosen = self.editors.datetime.pending.take();
        let Some(raw) = raw else {
            if !self.editors.datetime.recovering()
                && matches!(
                    self.navigation.page,
                    Page::DateTime(crate::datetime::View::Date | crate::datetime::View::Time)
                )
            {
                // A finger on the picker must not release on a switch below it.
                self.editors.datetime.cancel();
                self.reply_page(Page::DateTime(crate::datetime::View::Main), true);
            }
            return;
        };
        // Keep acquisition on UTC even if the user moves the displayed clock back.
        // Stepping CLOCK_REALTIME would terminate the station's monotonicity check.
        let p = &mut self.screen.prefs;
        p.correct_clock(chosen.map(|chosen| (chosen, raw)));
        self.screen.unix = raw + p.correction;
        if had_summary {
            self.reconcile_summary();
        }
    }
    /// Advance the screensaver, night mode and brightness to `now`. Call after
    /// [`Self::sync_display_time`]. True when the visible page has to change.
    pub fn tick_screen(&mut self, now: Duration) -> bool {
        let screen = &mut self.screen;
        let seconds = if screen.clock_unavailable {
            0
        } else {
            screen.prefs.clock.seconds_since_midnight(screen.unix)
        };
        let minute = screen.seconds / 60;
        let mode = screen.mode;
        let changed = screen.tick_with_supply(now, seconds, self.supply.map(Supply::external));
        if mode != screen.mode {
            return true;
        }
        if screen.mode != Mode::Active {
            return changed;
        }
        let page = self.navigation.page;
        let shows_time = matches!(
            page,
            Page::Sensors | Page::Quick | Page::Light | Page::Summary | Page::DateTime(_)
        );
        shows_time && minute != screen.seconds / 60
            || changed && matches!(page, Page::Screen | Page::Light)
    }

    pub fn next_caret_blink(&self) -> Option<Duration> {
        (self.focus().is_some() && self.screen.mode == Mode::Active && self.power == Power::Closed)
            .then(|| self.navigation.motion.next_blink())
    }

    pub fn tick_ui(&mut self, now: Duration) -> bool {
        let moving = self.navigation.motion.animating()
            || self.next_caret_blink().is_some_and(|at| now >= at);
        self.navigation.motion.now = now;
        if self.hold_power(now) {
            return true;
        }
        if self.screen.mode != Mode::Active {
            self.navigation.motion.cancel();
            return false;
        }
        if self.power != Power::Closed {
            self.screen.activity(now);
            return self.power == Power::Waiting;
        }
        match self.navigation.page {
            Page::DateTime(_) | Page::NightTime(_) | Page::Pm25Time(_) => {
                self.datetime_tick(now) || moving
            }
            Page::Location(_) => self.location_tick(now) || moving,
            Page::Weather(_) => self.weather_tick(now) || moving,
            Page::Offset(_) => self.editors.offset.tick(now) || moving,
            Page::Wifi(_) => self.connectivity.wifi.tick(now) || moving,
            Page::Update if self.maintenance.firmware.working() => true,
            Page::Diagnostics(crate::about::Diagnostic::Processes)
                if self.about.resources.loading_processes() =>
            {
                true
            }
            _ => {
                let max = if matches!(self.navigation.page, Page::History | Page::Forecast) {
                    self.horizontal_limit()
                } else if let Some(limit) = self.vertical_range() {
                    limit
                } else {
                    return moving;
                };
                if let Some(next) = self.navigation.motion.coast(max) {
                    self.move_list(next);
                }
                moving
            }
        }
    }
}

fn ticket(dir: &Path, name: &str) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let file = dir.join(name);
    let info = fs::symlink_metadata(&file).ok()?;
    if !info.is_file()
        || info.len() != 37
        || info.nlink() != 1
        || info.mode() & 0o077 != 0
        || info.uid() != fs::metadata(dir).ok()?.uid()
    {
        return None;
    }
    let id = fs::read_to_string(file).ok()?;
    valid_ticket(id.as_bytes()).then_some(id)
}
pub fn supported(dir: &Path) -> bool {
    ticket(dir, SHUTDOWN_TOKEN).is_some()
}
fn stopping(dir: &Path) -> bool {
    ["dev.stop", "panel.stop", "station.stop", "return.request"]
        .iter()
        .any(|marker| !matches!(dir.join(marker).try_exists(), Ok(false)))
}

/// A supervisor can request the same orderly shutdown on low charge.
/// Stale or partially published requests must not lock the screen.
pub fn shutdown_pending(dir: &Path) -> bool {
    ticket(dir, SHUTDOWN_REQUEST)
        .is_some_and(|id| ticket(dir, SHUTDOWN_TOKEN).as_ref() == Some(&id) && !stopping(dir))
}

pub(crate) fn request_usb_restart(dir: &Path) -> Result<()> {
    if !supported(dir) || stopping(dir) || dir.join(SHUTDOWN_REQUEST).try_exists()? {
        return Err("USB restart unavailable".into());
    }
    fs::File::create_new(dir.join("usb.restart"))?;
    Ok(())
}

pub(crate) fn usb_restart_timed_out(dir: &Path) -> bool {
    let _ = fs::remove_file(dir.join("usb.restart"));
    // The supervisor consumes the token before removing shutdown.request.
    // Once accepted, even a slow history flush must not offer a second restart.
    !shutdown_pending(dir) && supported(dir)
}

pub fn request_shutdown(dir: &Path) -> Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let id = ticket(dir, SHUTDOWN_TOKEN).ok_or("shutdown unavailable")?;
    let tmp = dir.join("shutdown.tmp");
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let publish = || -> Result<()> {
        file.write_all(id.as_bytes())?;
        file.sync_all()?;
        if ticket(dir, SHUTDOWN_TOKEN).as_ref() != Some(&id) || stopping(dir) {
            return Err("session ended".into());
        }
        fs::hard_link(&tmp, dir.join(SHUTDOWN_REQUEST))?;
        Ok(())
    };
    let result = {
        let mut publish = publish;
        publish()
    };
    let _ = fs::remove_file(tmp);
    result
}

#[cfg(test)]
mod tests;
