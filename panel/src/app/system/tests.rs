use super::*;
use crate::input::geometry::point;
use crate::{app::preferences::Preferences, nav::MAX_SCROLL};
fn event(n: &mut App, t: u64, x: f32, y: f32, down: bool) {
    n.input_at(Pointer::button(x, y, down), Duration::from_millis(t));
}
#[test]
fn reset_clears_all_settings_and_reopens_setup_without_touching_history() {
    use crate::{locale::Locale, reset::View};
    let root = std::env::temp_dir().join(format!("air-reset-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let other = [
        "history.sqlite3",
        "history.sqlite3-wal",
        "history.sqlite3-shm",
        "history.sqlite3-journal",
        "setting.ini",
        "ota/public.key",
        "ota/active",
    ];
    fs::create_dir(root.join("ota")).unwrap();
    let cleared = [
        "wifi.json",
        "mqtt.json",
        "time.json",
        "weather.json",
        "web-login.v1",
        "forecast.addr",
        "ota/online",
    ];
    for name in cleared {
        fs::write(root.join(name), b"saved").unwrap();
    }
    for file in other {
        fs::write(root.join(file), b"keep").unwrap();
    }
    let mut nav = App::co2();
    nav.screen.prefs.locale = Locale::It;
    nav.screen.prefs.pm25.enabled = true;
    nav.screen.prefs.web_enabled = true;
    nav.screen.prefs.tvoc_reset_run = 8;
    nav.screen.prefs.co2_calibration_run = 9;
    nav.screen.prefs.co2_abc = Some(true);
    nav.screen.prefs.percent = true;
    nav.screen.prefs.save(&root).unwrap();
    let tap = |nav: &mut App, x, y| {
        nav.input(Pointer::button(x, y, true));
        nav.input(Pointer::button(x, y, false));
    };
    nav.navigation.page = Page::Menu;
    nav.navigation.scroll = crate::nav::MAX_SCROLL;
    tap(&mut nav, 180., 650.);
    assert_eq!(nav.navigation.page, Page::About);
    tap(&mut nav, 55., 55.);
    assert_eq!(nav.navigation.page, Page::Menu);
    tap(&mut nav, 530., 530.);
    assert_eq!(nav.navigation.page, Page::Reset(View::Main));
    tap(&mut nav, 525., 660.);
    assert_eq!(nav.navigation.page, Page::Reset(View::Confirm));
    assert!(!nav.commit_reset(&root).unwrap());
    assert_eq!(Preferences::load(&root, "").unwrap(), nav.screen.prefs);
    event(&mut nav, 500, 525., 660., true);
    event(&mut nav, 550, 525., 660., false);
    assert!(nav.commit_reset(&root).unwrap());
    assert_eq!(nav.navigation.page, Page::Language);
    for name in cleared {
        assert!(!root.join(name).exists(), "{name}");
    }
    let mut factory = Preferences::default();
    factory.setup_pending = true;
    factory.tvoc_reset_run = 8;
    factory.co2_calibration_run = 9;
    assert!(nav.editors.weather.current() == &crate::weather_provider::Config::initial());
    assert_eq!(nav.screen.prefs, factory);
    assert_eq!(Preferences::load(&root, "").unwrap(), factory);
    assert!(!nav.commit_reset(&root).unwrap());
    for file in other {
        assert_eq!(fs::read(root.join(file)).unwrap(), b"keep");
    }
    fs::remove_dir_all(&root).unwrap();
}
#[test]
fn failed_or_stale_reset_never_replaces_live_settings() {
    let mut nav = App::co2();
    nav.screen.prefs.percent = true;
    let old = nav.screen.prefs;
    nav.maintenance.reset_pending = true;
    let root = std::env::temp_dir().join(format!("air-reset-missing-{}", std::process::id()));
    assert!(!nav.commit_reset(&root).unwrap());
    nav.navigation.page = Page::Reset(crate::reset::View::Confirm);
    assert!(!nav.commit_reset(&root).unwrap());
    nav.maintenance.reset_pending = true;
    assert!(nav.commit_reset(&root).is_err());
    assert!(nav.screen.save_error);
    assert_eq!(nav.screen.prefs, old);
    assert!(!nav.maintenance.reset_pending);
}
#[test]
fn held_once_cancel_and_confirm_do_not_activate_underlying_page() {
    let mut n = App::co2();
    n.navigation.page = Page::Menu;
    n.navigation.scroll = 96.;
    n.power_key(true, Duration::ZERO);
    assert!(!n.tick_ui(Duration::from_millis(1499)));
    assert!(n.tick_ui(Duration::from_millis(1500)));
    assert_eq!(n.power, Power::Menu);
    assert!(!n.power_key(false, Duration::from_secs(2)));
    event(&mut n, 2200, 130., 310., true);
    event(&mut n, 2300, 130., 310., false);
    assert_eq!(
        (n.power, n.navigation.page, n.navigation.scroll),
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
    assert!(request_usb_restart(&dir).is_err());
    use std::os::unix::fs::PermissionsExt;
    fs::write(&token, id).unwrap();
    fs::set_permissions(&token, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(supported(&dir));
    assert!(!shutdown_pending(&dir));
    for marker in ["station.stop", "return.request", "dev.stop", "panel.stop"] {
        fs::write(dir.join(marker), []).unwrap();
        assert!(request_shutdown(&dir).is_err());
        assert!(request_usb_restart(&dir).is_err());
        fs::remove_file(dir.join(marker)).unwrap();
    }
    request_usb_restart(&dir).unwrap();
    assert!(dir.join("usb.restart").is_file());
    assert!(request_usb_restart(&dir).is_err());
    assert!(!shutdown_pending(&dir));
    assert!(usb_restart_timed_out(&dir));
    assert!(!dir.join("usb.restart").exists());
    request_shutdown(&dir).unwrap();
    assert!(request_usb_restart(&dir).is_err());
    assert!(shutdown_pending(&dir));
    assert!(!usb_restart_timed_out(&dir));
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
    fs::remove_file(token).unwrap();
    fs::remove_file(req).unwrap();
    assert!(!usb_restart_timed_out(&dir));
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn flick_coasts_and_interrupting_touch_does_not_open_row() {
    let mut n = App::co2();
    n.navigation.page = Page::Menu;
    event(&mut n, 100, 150., 560., true);
    n.input_at(Pointer::Move(point(150., 470.)), Duration::from_millis(155));
    event(&mut n, 160, 150., 470., false);
    assert_eq!(n.navigation.scroll, 90.);
    assert!(n.tick_ui(Duration::from_millis(240)));
    assert!((90.0..MAX_SCROLL).contains(&n.navigation.scroll));
    let frozen = n.navigation.scroll;
    let y = 514. - frozen;
    event(&mut n, 245, 140., y, true);
    event(&mut n, 270, 140., y, false);
    n.tick_ui(Duration::from_millis(800));
    assert_eq!(
        (n.navigation.page, n.navigation.scroll),
        (Page::Menu, frozen)
    );
    assert!(!n.tick_ui(Duration::from_millis(900)));
    event(&mut n, 945, 140., y, true);
    event(&mut n, 970, 140., y, false);
    assert_eq!(n.navigation.page, Page::Units(crate::units::View::Standard));
}
#[test]
fn drag_follows_finger_and_uses_original_animation_times() {
    let mut n = App::co2();
    event(&mut n, 20, 600., 400., true);
    n.input_at(Pointer::Move(point(240., 400.)), Duration::from_millis(60));
    assert_eq!(n.navigation.motion.position(false), 0.5);
    event(&mut n, 70, 240., 400., false);
    assert_eq!(n.navigation.page, Page::Quick);
    n.tick_ui(Duration::from_millis(370));
    assert_eq!(n.navigation.motion.position(true), 1.);
    event(&mut n, 400, 355., 350., true);
    event(&mut n, 420, 355., 350., false);
    n.tick_ui(Duration::from_millis(670));
    assert!(n.navigation.motion.light(true).0 > 1.);
    assert_eq!(n.navigation.motion.light(true).1, 0.5);
    n.tick_ui(Duration::from_millis(920));
    assert_eq!(n.navigation.motion.light(true), (1., 1.));
    event(&mut n, 950, 550., 380., true);
    event(&mut n, 960, 550., 380., false);
    n.tick_ui(Duration::from_millis(1016));
    assert!((n.navigation.motion.switch(379., false) - 0.5).abs() < 0.01);
    n.tick_ui(Duration::from_millis(1260));
    assert_eq!(n.navigation.motion.switch(379., false), 0.);
}
#[test]
fn manual_clock_and_legacy_display_profile_survive_reload() {
    let dir = std::env::temp_dir().join(format!("test-profile-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("display.json"),r#"{"version":1,"automatic":true,"manual":640,"saver":1,"saver_min":5,"adapter_min":99999,"battery_min":5,"night":true,"from":1380,"to":420}"#).unwrap();
    let mut n = App::co2();
    n.screen.prefs = Preferences::load(
        &dir,
        "is_show_battery_precentage=true\n[datetime]\ntimezone=Europe/Minsk\nis_automatically=0",
    )
    .unwrap();
    assert!(n.screen.prefs.percent);
    assert_eq!(n.screen.prefs.manual, 640);
    let raw = 1797349260;
    n.editors.datetime.pending = Some(raw - 3850);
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

#[test]
fn rejected_reset_restores_profiles_and_leaves_history_alone() {
    let dir = std::env::temp_dir().join(format!("air-reset-rollback-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for file in ["mqtt.json", "weather.json", "history.sqlite3"] {
        fs::write(dir.join(file), b"prior").unwrap();
    }
    let mut nav = App::co2();
    nav.screen.prefs.web_enabled = true;
    let before = nav.screen.prefs;
    assert!(nav.reset_settings(&dir, |_| Err("failed".into())).is_err());
    assert_eq!(nav.screen.prefs, before);
    assert!(!nav.maintenance.reset_pending);
    for file in ["mqtt.json", "weather.json", "history.sqlite3"] {
        assert_eq!(fs::read(dir.join(file)).unwrap(), b"prior");
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn only_pages_that_show_the_time_or_brightness_repaint_as_the_screen_ticks() {
    let sec = Duration::from_secs;
    let mut app = App::co2();
    app.screen.prefs.automatic = false;
    let noon = 1_797_422_400;
    let mut tick = |page, mode, at: u64, unix: i64| {
        app.navigation.page = page;
        app.screen.mode = mode;
        app.screen.activity(sec(at));
        app.sync_display_time(Some(unix));
        app.tick_screen(sec(at))
    };
    tick(Page::Sensors, Mode::Active, 0, noon);
    // Seconds alone change nothing on the readings, a new minute does.
    assert!(!tick(Page::Sensors, Mode::Active, 1, noon + 1));
    assert!(tick(Page::Sensors, Mode::Active, 60, noon + 60));
    // The menu has no clock.
    assert!(!tick(Page::Menu, Mode::Active, 120, noon + 120));
    // Leaving an active page for the saver or a blank screen always repaints.
    app.navigation.page = Page::Menu;
    app.screen.prefs.saver_min = 1;
    assert!(!app.tick_screen(sec(179)));
    assert!(app.tick_screen(sec(180)));
    assert_eq!(app.screen.mode, Mode::Saver);
    // The brightness pages follow a level that changes under them.
    app.screen.wake(sec(181));
    app.tick_screen(sec(181));
    for (page, repaints) in [(Page::Light, true), (Page::Menu, false)] {
        app.navigation.page = page;
        app.screen.prefs.manual += 10;
        assert_eq!(app.tick_screen(sec(182)), repaints, "{page:?}");
    }
}
