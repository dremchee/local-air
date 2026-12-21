use crate::{
    app::preferences::Preferences,
    app::App,
    locale::Locale,
    nav::Page,
    touch::Pointer,
    wifi::{Command, Event, Failure, Network, Security, View},
};
use std::{fs, path::Path};

fn station(dir: &Path) -> App {
    let mut nav = App::co2();
    nav.screen.prefs =
        Preferences::load_station(dir, "auto_brightness=false\nbrightness_value=343").unwrap();
    nav.resume_guide();
    nav
}

fn tap(nav: &mut App, x: f32, y: f32) {
    nav.input(Pointer::button(x, y, true));
    nav.input(Pointer::button(x, y, false));
}

#[test]
fn offline_setup_can_resume_skip_and_restart_without_network() {
    let dir = std::env::temp_dir().join(format!("guide-skip-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut nav = station(&dir);
    assert_eq!(nav.navigation.page, Page::Language);
    assert_eq!(nav.screen.prefs.locale, Locale::En);
    assert!(nav.connectivity.wifi.take_request().is_none());
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Language);
    tap(&mut nav, 180., 160.);
    assert_eq!(nav.screen.prefs.locale, Locale::Ru);
    nav.screen.prefs.save(&dir).unwrap();
    let mut nav = station(&dir);
    assert_eq!(nav.navigation.page, Page::Language);
    assert_eq!(nav.screen.prefs.locale, Locale::Ru);
    tap(&mut nav, 630., 60.);
    assert_eq!(nav.navigation.page, Page::Language);
    assert!(nav.connectivity.wifi.take_request().is_none());
    tap(&mut nav, 360., 660.);
    assert!(matches!(
        nav.connectivity.wifi.take_request(),
        Some(Command::Scan)
    ));
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Language);
    tap(&mut nav, 360., 660.);
    // Drain the cancelled scan, including any late connection report.
    nav.wifi_reply(Event::Connected);
    assert_eq!(nav.navigation.page, Page::Wifi(View::List));
    assert!(matches!(
        nav.connectivity.wifi.take_request(),
        Some(Command::Scan)
    ));
    nav.wifi_reply(Event::Error(Failure::Unavailable));
    assert_eq!(nav.navigation.page, Page::Wifi(View::List));
    tap(&mut nav, 360., 660.);
    assert_eq!(
        nav.navigation.page,
        Page::Location(crate::location::View::Main)
    );
    assert!(nav.screen.prefs.setup_pending);
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Sensors);
    assert!(nav.connectivity.wifi.take_request().is_none());
    nav.screen.prefs.save(&dir).unwrap();
    let nav = station(&dir);
    assert_eq!(nav.navigation.page, Page::Sensors);
    assert_eq!(nav.screen.prefs.locale, Locale::Ru);
    assert_eq!(nav.screen.prefs.manual, 343);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn offline_guide_survives_reused_pid_after_power_loss() {
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("guide-interrupted-{pid}"));
    fs::create_dir(&dir).unwrap();
    let old = dir.join(format!(".display.{pid}.tmp"));
    let partial = dir.join(format!("display.tmp-{pid}-0"));
    let link = dir.join(format!("display.tmp-{pid}-1"));
    fs::write(&old, b"old partial").unwrap();
    fs::write(&partial, b"partial").unwrap();
    std::os::unix::fs::symlink(&old, &link).unwrap();
    let mut nav = station(&dir);
    tap(&mut nav, 500., 160.);
    nav.screen.prefs.save(&dir).unwrap();
    let mut resumed = station(&dir);
    assert_eq!(resumed.screen.prefs.locale, Locale::En);
    assert_eq!(resumed.navigation.page, Page::Language);
    tap(&mut resumed, 360., 660.);
    tap(&mut resumed, 360., 660.);
    assert_eq!(
        resumed.navigation.page,
        Page::Location(crate::location::View::Main)
    );
    tap(&mut resumed, 360., 660.);
    resumed.screen.prefs.save(&dir).unwrap();
    let done = station(&dir);
    assert_eq!(done.navigation.page, Page::Sensors);
    assert_eq!(done.screen.prefs.locale, Locale::En);
    assert_eq!(fs::read(&old).unwrap(), b"old partial");
    // The abandoned partial file is removed. A symlink is never followed.
    assert!(!partial.exists());
    assert!(link.is_symlink());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn offline_retry_cannot_select_a_hidden_network_or_swallow_skip() {
    let mut nav = App::co2();
    nav.begin_guide();
    tap(&mut nav, 360., 660.);
    nav.connectivity.wifi.take_request();
    for secs in [1, 4, 10] {
        nav.wifi_reply(Event::Error(Failure::Unavailable));
        nav.tick_ui(std::time::Duration::from_secs(secs));
        assert!(matches!(
            nav.connectivity.wifi.take_request(),
            Some(Command::Scan)
        ));
    }
    nav.wifi_reply(Event::Error(Failure::Unavailable));
    tap(&mut nav, 200., 160.);
    assert_eq!(nav.navigation.page, Page::Wifi(View::List));
    tap(&mut nav, 360., 460.);
    assert!(nav.connectivity.wifi.take_request().is_none());
    tap(&mut nav, 360., 560.);
    assert!(matches!(
        nav.connectivity.wifi.take_request(),
        Some(Command::Scan)
    ));
    nav.input(Pointer::button(510., 660., true));
    nav.wifi_reply(Event::Networks(vec![]));
    nav.input(Pointer::button(510., 660., false));
    assert_eq!(
        nav.navigation.page,
        Page::Location(crate::location::View::Main)
    );
}

