//! The LCD and the web must reach the same result for the same request.
use super::*;
use crate::wifi::{Command, Keyboard, Security};

#[test]
fn both_clients_and_the_driver_accept_the_same_wifi_input() {
    let hex = "a1".repeat(32);
    let long = "x".repeat(63);
    let not_hex = "z".repeat(64);
    let name = "n".repeat(32);
    let long_name = "n".repeat(33);
    for (ssid, password, accepted) in [
        ("lab", "12345678", true),
        ("lab", "1234567", false),
        ("lab", long.as_str(), true),
        ("lab", hex.as_str(), true),
        ("lab", not_hex.as_str(), false),
        ("lab", "", false),
        (name.as_str(), "12345678", true),
        (long_name.as_str(), "12345678", false),
        ("", "12345678", false),
        ("Дача", "12345678", true),
        ("lab", "пароль12", false),
    ] {
        let mut lcd = [Keyboard::default(), Keyboard::default()];
        lcd[0].preset(ssid, 64);
        lcd[1].preset(password, 128);
        assert_eq!(lcd[0].valid(false) && lcd[1].valid(true), accepted);

        let dir = Temp::new();
        let mut nav = App::co2();
        let body = json!({"action":"connect","ssid":ssid,"password":password,
            "security":"Wpa2","hidden":true});
        let reply = apply(&mut nav, &dir.0, "/api/wifi", body);
        assert_eq!(reply.err(), (!accepted).then_some(422));
        assert_eq!(
            matches!(
                nav.connectivity.wifi.take_request(),
                Some(Command::Connect { .. })
            ),
            accepted
        );
        assert_eq!(
            crate::wifi_driver::valid_ssid(ssid) && Security::Wpa2.accepts(password),
            accepted
        );
    }
    assert!(Security::Open.accepts("") && !Security::Open.accepts("12345678"));
    assert!(!Security::Wpa3.accepts("12345678") && !Security::Wep.accepts("12345678"));
}

#[test]
fn a_time_chosen_on_either_client_gives_the_same_correction() {
    const RAW: i64 = 1_780_000_000;
    let start = || {
        let mut nav = App::co2();
        nav.sync_display_time(Some(RAW));
        nav
    };
    // 2026-05-28 12:30 in Moscow.
    let chosen = 1_779_960_600;
    let mut lcd = start();
    lcd.screen.prefs.clock.automatic = false;
    lcd.editors.datetime.pending = Some(chosen);
    lcd.sync_display_time(Some(RAW));

    let dir = Temp::new();
    let mut web = start();
    let data = apply(&mut web, &dir.0, "/api/settings", Value::Null).unwrap();
    let mut form = edit(&data, "regional");
    form["after"]["automatic"] = json!(false);
    form["after"]["zone"] = json!("Europe/Moscow");
    form["local"] = json!([2026, 5, 28, 12, 30]);
    let saved = apply(&mut web, &dir.0, "/api/regional", form).unwrap();
    assert_eq!(web.screen.prefs.correction, chosen - RAW);
    assert_eq!(web.screen.prefs.correction, lcd.screen.prefs.correction);
    assert_eq!((web.screen.unix, lcd.screen.unix), (chosen, chosen));

    // An automatic clock drops the shift on both.
    lcd.screen.prefs.clock.automatic = true;
    lcd.sync_display_time(Some(RAW));
    let mut form = edit(&saved, "regional");
    form["after"]["automatic"] = json!(true);
    apply(&mut web, &dir.0, "/api/regional", form).unwrap();
    for nav in [&lcd, &web] {
        assert_eq!((nav.screen.prefs.correction, nav.screen.unix), (0, RAW));
    }
}

