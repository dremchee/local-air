//! Power is modal: cancellation must preserve the page, its cursor and its draft.
use crate::{
    nav::{Navigation, Page},
    screen::Mode,
    touch::Pointer,
    Result,
};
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

impl Navigation {
    /// Consume the one-shot UI action. Only a committed file becomes live.
    pub fn commit_reset(&mut self, dir: &Path) -> Result<bool> {
        if !std::mem::take(&mut self.reset_pending)
            || self.page != Page::Reset(crate::reset::View::Confirm)
            || self.screen.mode != Mode::Active
            || self.power != Power::Closed
            || self.touching()
            || self.screen.save_error
        {
            return Ok(false);
        }
        let mut prefs = crate::screen::Preferences::default();
        // A subsequent start must not reuse the run active before reset.
        prefs.pm25_run = self.screen.prefs.pm25_run;
        prefs.web_enabled = self.screen.prefs.web_enabled;
        if let Err(e) = prefs.save(dir) {
            self.screen.save_error = true;
            return Err(e);
        }
        self.screen.prefs = prefs;
        self.datetime = Default::default();
        self.location = Default::default();
        self.offset = Default::default();
        self.motion.cancel();
        self.page = Page::Menu;
        Ok(true)
    }
    pub fn hold_power(&mut self, now: Duration) -> bool {
        if !self.screen.held(now) || self.power != Power::Closed {
            return false;
        }
        self.input_at(Pointer::Cancel, now);
        self.screen.wake(now);
        self.motion.cancel();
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
            self.motion.cancel();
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
        let chosen = self.datetime.pending.take();
        let Some(raw) = raw else {
            if !self.datetime.recovering()
                && matches!(
                    self.page,
                    Page::DateTime(crate::datetime::View::Date | crate::datetime::View::Time)
                )
            {
                // A finger on the picker must not release on a switch below it.
                self.datetime.cancel();
                self.motion.cancel();
                self.page = Page::DateTime(crate::datetime::View::Main);
            }
            return;
        };
        // Keep acquisition on UTC even if the user moves the displayed clock back.
        // Stepping CLOCK_REALTIME would terminate the station's monotonicity check.
        let p = &mut self.screen.prefs;
        if let Some(chosen) = chosen.filter(|_| !p.clock.automatic) {
            p.correction = chosen - raw;
        }
        if p.clock.automatic {
            p.correction = 0;
        }
        self.screen.unix = raw + p.correction;
        if had_summary {
            self.reconcile_summary();
        }
    }
    pub fn tick_ui(&mut self, now: Duration) -> bool {
        let moving = self.motion.animating();
        self.motion.now = now;
        if self.hold_power(now) {
            return true;
        }
        if self.screen.mode != Mode::Active {
            self.motion.cancel();
            return false;
        }
        if self.power != Power::Closed {
            self.screen.activity(now);
            return self.power == Power::Waiting;
        }
        match self.page {
            Page::DateTime(_) | Page::NightTime(_) => self.datetime_tick(now) || moving,
            Page::Location(_) => self.location_tick(now) || moving,
            Page::Weather(_) => self.weather_tick(now) || moving,
            Page::Offset(_) => self.offset.tick(now) || moving,
            Page::Wifi(_) => self.wifi.tick(now) || moving,
            Page::History | Page::Forecast | Page::Menu | Page::TvocHelp => {
                let max = if matches!(self.page, Page::History | Page::Forecast) {
                    self.horizontal_limit()
                } else {
                    self.vertical_limit()
                };
                if let Some(next) = self.motion.coast(max) {
                    self.move_list(next);
                }
                moving
            }
            _ => moving,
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
    if id.len() != 37 {
        return None;
    }
    id.bytes()
        .enumerate()
        .all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            36 => b == b'\n',
            _ => b.is_ascii_digit() || matches!(b, b'a'..=b'f'),
        })
        .then_some(id)
}
pub fn supported(dir: &Path) -> bool {
    ticket(dir, "shutdown.token").is_some()
}
fn stopping(dir: &Path) -> bool {
    ["dev.stop", "panel.stop", "station.stop", "return.request"]
        .iter()
        .any(|marker| !matches!(dir.join(marker).try_exists(), Ok(false)))
}

/// A supervisor can request the same orderly shutdown on low charge.
/// Stale or partially published requests must not lock the screen.
pub fn shutdown_pending(dir: &Path) -> bool {
    ticket(dir, "shutdown.request")
        .is_some_and(|id| ticket(dir, "shutdown.token").as_ref() == Some(&id) && !stopping(dir))
}

