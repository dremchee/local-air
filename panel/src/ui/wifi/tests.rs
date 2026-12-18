use super::*;

fn network() -> Network {
    Network {
        ssid: "test".into(),
        signal: 3,
        ..Network::default()
    }
}

fn list(items: Vec<Network>) -> Navigation {
    let mut nav = Navigation::co2();
    nav.open_wifi();
    assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
    assert!(nav.wifi_reply(Event::Networks(items)));
    nav
}

fn point(nav: &mut Navigation, event: Pointer, millis: u64) {
    let Page::Wifi(v) = nav.page else { panic!() };
    nav.wifi_input(v, event, Duration::from_millis(millis));
}
fn tap(nav: &mut Navigation, x: f32, y: f32) {
    let p = pos2(x, y);
    point(nav, Pointer::Down(p), 1);
    point(nav, Pointer::Up(p), 2);
}

fn press(nav: &mut Navigation, want: KeyboardKey) {
    let mut pos = None;
    nav.wifi.keyboard.layout(|k, r| {
        if k == want {
            pos = Some(r.center())
        }
    });
    let p = pos.unwrap();
    tap(nav, p.x, p.y)
}

#[test]
fn a_scan_reply_cancels_the_swipe_that_started_on_the_old_list() {
    let mut nav = Navigation::co2();
    nav.open_wifi();
    nav.input(Pointer::Down(pos2(100., 330.)));
    assert!(nav.wifi_reply(Event::Networks(vec![network()])));
    assert!(!nav.touching());
    nav.input(Pointer::Up(pos2(450., 330.)));
    assert_eq!(nav.page, Page::Wifi(View::List));
}

#[test]
fn scan_only_list_cannot_open_an_editor_or_forget_the_current_network() {
    let mut nav = Navigation::co2();
    nav.wifi.read_only = true;
    nav.open_wifi();
    assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
    assert!(nav.wifi_reply(Event::Networks(vec![
        network(),
        Network {
            ssid: "current".into(),
            connected: true,
            saved: true,
            ..network()
        },
    ])));

    assert_eq!(nav.wifi.rows(), 2);
    tap(&mut nav, 240., 160.);
    tap(&mut nav, 240., 360.);
    assert_eq!(nav.page, Page::Wifi(View::List));
    tap(&mut nav, 240., 260.);
    assert_eq!(nav.page, Page::Wifi(View::Details));
    tap(&mut nav, 195., 660.);
    assert_eq!(nav.page, Page::Wifi(View::Details));
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.page, Page::Wifi(View::List));
    assert!(nav.wifi.take_request().is_none());
    nav.close_wifi();
    assert!(nav.wifi.read_only);
}

#[test]
fn errors_and_buttons_follow_language_without_changing_the_network() {
    let mut n = list(vec![Network {
        ssid: "Отмена".into(),
        ..network()
    }]);
    tap(&mut n, 240., 160.);
    let e = &mut n.wifi;
    for failure in [
        Failure::Password,
        Failure::Timeout,
        Failure::Unavailable,
        Failure::Unsupported,
        Failure::Forget,
        Failure::Connection,
    ] {
        e.failure = Some(failure);
        for locale in Locale::ALL.into_iter().skip(1) {
            assert_ne!(
                e.message(View::Error, locale),
                e.message(View::Error, Locale::Ru)
            );
            assert_ne!(
                e.buttons(View::Error, locale),
                e.buttons(View::Error, Locale::Ru)
            );
        }
    }
    assert_eq!(e.message(View::Error, Locale::En), "Could not connect");
    assert_eq!(
        e.buttons(View::Confirm, Locale::ZhHant),
        ("取消", Some("忘記"))
    );
    assert_eq!(e.selected.ssid, "Отмена");
}

