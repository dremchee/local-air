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
fn tap(nav: &mut App, x: f32, y: f32) {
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
        let mut nav = App::co2();
        nav.editors.cjk = true;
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
            assert_eq!(nav.navigation.page, Page::Language);
            assert_eq!(nav.screen.prefs.locale, language);
            let mut writer = Writer::new(nav.screen.prefs, true, true);
            tap(&mut nav, 360., 660.);
            assert!(matches!(
                nav.connectivity.wifi.take_request(),
                Some(Command::Scan)
            ));
            if join {
                nav.wifi_reply(Event::Networks(vec![Network {
                    ssid: "test".into(),
                    security: Security::Open,
                    ..Default::default()
                }]));
                tap(&mut nav, 300., 160.);
                assert!(matches!(
                    nav.connectivity.wifi.take_request(),
                    Some(Command::Connect { .. })
                ));
                assert!(!writer.flush(&mut nav, &dir, at(2)));
                assert_eq!(load(&dir).navigation.page, Page::Language);
                nav.wifi_reply(Event::Connected);
            } else {
                tap(&mut nav, 360., 660.);
                assert!(!nav.wifi_reply(Event::Connected));
            }
            assert_eq!(
                nav.navigation.page,
                Page::Location(air_display::location::View::Main)
            );
            tap(&mut nav, 360., 660.);
            assert_eq!(nav.navigation.page, Page::Sensors);
            assert!(writer.flush(&mut nav, &dir, at(3)));
            let resumed = load(&dir);
            assert_eq!(resumed.navigation.page, Page::Sensors);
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
    let mut nav = App::co2();
    nav.screen.prefs = Preferences::load_station(&dir, "").unwrap();
    nav.resume_guide();
    let mut writer = Writer::new(nav.screen.prefs, true, true);
    tap(&mut nav, 180., 160.);
    assert!(writer.flush(&mut nav, &dir, at(0)));
    let away = root.0.join("away");
    fs::rename(&dir, &away).unwrap();
    tap(&mut nav, 360., 660.);
    tap(&mut nav, 360., 660.);
    assert_eq!(
        nav.navigation.page,
        Page::Location(air_display::location::View::Main)
    );
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Sensors);
    assert!(writer.flush(&mut nav, &dir, at(1)));
    assert!(nav.screen.save_error);
    fs::rename(&away, &dir).unwrap();
    for sec in 2..6 {
        assert!(!writer.flush(&mut nav, &dir, at(sec)));
        assert!(nav.screen.save_error);
    }
    assert!(writer.flush(&mut nav, &dir, at(6)));
    assert!(!nav.screen.save_error);
    let mut restarted = App::co2();
    restarted.screen.prefs = Preferences::load_station(&dir, "").unwrap();
    restarted.resume_guide();
    assert_eq!(restarted.navigation.page, Page::Sensors);
    assert_eq!(restarted.screen.prefs.locale, Locale::Ru);
    assert!(!writer.flush(&mut nav, &dir, at(60)));
}

#[test]
fn backoff_uses_only_the_latest_released_edit_and_keeps_pm25() {
    let root = Temp::new("deferred");
    let dir = root.0.join("settings");
    let mut nav = App::co2();
    nav.screen.prefs.pm25.enabled = true;
    let mut writer = Writer::new(nav.screen.prefs, true, true);
    nav.screen.prefs.pm25.enabled = false;
    assert!(writer.is_saved(&nav));
    nav.screen.prefs.locale = Locale::Ru;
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
    assert!(stored.pm25.enabled);
    assert!(!writer.flush(&mut nav, &dir, at(915)));
    assert_eq!(Preferences::load_station(&dir, "").unwrap(), stored);
}

#[test]
fn a_failed_explicit_reset_or_invalid_profile_is_never_replayed() {
    use air_display::reset::View;
    let root = Temp::new("reset");
    let dir = root.0.join("settings");
    let mut nav = App::co2();
    nav.screen.prefs.locale = Locale::Fr;
    // The owner had switched PM2.5 off: the reset turns it back on.
    nav.screen.prefs.pm25.enabled = false;
    let mut writer = Writer::new(nav.screen.prefs, true, true);
    nav.navigation.page = Page::Reset(View::Confirm);
    nav.maintenance.reset_pending = true;
    assert!(writer.commit_reset(&mut nav, &dir));
    assert!(nav.screen.save_error);
    assert!(!nav.maintenance.reset_pending);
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
    nav.maintenance.reset_pending = true;
    assert!(writer.commit_reset(&mut nav, &dir));
    // Without a ready worker the switch stays grey, but the stored opt-in is on.
    let stored = Preferences::load_station(&dir, "").unwrap();
    assert_eq!((stored.pm25.enabled, stored.pm25.run), (true, 1));
    let mut grey = stored;
    assert_eq!(nav.navigation.page, Page::Language);
    grey.pm25.enabled = false;
    assert_eq!(nav.screen.prefs, grey);
    assert!(writer.is_saved(&nav));
    fs::write(dir.join("display.json"), b"{").unwrap();
    let mut locked = Writer::new(nav.screen.prefs, false, true);
    nav.screen.save_error = true;
    nav.screen.prefs.locale = Locale::Ru;
    assert!(!locked.flush(&mut nav, &dir, at(7200)));
    assert_eq!(fs::read(dir.join("display.json")).unwrap(), b"{");
}

