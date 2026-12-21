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