#[test]
fn passwords_are_masked_and_consumed_only_on_valid_submit() {
    let mut nav = list(vec![network()]);
    tap(&mut nav, 240., 160.);
    assert_eq!(nav.page, Page::Wifi(View::Password));
    for _ in 0..7 {
        press(&mut nav, KeyboardKey::Char('x'))
    }
    press(&mut nav, KeyboardKey::Submit);
    assert!(nav.wifi.take_request().is_none());
    assert!(!nav.wifi.keyboard.reveal);
    tap(&mut nav, 615., 170.);
    assert!(nav.wifi.keyboard.reveal);
    point(&mut nav, Pointer::Cancel, 10);
    assert!(!nav.wifi.keyboard.reveal);
    press(&mut nav, KeyboardKey::Char('9'));
    press(&mut nav, KeyboardKey::Submit);
    assert!(
        matches!(nav.wifi.take_request(),Some(Command::Connect{password,hidden:false,security:Security::Wpa2,..}) if password.len()==8)
    );
    assert!(nav.wifi.keyboard.text().is_empty());
    assert!(nav.wifi_reply(Event::Error(Failure::Password)));
    assert_eq!(nav.page, Page::Wifi(View::Error));
    tap(&mut nav, 535., 660.);
    assert_eq!(nav.page, Page::Wifi(View::Password));
    assert!(nav.wifi.keyboard.text().is_empty());
    press(&mut nav, KeyboardKey::Char('z'));
    nav.close_wifi();
    assert!(nav.wifi.keyboard.text().is_empty());
    assert_eq!(nav.page, Page::Quick);
}

#[test]
fn french_shift_and_delete_accept_taps_inside_the_former_gaps() {
    let mut nav = list(vec![]);
    nav.screen.prefs.locale = Locale::Fr;
    tap(&mut nav, 300., 160.);
    tap(&mut nav, 130., 578.);
    assert!(nav.wifi.keyboard.upper);
    tap(&mut nav, 185., 578.);
    assert_eq!(nav.wifi.keyboard.text(), "W");
    tap(&mut nav, 590., 578.);
    assert!(nav.wifi.keyboard.text().is_empty());
    tap(&mut nav, 150., 578.);
    assert!(nav.wifi.keyboard.upper);
    assert!(nav.wifi.keyboard.text().is_empty());
}

#[test]
fn localized_ssid_keeps_text_and_password_remains_ascii() {
    let mut nav = list(vec![]);
    tap(&mut nav, 300., 160.);
    for key in [
        KeyboardKey::Char('ё'),
        KeyboardKey::Shift,
        KeyboardKey::Char('Я'),
        KeyboardKey::Symbols,
        KeyboardKey::Language,
        KeyboardKey::Char('a'),
    ] {
        press(&mut nav, key);
    }
    assert_eq!(nav.wifi.keyboard.text(), "ёЯa");
    assert_eq!(nav.screen.prefs.locale, Locale::Ru);
    press(&mut nav, KeyboardKey::Language);
    press(&mut nav, KeyboardKey::Char('й'));
    press(&mut nav, KeyboardKey::Submit);
    assert_eq!(nav.wifi.selected.ssid, "ёЯaй");
    tap(&mut nav, 310., 560.);
    tap(&mut nav, 630., 60.);
    assert_eq!(nav.page, Page::Wifi(View::Password));
    assert_eq!(nav.wifi.keyboard.language, Layout::En);
    nav.wifi
        .keyboard
        .layout(|key, _| assert!(key != KeyboardKey::Language));
}

#[test]
fn utf8_boundaries_and_accent_page_do_not_split_letters() {
    let mut k = Keyboard::default();
    k.configure(Locale::Fr, false);
    k.preset("aéœz", 4);
    assert_eq!(k.text(), "aé");
    k.press(KeyboardKey::Delete, 4);
    assert_eq!(k.text(), "a");
    k.press(KeyboardKey::Symbols, 4);
    k.press(KeyboardKey::Accent, 4);
    assert!(k.accents && !k.symbols);
    k.press(KeyboardKey::Char('œ'), 4);
    k.press(KeyboardKey::Char('é'), 4);
    assert_eq!(k.text(), "aœ");
    k.press(KeyboardKey::Language, 4);
    assert!(!k.accents && !k.symbols && k.language == Layout::En);
    k.press(KeyboardKey::Char('z'), 4);
    assert_eq!(k.take(), "aœz");
    k.configure(Locale::En, false);
    k.layout(|key, _| assert!(key != KeyboardKey::Language));
}

