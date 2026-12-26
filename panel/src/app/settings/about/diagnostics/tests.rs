use super::*;
use crate::input::geometry::point;
use crate::{system::Power, touch::Pointer};

fn tap(nav: &mut App, x: f32, y: f32) {
    let pos = point(x, y);
    nav.input(Pointer::Down(pos));
    nav.input(Pointer::Up(pos));
}

#[test]
fn diagnostics_button_opens_the_local_view_and_back_keeps_menu_position() {
    let mut nav = App::co2();
    nav.navigation.page = Page::Menu;
    nav.navigation.scroll = crate::nav::MAX_SCROLL;
    let prefs = nav.screen.prefs;
    tap(&mut nav, 180., 650.);
    for _ in 0..7 {
        tap(&mut nav, 360., 210.);
    }
    assert_eq!(nav.navigation.page, Page::About);
    assert_eq!(nav.navigation.scroll, 0.);
    nav.about.max_scroll.set(195.);
    nav.input(Pointer::Down(point(320., 460.)));
    nav.input(Pointer::Up(point(320., 300.)));
    assert_eq!(nav.navigation.scroll, 160.);
    tap(&mut nav, 360., 660.);
    assert_eq!(nav.navigation.scroll, 0.);
    for (row, i) in [2, 0, 1, 4, 3].into_iter().enumerate() {
        assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Overview));
        tap(&mut nav, 300., settings::top(row) + 40.);
        assert_eq!(
            nav.navigation.page,
            Page::Diagnostics(Diagnostic::Sensor(i))
        );
        tap(&mut nav, 625., 160.);
        assert_eq!(
            nav.navigation.page,
            Page::Diagnostics(Diagnostic::Sensor(i))
        );
        tap(&mut nav, 60., 60.);
    }
    tap(&mut nav, 60., 60.);
    assert_eq!(
        (nav.navigation.page, nav.navigation.scroll),
        (Page::About, 160.)
    );
    tap(&mut nav, 60., 60.);
    assert_eq!(
        (
            nav.navigation.page,
            nav.navigation.scroll,
            nav.navigation.selected
        ),
        (Page::Menu, crate::nav::MAX_SCROLL, 2)
    );
    assert_eq!(nav.screen.prefs, prefs);
    assert_eq!(nav.power, Power::Closed);
    assert!(
        !nav.maintenance.reset_pending
            && !nav.connectivity.mqtt.refresh
            && nav.connectivity.wifi.take_request().is_none()
    );
}

#[test]
fn grid_tracks_drag_but_cancel_wake_and_power_cannot_activate_a_row() {
    let mut nav = App::co2();
    nav.navigation.page = Page::Diagnostics(Diagnostic::Overview);
    tap(&mut nav, 300., 660.);
    let screen = Page::Diagnostics(Diagnostic::Screen);
    assert_eq!(nav.navigation.page, screen);
    for event in [
        Pointer::Down(point(135., 705.)),
        Pointer::Move(point(655., 450.)),
    ] {
        assert!(nav.input(event));
    }
    assert_eq!(nav.about.crosshair, Some(point(655., 450.)));
    nav.input(Pointer::Up(point(60., 60.)));
    assert_eq!(nav.navigation.page, screen);
    assert!(!nav.touching());
    nav.input(Pointer::Down(point(455., 420.)));
    nav.input(Pointer::Cancel);
    nav.input(Pointer::Up(point(430., 430.)));
    assert_eq!(nav.about.crosshair, None);
    nav.screen.mode = crate::screen::Mode::Off;
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, screen);
    nav.power = Power::Menu;
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.power, Power::Closed);
    assert_eq!(nav.navigation.page, screen);
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Overview));
    assert_eq!(nav.about.crosshair, None);
}

#[cfg(not(target_arch = "arm"))]
#[test]
fn only_diagnostics_can_request_stock_and_a_double_tap_cancels() {
    let mut nav = App::co2();
    nav.maintenance.update =
        crate::update::Checker::preview(std::path::Path::new("missing-bundle"));
    nav.navigation.page = Page::Update;
    for y in [460., 560.] {
        tap(&mut nav, 515., y);
    }
    assert_eq!(nav.maintenance.update.state(), State::Idle);
    assert_eq!(nav.maintenance.firmware.phase, Phase::Disabled);
    nav.navigation.page = Page::About;
    tap(&mut nav, 360., 660.);
    tap(&mut nav, 515., 660.);
    assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Screen));
    tap(&mut nav, 60., 60.);
    nav.input(Pointer::Down(point(300., 600.)));
    nav.input(Pointer::Up(point(300., 200.)));
    // The debug log switch and its clear button come before the stock return.
    assert_eq!(nav.navigation.scroll, 400.);
    // Without a journal on this host, both do nothing and keep the overview.
    for y in [460., 560.] {
        assert!(!nav.diagnostic_input(Diagnostic::Overview, point(515., y), point(515., y)));
        assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Overview));
    }
    for (x, y) in [(515., 660.), (60., 60.)] {
        assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Overview));
        tap(&mut nav, 515., 660.);
        assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Restore));
        assert_eq!(nav.maintenance.firmware.phase, Phase::ConfirmStock);
        tap(&mut nav, x, y);
        assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Overview));
        assert_eq!(nav.maintenance.firmware.phase, Phase::Disabled);
    }
}

#[test]
fn system_scrolls_after_screen_test_and_back_restores_the_same_list() {
    use crate::services::resources::Sort;
    let mut nav = App::co2();
    nav.navigation.page = Page::Diagnostics(Diagnostic::Overview);
    nav.navigation.scroll = nav.vertical_limit();
    assert_eq!(nav.navigation.scroll, 400.);
    tap(&mut nav, 360., 260.);
    assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Screen));
    tap(&mut nav, 60., 60.);
    tap(&mut nav, 360., 360.);
    assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::System));
    assert_eq!(nav.navigation.scroll, 0.);
    tap(&mut nav, 360., 660.);
    assert_eq!(
        nav.navigation.page,
        Page::Diagnostics(Diagnostic::Processes)
    );
    assert_eq!(nav.about.resources.processes[2].name, "wpa_supplicant");
    tap(&mut nav, 620., 319.);
    assert!(nav.about.resources.sort == Sort::Memory);
    assert_eq!(nav.about.resources.processes[2].name, "adbd");
    nav.navigation.scroll = nav.vertical_limit();
    assert!(nav.navigation.scroll > 0.);
    tap(&mut nav, 460., 150.);
    assert!(nav.about.resources.sort == Sort::Cpu);
    assert_eq!(nav.navigation.scroll, 0.);
    nav.navigation.scroll = nav.vertical_limit();
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::System));
    assert_eq!(nav.navigation.scroll, 0.);
    tap(&mut nav, 60., 60.);
    assert_eq!(nav.navigation.page, Page::Diagnostics(Diagnostic::Overview));
    assert_eq!(nav.navigation.scroll, 400.);
}
