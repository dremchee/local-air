use super::*;
use crate::app::App;
use crate::input::touch::Pointer;
use crate::settings::row;
use std::time::Duration;

fn tap(nav: &mut App, x: f32, y: f32) {
    for down in [true, false] {
        nav.input(Pointer::button(x, y, down));
    }
}

#[test]
fn profile_names_match_the_station() {
    let names: Vec<_> = [Night::Continuous, Night::Quarterly, Night::Paused]
        .iter()
        .map(|n| serde_json::to_string(n).unwrap())
        .collect();
    assert_eq!(names, [r#""continuous""#, r#""quarterly""#, r#""paused""#]);
    let read = |s: &str| serde_json::from_str::<Night>(s).unwrap();
    assert_eq!(read(r#""paused""#), Night::Paused);
    assert_eq!(read(r#""hourly""#), Night::Continuous);
}

#[test]
fn shared_settings_keep_the_flat_v1_profile_and_legacy_defaults() {
    use air_offsets::profile::pm25::request;
    let mut prefs = Preferences::default();
    prefs.pm25.set_enabled(false);
    prefs.pm25.set_enabled(true);
    prefs.pm25.choose_interval(Night::Quarterly, 30);
    prefs.pm25.own_night = true;
    prefs.pm25.toggle_night();
    let mut value = serde_json::to_value(prefs).unwrap();
    assert!(value.get("pm25").is_none());
    assert_eq!(value["pm25_enabled"], true);
    assert_eq!(value["pm25_run"], 1);
    assert_eq!(value["pm25_night"], "paused");
    assert_eq!(value["pm25_night_last"], "quarterly");
    assert_eq!(value["pm25_night_minutes"], 30);
    assert_eq!(value["pm25_own_night"], true);
    assert_eq!(value["pm25_from"], 1380);
    assert_eq!(value["pm25_to"], 420);
    assert_eq!(
        serde_json::from_value::<Preferences>(value.clone()).unwrap(),
        prefs
    );

    // Old profiles may omit the separate window endpoints and run number.
    for field in ["pm25_from", "pm25_to", "pm25_run"] {
        value.as_object_mut().unwrap().remove(field);
    }
    let old: Preferences = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(old.pm25.window((old.from, old.to)), (1380, 420));
    let run = request(Some(&serde_json::to_vec(&value).unwrap())).unwrap();
    assert_eq!(run.run, old.pm25.run);
    assert!(!run.active(Some(0)));
    assert!(run.active(None));
    value.as_object_mut().unwrap().remove("pm25_enabled");
    assert!(
        !serde_json::from_value::<Preferences>(value.clone())
            .unwrap()
            .pm25
            .enabled
    );
    assert!(request(Some(&serde_json::to_vec(&value).unwrap())).is_none());
}

#[test]
fn the_switch_pauses_and_restores_the_chosen_interval() {
    let mut nav = App::default();
    nav.navigation.page = Page::Pm25;
    let p = |nav: &App| nav.screen.prefs;
    assert!(p(&nav).pm25.measuring_at_night());
    nav.screen.prefs.pm25.own_night = true;
    nav.screen.prefs.pm25.from = 90;
    // The interval row opens its own page.
    tap(&mut nav, 360., row(2).center().y);
    assert_eq!(nav.navigation.page, Page::Pm25Interval);
    tap(&mut nav, 360., row(2).center().y);
    assert_eq!(p(&nav).pm25.night, Night::Quarterly);
    assert_eq!(p(&nav).pm25.night_minutes, 30);
    assert!(chosen(&p(&nav), 2) && !chosen(&p(&nav), 1));
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Pm25);
    tap(&mut nav, 600., row(1).center().y);
    assert_eq!(p(&nav).pm25.night, Night::Paused);
    let lines = list(Page::Pm25, &p(&nav), true).unwrap();
    assert_eq!(lines.items.len(), 3);
    assert_eq!(lines.items[2].action, None);
    for index in [2, 3] {
        tap(&mut nav, 360., row(index).center().y);
        assert_eq!(nav.navigation.page, Page::Pm25);
    }
    tap(&mut nav, 600., row(1).center().y);
    assert_eq!(p(&nav).pm25.night, Night::Quarterly);
    assert_eq!(p(&nav).pm25.night_minutes, 30);
    assert_eq!(p(&nav).pm25.window((p(&nav).from, p(&nav).to)), (90, 420));
    tap(&mut nav, 360., row(3).center().y);
    assert_eq!(nav.navigation.page, Page::Pm25Window);
    assert_eq!(name(Night::Quarterly, 30, Locale::Ru), "Раз в 30 минут");
    assert_eq!(name(Night::Quarterly, 7, Locale::En), "Every 15 minutes");
}

#[test]
fn a_disabled_sensor_hides_the_night_settings() {
    let mut prefs = Preferences::default();
    prefs.pm25.choose_interval(Night::Quarterly, 30);
    prefs.pm25.set_enabled(false);
    let lines = list(Page::Pm25, &prefs, true).unwrap();
    assert_eq!(lines.items.len(), 2);
    assert_eq!(lines.items[0].action, Some(Action::Sensor));
    // The saved choice returns with the sensor.
    prefs.pm25.set_enabled(true);
    assert_eq!(list(Page::Pm25, &prefs, true).unwrap().items.len(), 5);
    assert!(chosen(&prefs, 2));
}

#[test]
fn own_window_uses_the_night_time_picker() {
    let mut nav = App::default();
    nav.navigation.page = Page::Pm25Window;
    let p = |nav: &App| nav.screen.prefs;
    assert_eq!(p(&nav).pm25.window((p(&nav).from, p(&nav).to)), (1380, 420));
    // The time rows are hidden while the screen's window is used.
    tap(&mut nav, 360., row(2).center().y);
    assert_eq!(nav.navigation.page, Page::Pm25Window);
    tap(&mut nav, 600., row(0).center().y);
    assert!(p(&nav).pm25.own_night);
    tap(&mut nav, 360., row(2).center().y);
    assert_eq!(nav.navigation.page, Page::Pm25Time(false));
    // Back leaves the value unchanged.
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Pm25Window);
    tap(&mut nav, 360., row(1).center().y);
    assert_eq!(nav.navigation.page, Page::Pm25Time(true));
    nav.editors.datetime.begin_night(90);
    tap(&mut nav, 660., 60.);
    assert_eq!(nav.navigation.page, Page::Pm25Window);
    assert_eq!((p(&nav).pm25.from, p(&nav).pm25.to), (90, 420));
    assert_eq!((p(&nav).from, p(&nav).to), (1380, 420), "screen untouched");
    assert_eq!(p(&nav).pm25.window((p(&nav).from, p(&nav).to)), (90, 420));
    tap(&mut nav, 600., row(0).center().y);
    assert_eq!(p(&nav).pm25.window((p(&nav).from, p(&nav).to)), (1380, 420));
    // The screen's window opens from here and Back returns here.
    tap(&mut nav, 360., row(1).center().y);
    assert_eq!(nav.navigation.page, Page::Night);
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Pm25Window);
}

#[test]
fn a_profile_paused_before_the_switch_resumes_continuously() {
    let mut prefs = Preferences::default();
    prefs.pm25.night = Night::Paused;
    assert_eq!(prefs.pm25.interval(), Night::Continuous);
    prefs.pm25.toggle_night();
    assert_eq!(prefs.pm25.night, Night::Continuous);
    assert!(chosen(&prefs, 0));
}

#[test]
fn pm25_switches_animate_in_both_directions() {
    for (page, index) in [(Page::Pm25, 0), (Page::Pm25, 1), (Page::Pm25Window, 0)] {
        let mut nav = App::default();
        nav.navigation.page = page;
        nav.sensors.can_pm25 = true;
        let y = row(index).center().y;
        for (sec, on) in [(1, false), (2, true)] {
            let at = Duration::from_secs(sec);
            nav.input_at(Pointer::button(600., y, true), at);
            assert!(nav.input_at(Pointer::button(600., y, false), at));
            let motion = &mut nav.navigation.motion;
            assert_eq!(motion.switch(y, on), f32::from(!on));
            motion.now = at + Duration::from_millis(56);
            assert!((motion.switch(y, on) - 0.5).abs() < 0.01);
            assert!(motion.rows().moving(motion.now));
            motion.now = at + Duration::from_secs(1);
            assert!(!motion.rows().moving(motion.now));
            assert_eq!(motion.switch(y, on), f32::from(on));
        }
    }
}
