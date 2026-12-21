use super::*;
use crate::input::geometry::point;
use crate::{touch::Pointer, Preview, SIDE};
use serde_json::json;

#[test]
fn successful_installation_only_accepts_restart() {
    let mut nav = App::default();
    let tap = |nav: &mut App, rect: Area| {
        nav.input(Pointer::Down(rect.center()));
        nav.input(Pointer::Up(rect.center()));
    };
    assert!(!nav.installation_visible());
    nav.maintenance.installation.stock = true;
    nav.maintenance.installation.phase = Phase::Offer;
    tap(&mut nav, ENTRY);
    assert_eq!(nav.navigation.page, Page::Installation);
    assert_eq!(nav.maintenance.installation.phase, Phase::Confirm);
    tap(&mut nav, ENTRY);
    assert_eq!(nav.maintenance.installation.phase, Phase::Restore);
    tap(&mut nav, ENTRY);
    assert_eq!(nav.maintenance.installation.phase, Phase::Confirm);
    tap(&mut nav, crate::nav::BACK);
    assert!(nav.installation_visible());
    tap(&mut nav, ENTRY);
    tap(&mut nav, PRIMARY);
    assert_eq!(nav.maintenance.installation.phase, Phase::Installing);
    tap(&mut nav, crate::nav::BACK);
    assert_eq!(nav.navigation.page, Page::Installation);
    for phase in [Phase::Done, Phase::RestartFailed, Phase::RestartPower] {
        nav.maintenance.installation.phase = phase;
        tap(&mut nav, crate::nav::BACK);
        tap(&mut nav, PRIMARY);
        assert_eq!(nav.navigation.page, Page::Installation);
        assert_eq!(nav.maintenance.installation.phase, phase);
        tap(&mut nav, ENTRY);
        assert_eq!(nav.maintenance.installation.phase, Phase::RestartRequested);
        tap(&mut nav, ENTRY);
        assert_eq!(nav.maintenance.installation.phase, Phase::RestartRequested);
        assert!(nav.commit_install_restart(false, Duration::ZERO));
        assert_eq!(nav.maintenance.installation.phase, Phase::RestartFailed);
        assert_eq!(nav.power, Power::Closed);
    }

    // The display can be relaunched in the same USB session.
    nav.maintenance.installation.phase = Phase::Done;
    nav.navigation.page = Page::Update;
    tap(&mut nav, crate::settings::FOOTER.into());
    assert_eq!(nav.navigation.page, Page::Installation);
    assert_eq!(nav.maintenance.installation.phase, Phase::Done);

    nav.maintenance.installation.phase = Phase::Offline;
    tap(&mut nav, ENTRY);
    assert_eq!(nav.maintenance.installation.phase, Phase::Hidden);
}

#[test]
fn only_the_dot_pulses_while_waiting() {
    let mut ui = Preview::new().unwrap();
    ui.app.maintenance.installation.phase = Phase::Offer;
    let mut a = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut a).unwrap();
    assert!(ui
        .app
        .poll_installation(Duration::from_millis(900), |_| unreachable!()));
    let mut b = a.clone();
    ui.render(&mut b).unwrap();
    assert_ne!(a[645 * SIDE + 66], b[645 * SIDE + 66]);
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        if x != y {
            assert!((57..=75).contains(&(i % SIDE)) && (636..=654).contains(&(i / SIDE)))
        }
    }
    ui.app.navigation.page = Page::Installation;
    ui.app.maintenance.installation.phase = Phase::Confirm;
    assert!(!ui
        .app
        .poll_installation(Duration::from_millis(1800), |_| unreachable!()));
}