#[test]
fn hidden_network_security_selection_and_reusable_keys() {
    let mut nav = list(vec![]);
    tap(&mut nav, 300., 160.);
    assert_eq!(nav.page, Page::Wifi(View::Name));
    for key in [
        KeyboardKey::Language,
        KeyboardKey::Shift,
        KeyboardKey::Char('Z'),
        KeyboardKey::Space,
        KeyboardKey::Symbols,
        KeyboardKey::Char('#'),
        KeyboardKey::Delete,
        KeyboardKey::Char('!'),
        KeyboardKey::Submit,
    ] {
        press(&mut nav, key);
    }
    assert_eq!(nav.page, Page::Wifi(View::Security));
    assert_eq!(nav.wifi.selected.ssid, "Z !");
    tap(&mut nav, 310., 560.);
    assert!(nav.wifi.selected.security == Security::Wpa2);
    tap(&mut nav, 630., 60.);
    assert_eq!(nav.page, Page::Wifi(View::Password));
    press(&mut nav, KeyboardKey::Char('w'));
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.page, Page::Wifi(View::Security));
    tap(&mut nav, 310., 160.);
    tap(&mut nav, 630., 60.);
    assert!(
        matches!(nav.wifi.take_request(),Some(Command::Connect{ssid,password,hidden:true,security:Security::Open}) if ssid=="Z !" && password.is_empty())
    );
    assert!(nav.wifi_reply(Event::Connected));
    assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
}

#[test]
fn forget_needs_an_owned_profile_and_confirmation() {
    let mut nav = list(vec![Network {
        connected: true,
        ..network()
    }]);
    tap(&mut nav, 300., 160.);
    tap(&mut nav, 200., 660.);
    assert_eq!(nav.page, Page::Wifi(View::Details));
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.page, Page::Wifi(View::List));
    assert!(nav.wifi.take_request().is_none());

    let mut nav = list(vec![Network {
        connected: true,
        saved: true,
        ..network()
    }]);
    tap(&mut nav, 300., 160.);
    tap(&mut nav, 520., 660.);
    assert_eq!(nav.page, Page::Wifi(View::Confirm));
    assert!(nav.wifi.take_request().is_none());
    tap(&mut nav, 200., 660.);
    assert_eq!(nav.page, Page::Wifi(View::Details));
    tap(&mut nav, 520., 660.);
    tap(&mut nav, 525., 660.);
    assert!(matches!(nav.wifi.take_request(),Some(Command::Forget{ssid}) if ssid=="test"));
    tap(&mut nav, 525., 660.);
    assert!(nav.wifi.take_request().is_none());
    assert!(nav.wifi_reply(Event::Error(Failure::Forget)));
    assert_eq!(nav.page, Page::Wifi(View::Error));
    assert!(nav.wifi.networks[0].connected);
    tap(&mut nav, 200., 660.);
    assert!(nav.wifi.take_request().is_none());
}

#[test]
fn unsaved_connection_shows_connected_without_forget() {
    // Only a network the configuration cannot describe, such as an
    // enterprise one, is connected without being saved.
    let mut nav = list(vec![Network {
        connected: true,
        ..network()
    }]);
    tap(&mut nav, 300., 160.);
    assert_eq!(nav.page, Page::Wifi(View::Details));
    assert_eq!(
        nav.wifi.message(View::Details, Locale::Ru),
        "Подключено к сети"
    );
    assert_eq!(nav.wifi.buttons(View::Details, Locale::Ru), ("ОК", None));
}

