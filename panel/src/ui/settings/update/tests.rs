use super::*;
use crate::locale::Locale;

#[cfg(not(target_arch = "arm"))]
#[test]
fn home_update_notice_opens_the_offer_without_downloading() {
    use crate::{input::geometry::point, services::online::Simulated, touch::Pointer};
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let tap = |app: &mut App, x, y| {
        app.input(Pointer::Down(point(x, y)));
        app.input(Pointer::Up(point(x, y)));
    };
    for home in [Page::Sensors, Page::Quick, Page::Summary] {
        ui.app.navigation.page = home;
        ui.app.maintenance.firmware.simulate(Simulated::Current);
        ui.render(&mut pixels).unwrap();
        let normal = pixels.clone();
        tap(&mut ui.app, 360., 36.);
        assert_eq!(ui.app.navigation.page, home);
        ui.app.maintenance.firmware.simulate(Simulated::Available);
        ui.render(&mut pixels).unwrap();
        assert!(pixels[..72 * SIDE] != normal[..72 * SIDE]);
        assert!(pixels[72 * SIDE..] == normal[72 * SIDE..]);
        ui.app.navigation.motion.drag = Some(0.5);
        assert!(ui.app.update_notice().is_none());
        ui.app.navigation.motion.drag = None;
        tap(&mut ui.app, 360., 36.);
        assert_eq!(ui.app.navigation.page, Page::Update);
        assert_eq!(ui.app.maintenance.firmware.phase, Phase::Available);
        tap(&mut ui.app, 60., 60.);
        assert_eq!(ui.app.navigation.page, home);
        assert!(ui.app.update_notice().is_none());
    }
}

#[test]
fn unavailable_ota_is_a_message_without_a_button() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Update;
    assert_eq!(ui.app.maintenance.firmware.phase, Phase::Disabled);
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    let footer = settings::FOOTER;
    let background = pixels[footer.center().y as usize * SIDE + 30];
    for x in [
        footer.left() as usize + 12,
        360,
        footer.right() as usize - 12,
    ] {
        assert_eq!(pixels[footer.center().y as usize * SIDE + x], background);
    }
}

#[test]
fn only_a_current_release_has_the_green_check() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Update;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    for phase in [
        Phase::Idle,
        Phase::Current,
        Phase::Ready,
        Phase::Downloading,
    ] {
        ui.app.maintenance.firmware.phase = phase;
        ui.render(&mut pixels).unwrap();
        let green = pixels[120 * SIDE..340 * SIDE]
            .iter()
            .filter(|pixel| pixel[1] > 170 && pixel[2] < 130)
            .count();
        assert_eq!(green > 100, phase == Phase::Current);
    }
}

#[test]
fn update_content_uses_only_visible_lines_in_every_language() {
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    for locale in Locale::ALL {
        if locale.chinese() && !ui.app.editors.cjk {
            continue;
        }
        ui.app.screen.prefs.locale = locale;
        ui.app.navigation.page = Page::Update;
        for phase in [
            Phase::Idle,
            Phase::Current,
            Phase::Checking,
            Phase::Downloading,
        ] {
            ui.app.maintenance.firmware.phase = phase;
            ui.render(&mut pixels).unwrap();
            let mut ink = (120..600).filter(|&y| {
                pixels[y * SIDE..(y + 1) * SIDE]
                    .iter()
                    .any(|&v| v != pixels[0])
            });
            let middle = (ink.next().unwrap() + ink.next_back().unwrap()) as f32 / 2.;
            assert!(
                (middle - 355.).abs() <= 5.,
                "{locale:?} {phase:?}: {middle}"
            );
        }
        ui.app.navigation.page = Page::Diagnostics(crate::about::Diagnostic::Restore);
        ui.app.maintenance.firmware.phase = Phase::ConfirmStock;
        ui.render(&mut pixels).unwrap();
        assert!(
            pixels[500 * SIDE..520 * SIDE]
                .iter()
                .all(|&v| v == pixels[0]),
            "{locale:?}"
        );
    }
}