#[test]
fn existing_or_invalid_profile_never_triggers_fresh_setup() {
    let dir = std::env::temp_dir().join(format!("guide-old-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut profile = serde_json::to_value(Preferences::default()).unwrap();
    profile.as_object_mut().unwrap().remove("setup_pending");
    let file = dir.join("display.json");
    Preferences::default().save(&dir).unwrap();
    fs::write(&file, profile.to_string()).unwrap();
    let mut nav = station(&dir);
    assert_eq!(nav.navigation.page, Page::Sensors);
    nav.navigation.page = Page::Language;
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Language);
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Menu);
    profile["version"] = serde_json::json!(2);
    for bad in [profile.to_string(), "{".to_owned()] {
        fs::write(&file, &bad).unwrap();
        assert!(Preferences::load_station(&dir, "").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), bad);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn skip_during_scan_and_confirmed_join_both_advance_to_location() {
    let mut nav = App::co2();
    nav.begin_guide();
    tap(&mut nav, 360., 660.);
    assert!(matches!(
        nav.connectivity.wifi.take_request(),
        Some(Command::Scan)
    ));
    tap(&mut nav, 360., 660.);
    assert_eq!(
        nav.navigation.page,
        Page::Location(crate::location::View::Main)
    );
    assert!(!nav.wifi_reply(Event::Networks(vec![])));
    assert_eq!(
        nav.navigation.page,
        Page::Location(crate::location::View::Main)
    );

    nav.begin_guide();
    tap(&mut nav, 360., 660.);
    nav.connectivity.wifi.take_request();
    nav.wifi_reply(Event::Networks(vec![Network {
        ssid: "local".into(),
        security: Security::Open,
        ..Default::default()
    }]));
    tap(&mut nav, 300., 160.);
    assert!(matches!(
        nav.connectivity.wifi.take_request(),
        Some(Command::Connect { .. })
    ));
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Wifi(View::List));
    nav.wifi_reply(Event::Error(Failure::Timeout));
    assert_eq!(nav.navigation.page, Page::Wifi(View::Error));
    tap(&mut nav, 550., 660.);
    assert!(matches!(
        nav.connectivity.wifi.take_request(),
        Some(Command::Connect { .. })
    ));
    nav.wifi_reply(Event::Connected);
    assert_eq!(
        nav.navigation.page,
        Page::Location(crate::location::View::Main)
    );
    assert!(nav.screen.prefs.setup_pending);
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.page, Page::Sensors);
    assert!(!nav.screen.prefs.setup_pending);
    assert!(nav.connectivity.wifi.take_request().is_none());
}

#[test]
fn saved_city_and_independent_clock_survive_back_completion_and_restart() {
    use crate::{datetime::ZONES, location::Selection};
    let dir = std::env::temp_dir().join(format!("guide-saved-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut nav = station(&dir);
    let city = Selection::named("Europe/Moscow", 500096, "Ryazan")
        .unwrap()
        .with_coordinates(54.62, 39.74)
        .unwrap();
    nav.screen.prefs.location = city;
    nav.screen
        .prefs
        .clock
        .select(ZONES.iter().position(|z| z.0 == "Europe/London").unwrap());
    let clock = nav.screen.prefs.clock;
    nav.screen.prefs.save(&dir).unwrap();
    let mut nav = station(&dir);
    let stock = "[location]\nis_auto=false\ncity_name_us=Moscow\ntimezone=Europe/Moscow";
    nav.prefill_guide_city(stock);
    for back in [true, false] {
        tap(&mut nav, 360., 660.);
        assert!(matches!(
            nav.connectivity.wifi.take_request(),
            Some(Command::Scan)
        ));
        nav.wifi_reply(Event::Networks(vec![Network {
            ssid: "Home".into(),
            saved: true,
            connected: true,
            ..Default::default()
        }]));
        tap(&mut nav, 360., 660.);
        assert_eq!(
            nav.navigation.page,
            Page::Location(crate::location::View::Main)
        );
        assert_eq!(nav.screen.prefs.location, city);
        assert_eq!(nav.screen.prefs.clock, clock);
        assert!(nav.connectivity.wifi.take_request().is_none());
        if back {
            tap(&mut nav, 60., 60.);
            assert_eq!(nav.navigation.page, Page::Wifi(View::List));
            tap(&mut nav, 60., 60.);
            assert_eq!(nav.navigation.page, Page::Language);
        }
    }
    tap(&mut nav, 360., 660.);
    nav.screen.prefs.save(&dir).unwrap();
    let mut restarted = station(&dir);
    restarted.prefill_guide_city(stock);
    assert_eq!(restarted.navigation.page, Page::Sensors);
    assert_eq!(restarted.screen.prefs.location, city);
    assert_eq!(restarted.screen.prefs.clock, clock);
    fs::remove_dir_all(dir).unwrap();
}
