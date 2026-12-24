use super::*;
use crate::Demo;
use air_display::nav::Page;
use std::path::Path;

/// The demo with its side panel state.
fn demo() -> (Demo, Controls) {
    let dir = std::env::var_os("DEMO_DATA").expect("DEMO_DATA names the simulated day");
    let mut demo = Demo::with_controls(Path::new(&dir)).unwrap();
    let controls = demo.controls.take().unwrap();
    (demo, controls)
}

/// Every option of a list must give a picture of its own on `page`.
fn each_is_visible<T: Choice>(
    name: &str,
    page: Page,
    mut set: impl FnMut(&mut Controls, &mut Demo, T),
) {
    let (mut demo, mut controls) = demo();
    let mut seen: Vec<(&str, Vec<_>)> = Vec::new();
    for (choice, label) in T::ALL {
        demo.ui.app.navigation.page = page;
        set(&mut controls, &mut demo, *choice);
        demo.ui.app.navigation.page = page;
        controls.tick(&mut demo.ui.app, Instant::now());
        demo.render().unwrap();
        for (other, pixels) in &seen {
            // The joining icon runs through the signal levels, and a full
            // battery has the icon of battery power.
            let alike = [*label, *other].contains(&Link::Joining.label())
                || (*other, *label) == (Supply::Full.label(), Supply::Battery.label());
            assert!(
                alike || *pixels != demo.pixels,
                "{name}: {label} looks like {other}"
            );
        }
        seen.push((label, demo.pixels.clone()));
    }
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn every_state_shows_on_its_screen() {
    each_is_visible("link", Page::Sensors, |c, d, link| {
        c.set_link(&mut d.ui.app, link, Instant::now())
    });
    each_is_visible("broker", Page::PrivateCloud, |c, d, broker| {
        c.set_broker(&mut d.ui.app, broker)
    });
    each_is_visible("web", Page::Web, |c, d, web| c.set_web(&mut d.ui.app, web));
    each_is_visible("update", Page::Update, |c, d, update| {
        c.set_update(&mut d.ui.app, update)
    });
    each_is_visible("supply", Page::Sensors, |c, d, supply| {
        c.set_supply(&mut d.ui.app, supply)
    });
    for (i, key) in KEYS.into_iter().enumerate() {
        each_is_visible(key, Page::Sensors, |c, d, sensor| {
            // Only the main card tells an error from missing data.
            d.ui.app.navigation.selected = i;
            c.set_sensor(&mut d.state, i, sensor);
            d.ui.app.observe(&d.state).unwrap();
        });
    }
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn a_sensor_returns_to_its_value_and_the_clock_to_its_time() {
    let (mut demo, mut controls) = demo();
    demo.render().unwrap();
    let before = demo.pixels.clone();
    controls.set_sensor(&mut demo.state, 2, Sensor::Fault);
    controls.set_clock(&mut demo.state, 3., false);
    demo.ui.app.observe(&demo.state).unwrap();
    assert!(demo.ui.app.screen.clock_unavailable);
    controls.set_sensor(&mut demo.state, 2, Sensor::Live);
    controls.set_clock(&mut demo.state, 0., true);
    demo.ui.app.observe(&demo.state).unwrap();
    demo.render().unwrap();
    assert!(demo.pixels == before);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn a_scan_takes_a_while_and_then_answers() {
    let (mut demo, mut controls) = demo();
    let mut now = Instant::now();
    let mut lists = Vec::new();
    for (scan, _) in Scan::ALL {
        controls.scan = *scan;
        let app = &mut demo.ui.app;
        app.open_wifi();
        // A failed scan is repeated once by the page itself.
        for _ in 0..3 {
            controls.tick(app, now);
            now += WORK;
            controls.tick(app, now);
        }
        assert!(controls.reply.is_none());
        demo.render().unwrap();
        lists.push(demo.pixels.clone());
    }
    assert!(lists[0] != lists[1] && lists[1] != lists[2]);
}

#[test]
#[ignore = "needs the simulated day: sh panel/scripts/preview-mac.sh --check"]
fn requests_from_the_screen_run_to_their_end() {
    let (mut demo, mut controls) = demo();
    let now = Instant::now();
    let app = &mut demo.ui.app;
    controls.set_web(app, Web::Login);
    controls.tick(app, now);
    assert_eq!(controls.web, Web::Login);
    app.connectivity.web.approve(true);
    controls.tick(app, now);
    assert_eq!(controls.web, Web::On);
    app.screen.prefs.web_enabled = false;
    controls.tick(app, now);
    assert_eq!(controls.web, Web::Off);

    app.power = Power::Requested;
    controls.tick(app, now);
    assert!(app.power == Power::Requested);
    controls.tick(app, now + WORK);
    assert!(app.power == Power::Closed);
    assert_eq!(app.screen.mode, air_display::screen::Mode::Off);

    app.maintenance.reset_pending = true;
    controls.tick(app, now);
    assert!(app.navigation.page == Page::Language);
}