#[test]
fn update_page_fits_the_panel_in_each_language() {
    let mut ui = Preview::new().unwrap();
    let mut pix = vec![[0; 4]; SIDE * SIDE];
    ui.app.navigation.page = Page::Update;
    for locale in Locale::ALL {
        if locale.chinese() && !ui.app.editors.cjk {
            continue;
        }
        ui.app.screen.prefs.locale = locale;
        ui.render(&mut pix).unwrap();
        let bg = pix[0];
        assert!(pix[120 * SIDE..600 * SIDE].iter().any(|&v| v != bg));
        assert!(pix[crate::settings::row(5).max.y as usize * SIDE..]
            .iter()
            .all(|&v| v == bg));
        assert!(pix
            .chunks(SIDE)
            .all(|row| row[699..].iter().all(|&v| v == bg)));
    }
}

#[test]
fn error_dialogs_clear_the_action_and_back_button_in_all_languages() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.navigation.page = Page::Update;
    for locale in Locale::ALL {
        if locale.chinese() && !ui.app.editors.cjk {
            continue;
        }
        ui.app.screen.prefs.locale = locale;
        for phase in [
            Phase::CheckFailed(OnlineFailure::Network),
            Phase::CheckFailed(OnlineFailure::Busy),
            Phase::CheckFailed(OnlineFailure::Invalid),
            Phase::DownloadFailed(OnlineFailure::Network),
            Phase::DownloadFailed(OnlineFailure::Invalid),
            Phase::DownloadFailed(OnlineFailure::Storage),
            Phase::Power,
            Phase::Space,
            Phase::Failed,
            Phase::Installing,
            Phase::Pending,
            Phase::Trial,
            Phase::RolledBack,
        ] {
            // The longer of the two power messages is the one for a battery.
            ui.app.maintenance.firmware.on_battery = true;
            ui.app.maintenance.firmware.phase = phase;
            ui.render(&mut frame).unwrap();
            let bg = frame[0];
            assert!(
                frame[95 * SIDE..120 * SIDE].iter().all(|px| *px == bg),
                "{locale:?} {phase:?}"
            );
            assert!(
                frame[575 * SIDE..610 * SIDE].iter().all(|px| *px == bg),
                "{locale:?} {phase:?}"
            );
            assert!(
                frame
                    .chunks(SIDE)
                    .all(|row| row[699..].iter().all(|px| *px == bg)),
                "{locale:?} {phase:?}"
            );
        }
    }
}

#[test]
fn an_installation_in_progress_has_no_button() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Update;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    for phase in [
        Phase::Installing,
        Phase::Pending,
        Phase::Trial,
        Phase::RolledBack,
    ] {
        ui.app.maintenance.firmware.phase = phase;
        ui.render(&mut pixels).unwrap();
        let y = settings::FOOTER.center().y as usize;
        let empty = pixels[y * SIDE + settings::FOOTER.left() as usize + 12] == pixels[0];
        assert_eq!(empty, phase != Phase::RolledBack, "{phase:?}");
    }
}

#[test]
fn work_in_progress_keeps_a_spinner_turning() {
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Update;
    let mut first = vec![[0; 4]; SIDE * SIDE];
    let mut second = first.clone();
    for (phase, turning) in [
        (Phase::Checking, true),
        (Phase::Downloading, true),
        (Phase::Installing, true),
        (Phase::Pending, true),
        (Phase::Trial, true),
        (Phase::Idle, false),
        (Phase::Current, false),
        (Phase::Power, false),
        (Phase::Failed, false),
    ] {
        ui.app.maintenance.firmware.phase = phase;
        for (at, frame) in [(100, &mut first), (540, &mut second)] {
            let redraw = ui.app.tick_ui(std::time::Duration::from_millis(at));
            assert_eq!(redraw, turning, "{phase:?}");
            ui.render(frame).unwrap();
        }
        assert_eq!(first != second, turning, "{phase:?}");
    }
}