#[test]
fn web_saver_options_round_trip_independently_for_each_style() {
    use crate::screen::{Preferences, EYES};
    let dir = Temp::new();
    let mut nav = App::co2();
    let mut data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    for kind in [EYES, 0, 2, 1, EYES] {
        let mut form = edit(&data, "display");
        form["after"]["saver"] = json!(kind);
        let options = &mut form["after"]["saver_options"];
        match kind {
            EYES if options["date"].is_null() => {
                options["date"] = json!(true);
                options["grid"] = json!("small");
                options["full_clock_delay"] = json!("thirty_seconds");
                options["sleep"] = json!("five");
                options["reading"] = json!(0);
                options["weather"] = json!(false);
                options["shadow"] = json!(false);
            }
            0 => options["analog"]["hidden"][2] = json!(true),
            2 => options["flip"]["hide_weather"] = json!(true),
            _ => (),
        }
        assert!(form.to_string().len() <= super::super::http::BODY);
        let saved = apply(&mut nav, &dir.0, "/api/display", form).unwrap();
        nav.screen.prefs = Preferences::load(&dir.0, "").unwrap();
        data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
        assert_eq!(saved["display"], data["display"]);
    }
    let options = &nav.screen.prefs.saver_options;
    assert!(options.date && !options.weather && !options.shadow);
    assert_eq!(options.grid.cells(), 72);
    assert_eq!(options.sleep.seconds(), Some(300));
    assert_eq!(options.full_clock_delay.seconds(), Some(30));
    assert_eq!(options.reading, Some(0));
    assert!(options.analog.hidden[2] && !options.flip.hidden[2]);
    assert!(options.flip.hide_weather && !options.analog.hide_weather);
}

#[test]
fn web_saver_rejects_stale_options_invalid_delays_and_hidden_readings() {
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.screen.prefs.hidden_cards[0] = true;
    let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    assert_eq!(data["display"]["hidden_cards"][0], true);
    for (field, value) in [
        ("reading", json!(0)),
        ("reading", json!(5)),
        ("grid", json!("invalid")),
        ("full_clock_delay", json!("invalid")),
        ("sleep", json!(600)),
        ("flip", json!({"hidden": [true]})),
    ] {
        let mut form = edit(&data, "display");
        form["after"]["saver_options"][field] = value;
        assert_eq!(apply(&mut nav, &dir.0, "/api/display", form), Err(422));
    }
    let mut form = edit(&data, "display");
    form["after"]["saver_options"]["reading"] = Value::Null;
    nav.screen.prefs.saver_options.date = true;
    assert_eq!(apply(&mut nav, &dir.0, "/api/display", form), Err(409));
    assert!(nav.screen.prefs.saver_options.date);
}

#[test]
fn web_sensor_schedule_keeps_a_visible_card_and_remembers_the_interval() {
    let dir = Temp::new();
    let mut nav = App::co2();
    nav.sensors.can_pm25 = true;
    let data = apply(&mut nav, &dir.0, "/api/settings", Value::Null).unwrap();
    let mut form = edit(&data, "sensors");
    for (field, invalid) in [
        ("hidden_cards", json!([true, true, true, true, true])),
        ("interval", json!(4)),
        ("from", json!(1440)),
        ("abc", json!(true)),
    ] {
        let mut bad = form.clone();
        bad["after"][field] = invalid;
        assert_eq!(apply(&mut nav, &dir.0, "/api/sensors", bad), Err(422));
    }
    let old = nav.navigation.selected;
    form["after"]["hidden_cards"][old] = json!(true);
    form["after"]["night"] = json!(true);
    form["after"]["pm25"] = json!(true);
    form["after"]["own_night"] = json!(true);
    form["after"]["from"] = json!(1350);
    form["after"]["interval"] = json!(2);
    let response = apply(&mut nav, &dir.0, "/api/sensors", form.clone()).unwrap();
    assert_ne!(nav.navigation.selected, old);
    assert_eq!(nav.navigation.selected, nav.screen.prefs.card);
    assert_eq!(response["sensors"]["interval"], 2);
    assert_eq!(response["sensors"]["night"], true);
    assert_eq!(apply(&mut nav, &dir.0, "/api/sensors", form), Err(409));
    let mut next = edit(&response, "sensors");
    next["after"]["night"] = json!(false);
    let saved = apply(&mut nav, &dir.0, "/api/sensors", next).unwrap();
    assert_eq!(saved["sensors"]["interval"], 2);
    assert_eq!(saved["sensors"]["night"], false);
    assert_eq!(saved["sensors"]["from"], 1350);
}

#[test]
fn calibration_only_opens_the_device_page() {
    let dir = Temp::new();
    let mut nav = App::co2();
    let request = json!({"sensor":"tvoc"});
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/calibration", request.clone()),
        Err(409)
    );
    nav.editors.offset.tvoc = Some(0);
    let prefs = nav.screen.prefs;
    apply(&mut nav, &dir.0, "/api/calibration", request.clone()).unwrap();
    assert_eq!(
        nav.navigation.page,
        crate::nav::Page::Offset(crate::offset::View::ResetTvoc)
    );
    assert!(prefs == nav.screen.prefs);
    assert_eq!(
        apply(&mut nav, &dir.0, "/api/calibration", request),
        Err(409)
    );
}