pub fn request_shutdown(dir: &Path) -> Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let id = ticket(dir, "shutdown.token").ok_or("shutdown unavailable")?;
    let tmp = dir.join("shutdown.tmp");
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)?;
    let publish = || -> Result<()> {
        file.write_all(id.as_bytes())?;
        file.sync_all()?;
        if ticket(dir, "shutdown.token").as_ref() != Some(&id) || stopping(dir) {
            return Err("session ended".into());
        }
        fs::hard_link(&tmp, dir.join("shutdown.request"))?;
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
mod tests {
    use super::*;
    use crate::{nav::MAX_SCROLL, screen::Preferences};
    fn event(n: &mut Navigation, t: u64, x: f32, y: f32, down: bool) {
        n.input_at(Pointer::button(x, y, down), Duration::from_millis(t));
    }
    #[test]
    fn reset_replaces_only_the_private_display_profile() {
        use crate::{locale::Locale, reset::View};
        let root = std::env::temp_dir().join(format!("air-reset-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let other = ["wifi.json", "history.sqlite3", "setting.ini"];
        for file in other {
            fs::write(root.join(file), b"keep").unwrap();
        }
        let mut nav = Navigation::co2();
        nav.screen.prefs.locale = Locale::It;
        nav.screen.prefs.pm25_enabled = true;
        nav.screen.prefs.percent = true;
        nav.screen.prefs.save(&root).unwrap();
        let tap = |nav: &mut Navigation, x, y| {
            nav.input(Pointer::button(x, y, true));
            nav.input(Pointer::button(x, y, false));
        };
        nav.page = Page::Menu;
        nav.scroll = 420.;
        tap(&mut nav, 490., 570.);
        assert_eq!(nav.page, Page::About);
        tap(&mut nav, 55., 55.);
        assert_eq!(nav.page, Page::Menu);
        tap(&mut nav, 190., 570.);
        assert_eq!(nav.page, Page::Reset(View::Main));
        tap(&mut nav, 525., 570.);
        assert_eq!(nav.page, Page::Reset(View::Confirm));
        assert!(!nav.commit_reset(&root).unwrap());
        assert_eq!(Preferences::load(&root, "").unwrap(), nav.screen.prefs);
        tap(&mut nav, 195., 570.);
        assert!(nav.commit_reset(&root).unwrap());
        assert_eq!(nav.page, Page::Menu);
        assert_eq!(nav.screen.prefs, Preferences::default());
        assert_eq!(
            Preferences::load(&root, "").unwrap(),
            Preferences::default()
        );
        assert!(!nav.commit_reset(&root).unwrap());
        for file in other {
            assert_eq!(fs::read(root.join(file)).unwrap(), b"keep");
        }
        fs::remove_dir_all(&root).unwrap();
    }
    #[test]
    fn failed_or_stale_reset_never_replaces_live_settings() {
        let mut nav = Navigation::co2();
        nav.screen.prefs.percent = true;
        let old = nav.screen.prefs;
        nav.reset_pending = true;
        let root = std::env::temp_dir().join(format!("air-reset-missing-{}", std::process::id()));
        assert!(!nav.commit_reset(&root).unwrap());
        nav.page = Page::Reset(crate::reset::View::Confirm);
        assert!(!nav.commit_reset(&root).unwrap());
        nav.reset_pending = true;
        assert!(nav.commit_reset(&root).is_err());
        assert!(nav.screen.save_error);
        assert_eq!(nav.screen.prefs, old);
        assert!(!nav.reset_pending);
    }
    #[test]
    fn held_once_cancel_and_confirm_do_not_activate_underlying_page() {
        let mut n = Navigation::co2();
        n.page = Page::Menu;
        n.scroll = 96.;
        n.power_key(true, Duration::ZERO);
        assert!(!n.tick_ui(Duration::from_millis(1499)));
        assert!(n.tick_ui(Duration::from_millis(1500)));
        assert_eq!(n.power, Power::Menu);
        assert!(!n.power_key(false, Duration::from_secs(2)));
        event(&mut n, 2200, 130., 310., true);
        event(&mut n, 2300, 130., 310., false);
        assert_eq!(
            (n.power, n.page, n.scroll),
            (Power::Closed, Page::Menu, 96.)
        );
        for (can, expected) in [(false, Power::Unavailable), (true, Power::Requested)] {
            n.can_shutdown = can;
            n.power = Power::Menu;
            event(&mut n, 2500, 360., 360., true);
            event(&mut n, 2600, 360., 360., false);
            assert_eq!(n.power, expected);
        }
    }
    #[test]
    fn no_stale_or_overwritten_shutdown_request() {
        let dir = std::env::temp_dir().join(format!("test-power-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let token = dir.join("shutdown.token");
        let id = "21c61aa0-77d4-4d7e-a57d-9097ba22bcfa\n";
        assert!(request_shutdown(&dir).is_err());
        fs::write(&token, "bad").unwrap();
        assert!(!supported(&dir));
        use std::os::unix::fs::PermissionsExt;
        fs::write(&token, id).unwrap();
        fs::set_permissions(&token, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(supported(&dir));
        assert!(!shutdown_pending(&dir));
        for marker in ["station.stop", "return.request", "dev.stop", "panel.stop"] {
            fs::write(dir.join(marker), []).unwrap();
            assert!(request_shutdown(&dir).is_err());
            fs::remove_file(dir.join(marker)).unwrap();
        }
        request_shutdown(&dir).unwrap();
        assert!(shutdown_pending(&dir));
        let req = dir.join("shutdown.request");
        fs::hard_link(&req, dir.join("shutdown.tmp")).unwrap();
        assert!(!shutdown_pending(&dir));
        fs::remove_file(dir.join("shutdown.tmp")).unwrap();
        fs::set_permissions(&req, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!shutdown_pending(&dir));
        fs::set_permissions(&req, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(shutdown_pending(&dir));
        assert_eq!(
            fs::read_to_string(dir.join("shutdown.request")).unwrap(),
            id
        );
        assert!(request_shutdown(&dir).is_err());
        fs::write(dir.join("shutdown.request"), id.replace('a', "c")).unwrap();
        assert!(!shutdown_pending(&dir));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn flick_coasts_and_interrupting_touch_does_not_open_row() {
        let mut n = Navigation::co2();
        n.page = Page::Menu;
        event(&mut n, 100, 150., 560., true);
        n.input_at(
            Pointer::Move(egui::pos2(150., 470.)),
            Duration::from_millis(155),
        );
        event(&mut n, 160, 150., 470., false);
        assert_eq!(n.scroll, 90.);
        assert!(n.tick_ui(Duration::from_millis(240)));
        assert!((90.0..MAX_SCROLL).contains(&n.scroll));
        let frozen = n.scroll;
        let y = 396. - frozen;
        event(&mut n, 245, 140., y, true);
        event(&mut n, 270, 140., y, false);
        n.tick_ui(Duration::from_millis(800));
        assert_eq!((n.page, n.scroll), (Page::Menu, frozen));
        assert!(!n.tick_ui(Duration::from_millis(900)));
        event(&mut n, 945, 140., y, true);
        event(&mut n, 970, 140., y, false);
        assert_eq!(n.page, Page::Screen);
    }
    #[test]
    fn drag_follows_finger_and_uses_original_animation_times() {
        let mut n = Navigation::co2();
        event(&mut n, 20, 600., 400., true);
        n.input_at(
            Pointer::Move(egui::pos2(240., 400.)),
            Duration::from_millis(60),
        );
        assert_eq!(n.motion.position(false), 0.5);
        event(&mut n, 70, 240., 400., false);
        assert_eq!(n.page, Page::Quick);
        n.tick_ui(Duration::from_millis(370));
        assert_eq!(n.motion.position(true), 1.);
        event(&mut n, 400, 355., 350., true);
        event(&mut n, 420, 355., 350., false);
        n.tick_ui(Duration::from_millis(670));
        assert!(n.motion.light(true).0 > 1.);
        assert_eq!(n.motion.light(true).1, 0.5);
        n.tick_ui(Duration::from_millis(920));
        assert_eq!(n.motion.light(true), (1., 1.));
        event(&mut n, 950, 550., 380., true);
        event(&mut n, 960, 550., 380., false);
        n.tick_ui(Duration::from_millis(1060));
        assert_eq!(n.motion.switch(379., false), 0.5);
        n.tick_ui(Duration::from_millis(1160));
        assert_eq!(n.motion.switch(379., false), 0.);
    }
    #[test]
    fn manual_clock_and_legacy_display_profile_survive_reload() {
        let dir = std::env::temp_dir().join(format!("test-profile-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("display.json"),r#"{"version":1,"automatic":true,"manual":640,"saver":1,"saver_min":5,"adapter_min":99999,"battery_min":5,"night":true,"from":1380,"to":420}"#).unwrap();
        let mut n = Navigation::co2();
        n.screen.prefs=Preferences::load(&dir,"is_show_battery_precentage=true\n[datetime]\ntimezone=Europe/Minsk\nis_automatically=0").unwrap();
        assert!(n.screen.prefs.percent);
        assert_eq!(n.screen.prefs.manual, 640);
        let raw = 1797349260;
        n.datetime.pending = Some(raw - 3850);
        n.sync_display_time(Some(raw));
        n.screen.prefs.save(&dir).unwrap();
        n.screen.prefs = Preferences::load(&dir, "").unwrap();
        n.sync_display_time(Some(raw + 1));
        assert_eq!(n.screen.unix, raw - 3849);
        n.screen.prefs.clock.automatic = true;
        n.sync_display_time(Some(raw + 2));
        assert_eq!(n.screen.unix, raw + 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