#[test]
fn only_live_readings_and_both_history_windows_pass() {
    assert_eq!(
        parse("1 2 3\ncycle=23 displayed=22\n").unwrap(),
        ("1 2 3".into(), 23, 22)
    );
    assert!(parse("1 2\ncycle=24 displayed=22").is_err());
    for bad in ["", "clock", "simulated", "co2", "day", "month", "stale"] {
        let r = reports(
            |path| {
                Ok(match path {
                    "health" => {
                        json!({"simulated":bad=="simulated","polls":if bad=="stale"{38}else{31}})
                    }
                    "v1/state" => {
                        json!({"version":1,"now_ms":1,"source":"direct","simulated":false,"clock_available":bad!="clock","sensors":{"co2":{"status":"collecting","value":if bad=="co2"{None}else{Some(420)}}}})
                    }
                    "v1/history/24h" => {
                        json!({"simulated":false,"window":"24h","sensors":{"co2":vec![0; if bad=="day"{95}else{96}]}})
                    }
                    "v1/history/30d" => {
                        json!({"simulated":false,"window":"30d","sensors":{"co2":vec![0; if bad=="month"{29}else{30}]}})
                    }
                    _ => unreachable!(),
                })
            },
            30,
        );
        assert_eq!(r.is_ok(), bad.is_empty(), "{bad}");
    }
}

#[test]
fn first_boot_covers_only_the_last_row_and_blocks_taps_underneath() {
    let mut ui = Preview::new().unwrap();
    let initial = ui.app.navigation.selected;
    let mut normal = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut normal).unwrap();
    ui.app.maintenance.installation.phase = Phase::Offer;
    let mut overlay = normal.clone();
    ui.render(&mut overlay).unwrap();
    let split = OVERLAY_TOP as usize * SIDE;
    assert!(normal[..split] == overlay[..split]);
    // The labels still show through the shade above the button.
    let labels = split..ENTRY.min.y as usize * SIDE;
    let brightest = |pixels: &[[u8; 4]]| pixels.iter().map(|p| p[2]).max().unwrap();
    let shaded = brightest(&overlay[labels.clone()]);
    assert!(shaded > 15 && shaded < brightest(&normal[labels]));
    for (x, y, offset) in [
        (50., 590., 0),
        (670., 594., 0),
        (35., 450., 1),
        (685., 450., 4),
    ] {
        let nav = &mut ui.app;
        let before = nav.navigation.selected;
        nav.input(Pointer::Down(point(x, y)));
        nav.input(Pointer::Up(point(x, y)));
        assert_eq!(nav.navigation.selected, (before + offset) % 5);
        assert!(nav.installation_visible());
    }
    assert_eq!(ui.app.navigation.selected, initial);
    ui.app.maintenance.installation.phase = Phase::Hidden;
    ui.render(&mut overlay).unwrap();
    assert!(normal == overlay);
}

#[test]
fn restart_dialog_fits_above_button_and_remains_in_update_settings() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut offline = frame.clone();
    for locale in crate::locale::Locale::ALL {
        ui.app.screen.prefs.locale = locale;
        ui.app.navigation.page = Page::Installation;
        for phase in [Phase::Done, Phase::RestartFailed, Phase::RestartPower] {
            ui.app.maintenance.installation.phase = phase;
            ui.render(&mut frame).unwrap();
            let top = ENTRY.min.y as usize;
            assert!(
                frame[(top - 15) * SIDE..top * SIDE]
                    .iter()
                    .all(|&px| px == frame[0]),
                "{locale:?} {phase:?}"
            );
        }

        ui.app.navigation.page = Page::Update;
        ui.app.maintenance.installation.phase = Phase::Hidden;
        ui.render(&mut offline).unwrap();
        ui.app.maintenance.installation.phase = Phase::Done;
        ui.render(&mut frame).unwrap();
        assert!(
            frame[200 * SIDE..500 * SIDE] != offline[200 * SIDE..500 * SIDE],
            "{locale:?}"
        );
    }
}

fn dismiss(nav: &mut App, now: Duration) {
    let center = ENTRY.center();
    nav.input_at(Pointer::Down(center), now);
    nav.input_at(Pointer::Move(point(center.x, 680.)), now);
    assert_eq!(nav.maintenance.installation.drag, 35.);
    nav.input_at(Pointer::Up(point(center.x, 710.)), now);
    assert!(!nav.installation_visible());
    assert!(!nav.touching());
}

