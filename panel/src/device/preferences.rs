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
mod tests {
    use super::*;
    use air_display::{locale::Locale, nav::Page, touch::Pointer};
    use std::{fs, path::PathBuf};

    struct Temp(PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!("profile-{tag}-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn tap(nav: &mut Navigation, x: f32, y: f32) {
        nav.input(Pointer::button(x, y, true));
        nav.input(Pointer::button(x, y, false));
    }
    fn at(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn guide_persists_all_languages_after_skip_and_after_a_confirmed_join() {
        use air_display::wifi::{Command, Event, Network, Security};
        let root = Temp::new("guide-roundtrip");
        let load = |dir: &Path| {
            let mut nav = Navigation::co2();
            nav.cjk = true;
            nav.screen.prefs = Preferences::load_station(dir, "brightness_value=343").unwrap();
            nav.resume_guide();
            nav
        };
        for (i, language) in Locale::ALL.into_iter().enumerate() {
            for join in [false, true] {
                let dir = root.0.join(format!("{i}-{join}"));
                fs::create_dir(&dir).unwrap();
                let mut nav = load(&dir);
                let mut writer = Writer::new(nav.screen.prefs, true, true);
                tap(
                    &mut nav,
                    190. + (i % 2) as f32 * 340.,
                    160. + (i / 2) as f32 * 100.,
                );
                writer.flush(&mut nav, &dir, at(1));
                let mut nav = load(&dir);
                assert_eq!(nav.page, Page::Language);
                assert_eq!(nav.screen.prefs.locale, language);
                let mut writer = Writer::new(nav.screen.prefs, true, true);
                tap(&mut nav, 630., 60.);
                assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
                if join {
                    nav.wifi_reply(Event::Networks(vec![Network {
                        ssid: "test".into(),
                        security: Security::Open,
                        ..Default::default()
                    }]));
                    tap(&mut nav, 300., 160.);
                    assert!(matches!(
                        nav.wifi.take_request(),
                        Some(Command::Connect { .. })
                    ));
                    assert!(!writer.flush(&mut nav, &dir, at(2)));
                    assert_eq!(load(&dir).page, Page::Language);
                    nav.wifi_reply(Event::Connected);
                } else {
                    tap(&mut nav, 630., 60.);
                    assert!(!nav.wifi_reply(Event::Connected));
                }
                assert_eq!(nav.page, Page::Sensors);
                assert!(writer.flush(&mut nav, &dir, at(3)));
                let resumed = load(&dir);
                assert_eq!(resumed.page, Page::Sensors);
                assert_eq!(resumed.screen.prefs.locale, language);
                assert_eq!(resumed.screen.prefs.manual, 343);
                assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
            }
        }
    }

    #[test]
    fn guide_retries_after_storage_returns_without_another_touch() {
        let root = Temp::new("guide");
        let dir = root.0.join("settings");
        fs::create_dir(&dir).unwrap();
        let mut nav = Navigation::co2();
        nav.screen.prefs = Preferences::load_station(&dir, "").unwrap();
        nav.resume_guide();
        let mut writer = Writer::new(nav.screen.prefs, true, true);
        tap(&mut nav, 500., 160.);
        assert!(writer.flush(&mut nav, &dir, at(0)));
        let away = root.0.join("away");
        fs::rename(&dir, &away).unwrap();
        tap(&mut nav, 630., 60.);
        tap(&mut nav, 630., 60.);
        assert_eq!(nav.page, Page::Sensors);
        assert!(writer.flush(&mut nav, &dir, at(1)));
        assert!(nav.screen.save_error);
        fs::rename(&away, &dir).unwrap();
        for sec in 2..6 {
            assert!(!writer.flush(&mut nav, &dir, at(sec)));
            assert!(nav.screen.save_error);
        }
        assert!(writer.flush(&mut nav, &dir, at(6)));
        assert!(!nav.screen.save_error);
        let mut restarted = Navigation::co2();
        restarted.screen.prefs = Preferences::load_station(&dir, "").unwrap();
        restarted.resume_guide();
        assert_eq!(restarted.page, Page::Sensors);
        assert_eq!(restarted.screen.prefs.locale, Locale::En);
        assert!(!writer.flush(&mut nav, &dir, at(60)));
    }

    #[test]
    fn backoff_uses_only_the_latest_released_edit_and_keeps_pm25() {
        let root = Temp::new("deferred");
        let dir = root.0.join("settings");
        let mut nav = Navigation::co2();
        nav.screen.prefs.pm25_enabled = true;
        let mut writer = Writer::new(nav.screen.prefs, true, true);
        nav.screen.prefs.pm25_enabled = false;
        assert!(writer.is_saved(&nav));
        nav.screen.prefs.locale = Locale::En;
        for (now, due) in [
            (0, 5),
            (5, 15),
            (15, 35),
            (35, 75),
            (75, 155),
            (155, 315),
            (315, 615),
            (615, 915),
        ] {
            writer.flush(&mut nav, &dir, at(now));
            assert_eq!(writer.failed.as_ref().unwrap().retry.unwrap().0, at(due));
            assert!(!writer.is_saved(&nav));
            writer.flush(&mut nav, &dir, at(due - 1));
            assert_eq!(writer.failed.as_ref().unwrap().retry.unwrap().0, at(due));
        }
        fs::create_dir(&dir).unwrap();
        nav.screen.prefs.locale = Locale::Fr;
        nav.input(Pointer::button(10., 10., true));
        assert!(!writer.flush(&mut nav, &dir, at(700)));
        assert!(!dir.join("display.json").exists());
        nav.input(Pointer::Cancel);
        assert!(writer.flush(&mut nav, &dir, at(701)));
        assert!(writer.is_saved(&nav));
        let stored = Preferences::load_station(&dir, "").unwrap();
        assert_eq!(stored.locale, Locale::Fr);
        assert!(stored.pm25_enabled);
        assert!(!writer.flush(&mut nav, &dir, at(915)));
        assert_eq!(Preferences::load_station(&dir, "").unwrap(), stored);
    }

    #[test]
    fn a_failed_explicit_reset_or_invalid_profile_is_never_replayed() {
        use air_display::reset::View;
        let root = Temp::new("reset");
        let dir = root.0.join("settings");
        let mut nav = Navigation::co2();
        nav.screen.prefs.locale = Locale::Fr;
        let mut writer = Writer::new(nav.screen.prefs, true, true);
        nav.page = Page::Reset(View::Confirm);
        nav.reset_pending = true;
        assert!(writer.commit_reset(&mut nav, &dir));
        assert!(nav.screen.save_error);
        assert!(!nav.reset_pending);
        fs::create_dir(&dir).unwrap();
        nav.power = Power::Requested;
        assert!(!writer.flush(&mut nav, &dir, at(3600)));
        assert!(!writer.is_saved(&nav));
        assert!(!dir.join("display.json").exists());
        assert_eq!(nav.screen.prefs.locale, Locale::Fr);
        nav.power = Power::Closed;
        nav.screen.prefs.percent = true;
        assert!(writer.flush(&mut nav, &dir, at(3601)));
        assert!(writer.is_saved(&nav));
        nav.reset_pending = true;
        assert!(writer.commit_reset(&mut nav, &dir));
        assert_eq!(nav.screen.prefs, Preferences::default());
        assert!(writer.is_saved(&nav));
        fs::write(dir.join("display.json"), b"{").unwrap();
        let mut locked = Writer::new(nav.screen.prefs, false, true);
        nav.screen.save_error = true;
        nav.screen.prefs.locale = Locale::En;
        assert!(!locked.flush(&mut nav, &dir, at(7200)));
        assert_eq!(fs::read(dir.join("display.json")).unwrap(), b"{");
    }

    #[test]
    fn a_normal_shutdown_request_retries_an_unsaved_edit_immediately() {
        let root = Temp::new("power");
        let dir = root.0.join("settings");
        let mut nav = Navigation::co2();
        let mut writer = Writer::new(nav.screen.prefs, true, true);
        nav.screen.prefs.locale = Locale::De;
        assert!(writer.flush(&mut nav, &dir, at(0)));
        assert!(!writer.is_saved(&nav));
        fs::create_dir(&dir).unwrap();
        nav.power = Power::Requested;
        assert!(writer.flush(&mut nav, &dir, at(1)));
        assert!(writer.is_saved(&nav));
        assert_eq!(
            Preferences::load_station(&dir, "").unwrap().locale,
            Locale::De
        );
    }

    #[test]
    fn only_a_new_start_changes_the_persisted_pm25_run() {
        let root = Temp::new("particles-run");
        let mut nav = Navigation::co2();
        nav.page = Page::Pm25;
        nav.can_pm25 = true;
        let mut writer = Writer::new(nav.screen.prefs, true, true);
        for (tick, enabled, run) in [(0, true, 1), (1, false, 1), (2, true, 2)] {
            tap(&mut nav, 600., 160.);
            assert!(writer.flush(&mut nav, &root.0, at(tick)));
            let p = Preferences::load_station(&root.0, "").unwrap();
            assert_eq!((p.pm25_enabled, p.pm25_run), (enabled, run));
        }
        nav.screen.prefs.percent = !nav.screen.prefs.percent;
        assert!(writer.flush(&mut nav, &root.0, at(3)));
        assert!(writer.pm25_ready(&mut nav, false));
        assert!(!writer.flush(&mut nav, &root.0, at(4)));
        assert!(writer.pm25_ready(&mut nav, true));
        assert_eq!(nav.screen.prefs.pm25_run, 2);
        assert!(nav.screen.prefs.pm25_enabled);
        nav.page = Page::Reset(air_display::reset::View::Confirm);
        nav.reset_pending = true;
        assert!(writer.commit_reset(&mut nav, &root.0));
        let reset = Preferences::load_station(&root.0, "").unwrap();
        assert!(!reset.pm25_enabled);
        assert_eq!(reset.pm25_run, 2);
        nav.page = Page::Pm25;
        tap(&mut nav, 600., 160.);
        assert_eq!(nav.screen.prefs.pm25_run, 3);
    }

    #[test]
    fn late_station_readiness_restores_only_the_saved_switch_without_an_extra_write() {
        let root = Temp::new("late-particles");
        for enabled in [true, false] {
            let mut nav = Navigation::co2();
            nav.screen.prefs.pm25_enabled = enabled;
            let mut writer = Writer::new(nav.screen.prefs, true, true);
            assert_eq!(writer.pm25_ready(&mut nav, false), enabled);
            assert!(!nav.screen.prefs.pm25_enabled);
            assert!(!writer.flush(&mut nav, &root.0, at(0)));
            assert!(writer.pm25_ready(&mut nav, true));
            assert_eq!(nav.screen.prefs.pm25_enabled, enabled);
            assert!(!writer.flush(&mut nav, &root.0, at(1)));
            assert!(!root.0.join("display.json").exists());
            nav.screen.prefs.pm25_enabled = !enabled;
            assert!(!writer.pm25_ready(&mut nav, true));
            assert_eq!(nav.screen.prefs.pm25_enabled, !enabled);
        }
    }
}
