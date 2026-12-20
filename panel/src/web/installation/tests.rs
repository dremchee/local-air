use super::*;
use crate::{touch::Pointer, Egui, SIDE};
use serde_json::json;

#[test]
fn successful_installation_only_accepts_restart() {
    let mut nav = Navigation::default();
    let tap = |nav: &mut Navigation, rect: Rect| {
        nav.input(Pointer::Down(rect.center()));
        nav.input(Pointer::Up(rect.center()));
    };
    assert!(!nav.installation_visible());
    nav.installation.stock = true;
    nav.installation.phase = Phase::Offer;
    tap(&mut nav, ENTRY);
    assert_eq!(nav.page, Page::Installation);
    assert_eq!(nav.installation.phase, Phase::Confirm);
    tap(&mut nav, ENTRY);
    assert_eq!(nav.installation.phase, Phase::Restore);
    tap(&mut nav, ENTRY);
    assert_eq!(nav.installation.phase, Phase::Confirm);
    tap(&mut nav, crate::nav::BACK);
    assert!(nav.installation_visible());
    tap(&mut nav, ENTRY);
    tap(&mut nav, PRIMARY);
    assert_eq!(nav.installation.phase, Phase::Installing);
    tap(&mut nav, crate::nav::BACK);
    assert_eq!(nav.page, Page::Installation);
    for phase in [Phase::Done, Phase::RestartFailed, Phase::RestartPower] {
        nav.installation.phase = phase;
        tap(&mut nav, crate::nav::BACK);
        tap(&mut nav, PRIMARY);
        assert_eq!(nav.page, Page::Installation);
        assert_eq!(nav.installation.phase, phase);
        tap(&mut nav, ENTRY);
        assert_eq!(nav.installation.phase, Phase::RestartRequested);
        tap(&mut nav, ENTRY);
        assert_eq!(nav.installation.phase, Phase::RestartRequested);
        assert!(nav.commit_install_restart(false, Duration::ZERO));
        assert_eq!(nav.installation.phase, Phase::RestartFailed);
        assert_eq!(nav.power, Power::Closed);
    }

    // The display can be relaunched in the same USB session.
    nav.installation.phase = Phase::Done;
    nav.page = Page::Update;
    tap(&mut nav, crate::settings::FOOTER);
    assert_eq!(nav.page, Page::Installation);
    assert_eq!(nav.installation.phase, Phase::Done);

    nav.installation.phase = Phase::Offline;
    tap(&mut nav, ENTRY);
    assert_eq!(nav.installation.phase, Phase::Hidden);
}

#[test]
fn only_the_dot_pulses_while_waiting() {
    let mut ui = Egui::new().unwrap();
    ui.nav.installation.phase = Phase::Offer;
    let mut a = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut a).unwrap();
    assert!(ui
        .nav
        .poll_installation(Duration::from_millis(900), |_| unreachable!()));
    let mut b = a.clone();
    ui.render(&mut b).unwrap();
    assert_ne!(a[645 * SIDE + 66], b[645 * SIDE + 66]);
    for (i, (x, y)) in a.iter().zip(&b).enumerate() {
        if x != y {
            assert!((57..=75).contains(&(i % SIDE)) && (636..=654).contains(&(i / SIDE)))
        }
    }
    ui.nav.page = Page::Installation;
    ui.nav.installation.phase = Phase::Confirm;
    assert!(!ui
        .nav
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
                        json!({"source":"direct","simulated":false,"clock_available":bad!="clock","sensors":{"co2":{"status":"collecting","value":if bad=="co2"{None}else{Some(420)}}}})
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
    let mut ui = Egui::new().unwrap();
    let initial = ui.nav.selected;
    let mut normal = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut normal).unwrap();
    ui.nav.installation.phase = Phase::Offer;
    let mut overlay = normal.clone();
    ui.render(&mut overlay).unwrap();
    let split = OVERLAY_TOP as usize * SIDE;
    assert!(normal[..split] == overlay[..split]);
    // The labels still show through the shade above the button.
    let labels = split..ENTRY.top() as usize * SIDE;
    let brightest = |pixels: &[[u8; 4]]| pixels.iter().map(|p| p[2]).max().unwrap();
    let shaded = brightest(&overlay[labels.clone()]);
    assert!(shaded > 15 && shaded < brightest(&normal[labels]));
    for (x, y, offset) in [
        (50., 590., 0),
        (670., 594., 0),
        (35., 450., 1),
        (685., 450., 4),
    ] {
        let nav = &mut ui.nav;
        let before = nav.selected;
        nav.input(Pointer::Down(pos2(x, y)));
        nav.input(Pointer::Up(pos2(x, y)));
        assert_eq!(nav.selected, (before + offset) % 5);
        assert!(nav.installation_visible());
    }
    assert_eq!(ui.nav.selected, initial);
    ui.nav.installation.phase = Phase::Hidden;
    ui.render(&mut overlay).unwrap();
    assert!(normal == overlay);
}

#[test]
fn restart_dialog_fits_above_button_and_remains_in_update_settings() {
    let mut ui = Egui::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut offline = frame.clone();
    for locale in crate::locale::Locale::ALL {
        ui.nav.screen.prefs.locale = locale;
        ui.nav.page = Page::Installation;
        for phase in [Phase::Done, Phase::RestartFailed, Phase::RestartPower] {
            ui.nav.installation.phase = phase;
            ui.render(&mut frame).unwrap();
            let top = ENTRY.top() as usize;
            assert!(
                frame[(top - 15) * SIDE..top * SIDE]
                    .iter()
                    .all(|&px| px == frame[0]),
                "{locale:?} {phase:?}"
            );
        }

        ui.nav.page = Page::Update;
        ui.nav.installation.phase = Phase::Hidden;
        ui.render(&mut offline).unwrap();
        ui.nav.installation.phase = Phase::Done;
        ui.render(&mut frame).unwrap();
        assert!(
            frame[200 * SIDE..500 * SIDE] != offline[200 * SIDE..500 * SIDE],
            "{locale:?}"
        );
    }
}