#[test]
fn a_normal_shutdown_request_retries_an_unsaved_edit_immediately() {
    let root = Temp::new("power");
    let dir = root.0.join("settings");
    let mut nav = App::co2();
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
fn power_off_does_not_depend_on_saving_the_settings() {
    let root = Temp::new("power-unsaved");
    for writable in [false, true] {
        // The folder is missing, so an attempt to save fails.
        let dir = root.0.join("missing");
        let mut nav = App::co2();
        let mut writer = Writer::new(nav.screen.prefs, writable, true);
        nav.screen.prefs.locale = Locale::De;
        assert!(!writer.shutdown(&mut nav, || panic!("nothing requested")));
        nav.power = Power::Requested;
        writer.flush(&mut nav, &dir, at(1));
        assert!(!writer.is_saved(&nav));
        assert!(writer.shutdown(&mut nav, || true));
        assert_eq!(nav.power, Power::Waiting);
        // The request itself can still fail, for example after the session.
        nav.power = Power::Requested;
        assert!(writer.shutdown(&mut nav, || false));
        assert_eq!(nav.power, Power::Failed);
    }
}

#[test]
fn only_a_new_start_changes_the_persisted_pm25_run() {
    let root = Temp::new("particles-run");
    let mut nav = App::co2();
    nav.navigation.page = Page::Pm25;
    nav.sensors.can_pm25 = true;
    nav.screen.prefs.pm25.enabled = false;
    let mut writer = Writer::new(nav.screen.prefs, true, true);
    for (tick, enabled, run) in [(0, true, 1), (1, false, 1), (2, true, 2)] {
        tap(&mut nav, 600., 160.);
        assert!(writer.flush(&mut nav, &root.0, at(tick)));
        let p = Preferences::load_station(&root.0, "").unwrap();
        assert_eq!((p.pm25.enabled, p.pm25.run), (enabled, run));
    }
    nav.screen.prefs.percent = !nav.screen.prefs.percent;
    assert!(writer.flush(&mut nav, &root.0, at(3)));
    assert!(writer.pm25_ready(&mut nav, false));
    assert!(!writer.flush(&mut nav, &root.0, at(4)));
    assert!(writer.pm25_ready(&mut nav, true));
    assert_eq!(nav.screen.prefs.pm25.run, 2);
    assert!(nav.screen.prefs.pm25.enabled);
    nav.navigation.page = Page::Reset(air_display::reset::View::Confirm);
    nav.maintenance.reset_pending = true;
    assert!(writer.commit_reset(&mut nav, &root.0));
    // A running sensor keeps its run across a reset to factory state.
    let reset = Preferences::load_station(&root.0, "").unwrap();
    assert_eq!((reset.pm25.enabled, reset.pm25.run), (true, 2));
    assert!(nav.screen.prefs.pm25.enabled);
    nav.navigation.page = Page::Pm25;
    tap(&mut nav, 600., 160.);
    assert_eq!(nav.screen.prefs.pm25.run, 2);
    tap(&mut nav, 600., 160.);
    assert_eq!(nav.screen.prefs.pm25.run, 3);
    // An idle sensor gets a new run when the reset turns it on.
    nav.screen.prefs.pm25.enabled = false;
    nav.navigation.page = Page::Reset(air_display::reset::View::Confirm);
    nav.maintenance.reset_pending = true;
    assert!(writer.commit_reset(&mut nav, &root.0));
    let reset = Preferences::load_station(&root.0, "").unwrap();
    assert_eq!((reset.pm25.enabled, reset.pm25.run), (true, 4));
}

#[test]
fn late_station_readiness_restores_only_the_saved_switch_without_an_extra_write() {
    let root = Temp::new("late-particles");
    for enabled in [true, false] {
        let mut nav = App::co2();
        nav.screen.prefs.pm25.enabled = enabled;
        let mut writer = Writer::new(nav.screen.prefs, true, true);
        assert_eq!(writer.pm25_ready(&mut nav, false), enabled);
        assert!(!nav.screen.prefs.pm25.enabled);
        assert!(!writer.flush(&mut nav, &root.0, at(0)));
        assert!(writer.pm25_ready(&mut nav, true));
        assert_eq!(nav.screen.prefs.pm25.enabled, enabled);
        assert!(!writer.flush(&mut nav, &root.0, at(1)));
        assert!(!root.0.join("display.json").exists());
        nav.screen.prefs.pm25.enabled = !enabled;
        assert!(!writer.pm25_ready(&mut nav, true));
        assert_eq!(nav.screen.prefs.pm25.enabled, !enabled);
    }
}

#[test]
fn reset_while_worker_is_unavailable_only_restarts_an_opted_out_sensor_once() {
    let root = Temp::new("reset-particles");
    for enabled in [true, false] {
        let mut nav = App::co2();
        nav.screen.prefs.pm25.enabled = enabled;
        nav.screen.prefs.pm25.run = 17;
        let mut writer = Writer::new(nav.screen.prefs, true, true);
        writer.pm25_ready(&mut nav, false);
        for _ in 0..2 {
            nav.navigation.page = Page::Reset(air_display::reset::View::Confirm);
            nav.maintenance.reset_pending = true;
            assert!(writer.commit_reset(&mut nav, &root.0));
            let stored = Preferences::load_station(&root.0, "").unwrap();
            assert!(stored.pm25.enabled);
            assert_eq!(stored.pm25.run, if enabled { 17 } else { 18 });
            assert!(!nav.screen.prefs.pm25.enabled);
        }
        assert!(writer.pm25_ready(&mut nav, true));
        assert!(nav.screen.prefs.pm25.enabled);
        assert!(writer.is_saved(&nav));
    }
}