#[test]
fn saved_networks_out_of_range_follow_a_heading_and_can_be_forgotten() {
    let saved = |ssid: &str| Network {
        ssid: ssid.into(),
        saved: true,
        away: true,
        ..network()
    };
    let mut nav = list(vec![saved("Dacha"), network(), saved("Office")]);
    let e = &nav.wifi;
    assert_eq!(e.rows(), 5);
    assert_eq!(
        (0..6).map(|i| e.row(i)).collect::<Vec<_>>(),
        [
            Some(Row::Network(0)),
            Some(Row::Other),
            Some(Row::Heading),
            Some(Row::Network(1)),
            Some(Row::Network(2)),
            None,
        ]
    );
    assert!(e.networks[0].ssid == "test" && e.networks[1].ssid == "Dacha");
    let locale = nav.screen.prefs.locale;
    // The heading does nothing; an absent network offers only Forget.
    tap(&mut nav, 240., 360.);
    assert_eq!(nav.page, Page::Wifi(View::List));
    tap(&mut nav, 240., 460.);
    assert_eq!(nav.page, Page::Wifi(View::Details));
    assert!(nav.wifi.take_request().is_none());
    assert_eq!(
        nav.wifi.message(View::Details, locale),
        locale.text(Key::NetworkOutOfRange)
    );
    assert_eq!(
        nav.wifi.buttons(View::Details, locale),
        (
            locale.text(Key::Cancel),
            Some(locale.text(Key::ForgetNetwork))
        )
    );

    nav.wifi.read_only = true;
    assert_eq!(nav.wifi.rows(), 4);
    assert_eq!(nav.wifi.row(1), Some(Row::Heading));
    nav.wifi.networks.truncate(1);
    assert_eq!(nav.wifi.rows(), 1);
    assert_eq!(nav.wifi.row(1), None);
}

#[test]
fn late_reply_cannot_override_reopened_page() {
    let mut nav = list(vec![Network {
        saved: true,
        ..network()
    }]);
    tap(&mut nav, 200., 160.);
    assert!(matches!(
        nav.wifi.take_request(),
        Some(Command::Saved { .. })
    ));
    nav.close_wifi();
    nav.open_wifi();
    assert!(nav.wifi.take_request().is_none());
    nav.wifi_reply(Event::Error(Failure::Timeout));
    assert_eq!(nav.page, Page::Wifi(View::List));
    assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
    nav.close_wifi();
    assert!(!nav.wifi_reply(Event::Networks(vec![network()])));
    assert_eq!(nav.page, Page::Quick);
    assert!(nav.wifi.networks.is_empty());
}

#[test]
fn passive_address_changes_follow_the_association_without_rerouting_a_tap() {
    use driver::{Association, Link, Observation};
    let saved = Network {
        saved: true,
        connected: true,
        ..network()
    };
    let other = Network {
        ssid: "other".into(),
        saved: true,
        ..network()
    };
    let mut nav = list(vec![saved, other]);
    let observe = |nav: &mut Navigation, link, association| {
        nav.update_wifi_status(&Observation {
            link,
            association,
            address: None,
        })
    };
    let home = || Association::Connected("test".into());
    assert!(observe(&mut nav, Link::NoAddress, home()));
    assert!(nav.wifi.networks[0].no_address);
    assert!(!nav.wifi.networks[1].no_address);
    assert!(!observe(&mut nav, Link::Online(None), Association::Unknown));
    tap(&mut nav, 230., 160.);
    assert_eq!(nav.page, Page::Wifi(View::Details));
    for locale in Locale::ALL {
        assert_eq!(
            nav.wifi.message(View::Details, locale),
            locale.text(Key::WifiNoAddress)
        );
    }
    assert!(observe(&mut nav, Link::Online(Some(3)), home()));
    assert!(!nav.wifi.networks[0].no_address);
    assert_eq!(
        nav.wifi.message(View::Details, Locale::Ru),
        "Подключено к сети"
    );
    assert!(!observe(&mut nav, Link::Offline, Association::Unknown));
    assert!(observe(&mut nav, Link::Offline, Association::Disconnected));
    assert_eq!(
        nav.wifi.message(View::Details, Locale::Ru),
        "Нет подключения к этой сети"
    );
    assert!(observe(&mut nav, Link::Online(None), home()));
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.page, Page::Wifi(View::List));
    point(&mut nav, Pointer::Down(pos2(230., 160.)), 100);
    assert!(observe(
        &mut nav,
        Link::NoAddress,
        Association::Connected("other".into())
    ));
    point(&mut nav, Pointer::Up(pos2(230., 160.)), 120);
    assert_eq!(nav.page, Page::Wifi(View::List));
    assert!(!nav.wifi.networks[0].connected);
    assert!(nav.wifi.networks[1].connected && nav.wifi.networks[1].no_address);
    assert!(nav.wifi.take_request().is_none());
}