#[test]
fn preview_button_stays_above_pages_and_returns_to_the_same_editor() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.maintenance.installation.phase = Phase::Offer;
    ui.render(&mut frame).unwrap();
    let row = 640 * SIDE + 50..640 * SIDE + 670;
    let button = frame[row.clone()].to_vec();
    for page in [
        Page::Menu,
        Page::Quick,
        Page::Wifi(crate::wifi::View::Name),
        Page::Reset(crate::reset::View::Confirm),
    ] {
        ui.app.navigation.page = page;
        ui.render(&mut frame).unwrap();
        assert!(frame[row.clone()] == button, "{page:?}");
        for rect in [ENTRY, crate::nav::BACK] {
            ui.app.input(Pointer::Down(rect.center()));
            ui.app.input(Pointer::Up(rect.center()));
            if rect == ENTRY {
                assert_eq!(ui.app.navigation.page, Page::Installation);
                assert_eq!(ui.app.maintenance.installation.phase, Phase::Confirm);
            }
        }
        assert_eq!(ui.app.navigation.page, page);
        assert!(!ui.app.maintenance.reset_pending);
    }
    ui.app.navigation.motion.now = Duration::from_secs(1);
    ui.app
        .navigation
        .motion
        .page(ui.app.navigation.page, Page::Menu, true);
    ui.app.navigation.page = Page::Menu;
    for t in [1000, 1120, 1400] {
        ui.app.tick_ui(Duration::from_millis(t));
        ui.render(&mut frame).unwrap();
        assert!(frame[row.clone()] == button, "slide at {t} ms");
    }
    ui.app.begin_guide();
    assert!(!ui.app.installation_visible());
}

#[test]
fn preview_swipe_frees_the_footer_until_navigation_or_eight_idle_seconds() {
    let mut nav = App::default();
    let sec = Duration::from_secs;
    nav.maintenance.installation.phase = Phase::Offer;
    nav.navigation.page = Page::Reset(crate::reset::View::Main);
    dismiss(&mut nav, sec(1));
    let p = point(525., 660.);
    nav.input_at(Pointer::Down(p), sec(3));
    nav.input_at(Pointer::Up(p), sec(3));
    assert_eq!(
        nav.navigation.page,
        Page::Reset(crate::reset::View::Confirm)
    );
    assert!(nav.installation_visible());
    assert!(!nav.maintenance.reset_pending);
    dismiss(&mut nav, sec(4));
    let top = point(360., 160.);
    nav.input_at(Pointer::Down(top), sec(10));
    nav.poll_installation(sec(20), |_| unreachable!());
    assert!(!nav.installation_visible());
    nav.input_at(Pointer::Up(top), sec(21));
    nav.poll_installation(sec(28), |_| unreachable!());
    assert!(!nav.installation_visible());
    assert!(nav.poll_installation(sec(29), |_| unreachable!()));
    assert!(nav.installation_visible());
    nav.input_at(Pointer::Down(p), sec(30));
    nav.input_at(Pointer::Cancel, sec(30));
    nav.input_at(Pointer::Up(p), sec(30));
    assert!(nav.installation_visible());
    assert!(!nav.maintenance.reset_pending);
}

#[test]
fn preview_waits_for_the_wifi_reply_and_leaves_web_approval_buttons_reachable() {
    use crate::{
        web::{Approval, Purpose},
        wifi::{Command, Event, Network},
    };
    use std::{sync::mpsc, time::Instant};

    let mut nav = App::co2();
    nav.maintenance.installation.phase = Phase::Offer;
    nav.open_wifi();
    assert!(matches!(
        nav.connectivity.wifi.take_request(),
        Some(Command::Scan)
    ));
    assert!(!nav.installation_visible());
    let network = Network {
        ssid: "lab".into(),
        ..Default::default()
    };
    assert!(nav.wifi_reply(Event::Networks(vec![network])));
    assert!(nav.installation_visible());
    assert_eq!(nav.connectivity.wifi.networks[0].ssid, "lab");

    let (reply, result) = mpsc::channel();
    nav.screen.prefs.web_enabled = true;
    nav.connectivity.web.initial = true;
    assert!(nav.open_web_approval(Approval {
        purpose: Purpose::Login,
        peer: "local".into(),
        until: Instant::now() + Duration::from_secs(30),
        reply,
    }));
    assert!(!nav.installation_visible());
    let allow = crate::settings::dialog_buttons().1.center();
    nav.input(Pointer::Down(allow.into()));
    nav.input(Pointer::Up(allow.into()));
    assert_eq!(result.try_recv(), Ok(true));
    assert_eq!(nav.navigation.page, Page::Web);
    assert!(nav.installation_visible());
}