#[test]
fn refresh_settles_then_holds_and_returns_without_activating_a_row() {
    let mut nav = list(vec![Network {
        saved: true,
        ..network()
    }]);
    let ms = Duration::from_millis;
    point(&mut nav, Pointer::Down(pos2(200., 160.)), 10);
    point(&mut nav, Pointer::Move(pos2(200., 320.)), 30);
    assert!(nav.wifi.take_request().is_none());
    point(&mut nav, Pointer::Up(pos2(200., 320.)), 40);
    assert_eq!(nav.wifi.scroll, -160.);
    assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
    assert!(nav.tick_ui(ms(100)));
    assert!((-160.0..-80.).contains(&nav.wifi.scroll));
    assert!(nav.tick_ui(ms(300)));
    assert_eq!(nav.wifi.scroll, -80.);
    nav.wifi_reply(Event::Networks(vec![Network {
        saved: true,
        ..network()
    }]));
    nav.tick_ui(ms(399));
    assert_eq!(nav.wifi.scroll, -80.);
    assert!(nav.tick_ui(ms(475)));
    assert!((-80.0..0.).contains(&nav.wifi.scroll));
    point(&mut nav, Pointer::Down(pos2(240., 218.)), 475);
    nav.tick_ui(ms(590));
    point(&mut nav, Pointer::Up(pos2(240., 218.)), 590);
    assert_eq!(nav.wifi.scroll, 0.);
    assert!(!nav.tick_ui(ms(700)));
    assert!(nav.wifi.take_request().is_none());
    assert_eq!(nav.page, Page::Wifi(View::List));
}

#[test]
fn short_pull_reverses_and_cancel_clears_the_animation() {
    let mut nav = list(vec![network(); 10]);
    point(&mut nav, Pointer::Down(pos2(200., 160.)), 10);
    point(&mut nav, Pointer::Move(pos2(200., 335.)), 40);
    point(&mut nav, Pointer::Up(pos2(200., 319.)), 60);
    assert!(nav.wifi.take_request().is_none());
    assert!(nav.tick_ui(Duration::from_millis(140)));
    assert!((-159.0..0.).contains(&nav.wifi.scroll));
    point(&mut nav, Pointer::Cancel, 155);
    assert_eq!(nav.wifi.scroll, 0.);
    assert!(!nav.tick_ui(Duration::from_millis(310)));
    assert!(nav.wifi.take_request().is_none());
}

#[test]
fn pull_to_refresh_and_scroll_do_not_connect() {
    let mut nav = list(vec![network(); 10]);
    point(&mut nav, Pointer::Down(pos2(200., 160.)), 0);
    point(&mut nav, Pointer::Up(pos2(200., 340.)), 60);
    assert!(matches!(nav.wifi.take_request(), Some(Command::Scan)));
    nav.wifi_reply(Event::Networks(vec![network(); 10]));
    point(&mut nav, Pointer::Down(pos2(200., 400.)), 110);
    point(&mut nav, Pointer::Move(pos2(200., 300.)), 160);
    point(&mut nav, Pointer::Up(pos2(200., 280.)), 172);
    assert!(nav.wifi.tick(Duration::from_millis(220)));
    assert!(nav.wifi.scroll > 120.);
    assert!(nav.wifi.take_request().is_none());
    assert_eq!(nav.page, Page::Wifi(View::List));
}

#[test]
fn accepts_complete_ascii_keyboard_and_validates_psks() {
    let mut k = Keyboard::default();
    let mut chars = std::collections::BTreeSet::new();
    for (upper, symbols) in [(false, false), (true, false), (false, true)] {
        k.upper = upper;
        k.symbols = symbols;
        k.layout(|key, r| {
            assert!(r.min.x >= 14. && r.max.x <= 706.);
            if let KeyboardKey::Char(c) = key {
                chars.insert(c);
            }
        });
    }
    assert_eq!(chars.len(), 94);
    for _ in 0..64 {
        k.press(KeyboardKey::Char('a'), 64)
    }
    assert!(k.valid(true));
    k.press(KeyboardKey::Delete, 64);
    k.press(KeyboardKey::Char('z'), 64);
    assert!(!k.valid(true));
    k.press(KeyboardKey::Delete, 64);
    assert!(k.valid(true));
    assert!(!k.valid(false));
}
