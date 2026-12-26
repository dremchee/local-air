use super::*;
use crate::input::geometry::point;
use serde_json::json;

#[test]
fn boot_wordmark_is_centered_on_an_opaque_background() {
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    assert!(render_boot(&mut pixels[..SIDE]).is_err());
    render_boot(&mut pixels).unwrap();
    let mut bounds = [SIDE, SIDE, 0, 0];
    for (i, &pixel) in pixels.iter().enumerate() {
        assert_eq!(pixel[3], 255);
        if pixel != crate::ui::PANEL_BACKGROUND {
            let (x, y) = (i % SIDE, i / SIDE);
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x),
                bounds[3].max(y),
            ];
        }
    }
    assert_eq!(bounds, [258, 336, 461, 383]);
    assert!(pixels.contains(&[255; 4]));
}

#[test]
fn charge_mode_hint_follows_external_supply_even_at_full_capacity() {
    use system::{Power, Supply};
    let mut ui = Preview::new().unwrap();
    ui.app.power = Power::Menu;
    ui.app.can_shutdown = true;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut hint = |supply| {
        ui.app.supply = supply;
        ui.render(&mut pixels).unwrap();
        pixels[504 * SIDE..558 * SIDE].to_vec()
    };
    let empty = hint(None);
    assert_eq!(hint(Some(Supply::Battery)), empty);
    let full = hint(Some(Supply::Full));
    assert_ne!(full, empty);
    assert_eq!(hint(Some(Supply::Charging)), full);
}

#[test]
fn night_supply_changes_and_battery_wake_survive_missing_status() {
    use crate::{screen::Mode, touch::Pointer};
    use std::time::Duration;
    use system::Supply;
    let mut ui = Preview::new().unwrap();
    let sec = Duration::from_secs;
    ui.app.screen.prefs.saver_min = 1;
    ui.app.battery = Some(51);
    assert!(!ui.app.update_supply("Unknown"));
    assert_eq!(ui.app.supply, None);
    assert!(ui.app.update_supply("Charging\n"));
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    let header = pixels[..72 * SIDE].to_owned();
    assert!(!ui.app.update_supply(""));
    ui.render(&mut pixels).unwrap();
    assert!(pixels[..72 * SIDE] == header);

    let tick = |ui: &mut Preview, t, status| {
        ui.app.update_supply(status);
        let wall = (23 * 3600 - 120 + t) % 86400;
        ui.app
            .screen
            .tick_with_supply(sec(t), wall as u32, ui.app.supply.map(Supply::external));
        ui.app.screen.mode
    };
    assert_eq!(tick(&mut ui, 0, "Charging"), Mode::Active);
    assert_eq!(tick(&mut ui, 60, "Full"), Mode::Saver);
    assert_eq!(tick(&mut ui, 120, "Full"), Mode::Off);
    assert_eq!(tick(&mut ui, 121, "Unknown"), Mode::Off);
    assert_eq!(ui.app.supply, Some(Supply::Full));
    assert_eq!(tick(&mut ui, 122, "Discharging"), Mode::Active);
    assert_eq!(tick(&mut ui, 182, ""), Mode::Off);
    assert_eq!(ui.app.supply, Some(Supply::Battery));
    let dawn = 120 + 8 * 3600;
    assert_eq!(tick(&mut ui, dawn - 1, "Discharging"), Mode::Off);
    assert_eq!(tick(&mut ui, dawn, "Unknown"), Mode::Active);
    assert_eq!(tick(&mut ui, dawn + 60, ""), Mode::Saver);
    assert_eq!(tick(&mut ui, dawn + 300, "Discharging"), Mode::Off);
    let graph = pos2(650., 170.);
    ui.app
        .input_at(Pointer::Down(graph.into()), sec(dawn + 301));
    ui.app.input_at(Pointer::Up(graph.into()), sec(dawn + 302));
    assert_eq!(ui.app.screen.mode, Mode::Active);
    assert_eq!(ui.app.navigation.page, Page::Sensors);
    assert_eq!(tick(&mut ui, dawn + 362, "Discharging"), Mode::Saver);
    assert_eq!(tick(&mut ui, dawn + 363, "Charging"), Mode::Active);
}

#[test]
fn header_distinguishes_unavailable_empty_charging_and_full() {
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut icon = |battery, supply| {
        ui.app.battery = battery;
        ui.app.supply = supply;
        ui.render(&mut pixels).unwrap();
        [654, 668, 682].map(|x| pixels[36 * SIDE + x])
    };
    let bg = crate::ui::PANEL_BACKGROUND;
    let white = [255; 4];
    assert_eq!(icon(None, None), [bg, white, bg]);
    assert_eq!(icon(Some(0), Some(system::Supply::Battery)), [bg; 3]);
    assert_eq!(
        icon(Some(50), Some(system::Supply::Charging)),
        [[118, 230, 0, 255], bg, bg]
    );
    assert_eq!(icon(Some(100), Some(system::Supply::Full)), [white; 3]);
}

#[test]
fn load_device_font_from_local_backup() -> Result<()> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = root.join("backups/2026-12-15-before-cmf");
    let path = dir.join("DNC57.OTF");
    if !path.exists() {
        return Ok(());
    }
    let digits = resources::device_digits(&path).expect("known factory DIN");
    let body = FontData::from_owned(std::fs::read(dir.join("fonts/Roboto-Regular.ttf"))?);
    let fonts = resources::definitions(body, Some(digits));
    assert_eq!(fonts.families[&din()], ["din", "body"]);
    let mut ui = Preview::from(Egui::with_resources(fonts)?);
    ui.render(&mut vec![[0; 4]; SIDE * SIDE])?;
    Ok(())
}

#[test]
fn device_font_falls_back_to_roboto_on_missing_or_unrecognized_din() -> Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
    assert!(resources::device_digits(&path.join("missing")).is_none());
    assert!(resources::device_digits(&path).is_none());
    let body = FontData::from_static(include_bytes!("../../assets/fonts/Roboto-Regular.ttf"));
    let fonts = resources::definitions(
        body,
        resources::device_digits(&path.join("Roboto-Regular.ttf")),
    );
    assert_eq!(fonts.families[&din()], ["body"]);
    let mut ui = Preview::from(Egui::with_resources(fonts)?);
    ui.render(&mut vec![[0; 4]; SIDE * SIDE])?;
    Ok(())
}

#[cfg(not(feature = "device-assets"))]
#[test]
fn icons_keep_their_source_pixels_at_native_size() {
    let mut ui = Preview::new().unwrap();
    ui.app.battery = Some(0); // isolate the frame from the dynamic charge level
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    for (name, bytes, x, y) in [
        (
            "history",
            include_bytes!("../../assets/button_history.svg").as_slice(),
            610,
            220,
        ),
        (
            "battery",
            include_bytes!("../../assets/battery-frame.svg").as_slice(),
            643,
            24,
        ),
        (
            "wifi",
            include_bytes!("../../assets/wifi_signal4.svg").as_slice(),
            24,
            24,
        ),
    ] {
        let source = icons::rasterize(bytes).unwrap();
        let width = source.width() as usize;
        let mut largest = 0;
        let mut bad = 0;
        for (i, color) in source.pixels().iter().enumerate() {
            let color = color.demultiply();
            let col = [color.red(), color.green(), color.blue(), color.alpha()];
            let pixel = pixels[(y + i / width) * SIDE + x + i % width];
            let alpha = u32::from(col[3]);
            for (channel, bg) in [BACKGROUND.r(), BACKGROUND.g(), BACKGROUND.b()]
                .map(u32::from)
                .into_iter()
                .enumerate()
            {
                let exact = (u32::from(col[channel]) * alpha + bg * (255 - alpha) + 127) / 255;
                let delta = (exact as u8).abs_diff(pixel[2 - channel]);
                largest = largest.max(delta);
                bad += usize::from(delta > 2);
            }
        }
        assert_eq!(bad, 0, "{name} max channel error {largest}");
    }
}

#[test]
fn countdown_refresh_only_when_a_visible_second_changes() {
    let mut ui = Preview::new().unwrap();
    let mut snapshot = json!({"version":1,"now_ms":0,"clock_available":false,
          "sensors":{"tvoc":{"status":"preparing","remaining_ms":15400}}});
    ui.app.observe(&snapshot).unwrap();
    snapshot["sensors"]["tvoc"]["remaining_ms"] = json!(15000);
    assert!(ui.app.countdown_changed(&snapshot)); // CO₂ is large, tVOC still has a timer.
    ui.app.navigation.selected = 1;
    assert!(ui.app.countdown_changed(&snapshot));
    ui.app.observe(&snapshot).unwrap();
    snapshot["sensors"]["tvoc"]["remaining_ms"] = json!(14001);
    assert!(!ui.app.countdown_changed(&snapshot));
    snapshot["sensors"]["tvoc"]["remaining_ms"] = json!(14000);
    assert!(ui.app.countdown_changed(&snapshot));
    for page in [Page::Quick, Page::Menu, Page::Legend] {
        ui.app.navigation.page = page;
        assert!(!ui.app.countdown_changed(&snapshot));
    }
    ui.app.navigation.page = Page::Sensors;
    ui.app.power = system::Power::Menu;
    assert!(!ui.app.countdown_changed(&snapshot));
    ui.app.power = system::Power::Closed;
    for mode in [screen::Mode::Off, screen::Mode::Saver] {
        ui.app.screen.mode = mode;
        assert!(!ui.app.countdown_changed(&snapshot));
    }
    ui.app.screen.mode = screen::Mode::Active;
    snapshot["sensors"]["tvoc"] = json!({"status":"collecting","value":12});
    assert!(ui.app.countdown_changed(&snapshot));
    ui.app.observe(&snapshot).unwrap();
    assert_eq!(ui.app.station.values[1].value, Some(12.));
    assert_eq!(ui.app.station.values[1].remaining_ms, None);
    assert!(!ui.app.countdown_changed(&snapshot));
}

#[test]
fn tapping_the_live_number_or_unit_returns_directly_to_its_card() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut data = json!({"version":1,"now_ms":1797340186700_i64,"sensors":{}});
    for (i, key) in KEYS.iter().enumerate() {
        data["sensors"][key] = json!({"status":"collecting","value":if i==2 {789.0} else {25.0}});
    }
    ui.app.observe(&data).unwrap();
    let tap = |ui: &mut Preview, x, y| {
        ui.app.input(touch::Pointer::button(x, y, true));
        ui.app.input(touch::Pointer::button(x, y, false));
    };
    for i in 0..KEYS.len() {
        ui.app.navigation.selected = i;
        ui.render(&mut frame).unwrap();
        let (_, bounds) = ui.app.navigation.reading_bounds.get().unwrap();
        let bounds = Rect::from(bounds);
        assert!(bounds.width() > 80.);
        tap(&mut ui, bounds.right() + 5., 244.);
        assert_eq!(ui.app.navigation.page, Page::Sensors);
        for x in [60., bounds.right() - 3.] {
            tap(&mut ui, x, 250.);
            assert_eq!(ui.app.navigation.page, Page::Legend);
            assert_eq!(ui.app.history_request(), None);
            assert_eq!(
                ui.app.history_metric(),
                history::Metric::Sensor(crate::SENSORS[i])
            );
            ui.render(&mut frame).unwrap();
            if i == 0 {
                ui.app.navigation.scroll = ui.app.vertical_limit();
                tap(&mut ui, 160., crate::nav::STANDARD_Y);
                assert_eq!(
                    ui.app.navigation.page,
                    Page::Units(units::View::HistoryStandard)
                );
                tap(&mut ui, 60., 60.);
                assert_eq!(ui.app.navigation.page, Page::Legend);
            }
            if x == 60. {
                tap(&mut ui, 60., 60.);
            } else {
                ui.app.input(touch::Pointer::button(120., 300., true));
                ui.app.input(touch::Pointer::button(340., 300., false));
            }
            assert_eq!(
                (ui.app.navigation.page, ui.app.navigation.selected),
                (Page::Sensors, i)
            );
        }
    }
}

#[test]
fn header_tracks_signal_and_the_two_reachable_pages() {
    use std::time::Duration;
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut icons = Vec::new();
    for link in [
        Link::Offline,
        Link::NoAddress,
        Link::Online(None),
        Link::Online(Some(1)),
        Link::Online(Some(2)),
        Link::Online(Some(3)),
        Link::Online(Some(4)),
    ] {
        assert!(ui.app.set_link(link, Duration::ZERO));
        assert!(!ui.app.set_link(link, Duration::from_secs(1)));
        ui.render(&mut frame).unwrap();
        let icon: Vec<_> = frame
            .as_chunks::<SIDE>()
            .0
            .iter()
            .skip(24)
            .take(24)
            .flat_map(|row| row[24..58].iter().copied())
            .collect();
        assert!(!icons.contains(&icon), "{link:?}");
        icons.push(icon);
    }
    let bg = crate::ui::PANEL_BACKGROUND;
    for (page, active, other) in [(Page::Sensors, 351, 369), (Page::Quick, 369, 351)] {
        ui.app.navigation.page = page;
        ui.render(&mut frame).unwrap();
        let row = &frame[36 * SIDE..37 * SIDE];
        assert_eq!(row[333], bg);
        assert_eq!(row[387], bg);
        assert_ne!(row[other], bg);
        assert!(row[active][0] > row[other][0]);
    }
    let normal = frame.clone();
    ui.app.set_link(Link::NoAddress, Duration::ZERO);
    ui.render(&mut frame).unwrap();
    assert_ne!(
        &frame[345 * SIDE + 124..345 * SIDE + 196],
        &normal[345 * SIDE + 124..345 * SIDE + 196]
    );
    ui.app.set_link(Link::Online(Some(4)), Duration::ZERO);
    ui.render(&mut frame).unwrap();
    assert!(normal == frame);
}

#[test]
fn repeated_rendering_never_compounds_an_offset() {
    let mut ui = Preview::new().unwrap();
    let mut state = json!({"version":1,"now_ms":1797340186700_i64,"sensors":{"co2":{"status":"collecting","value":750}}});
    let mut offsets = vec![json!({"milli":0,"percent":false}); 5];
    offsets[2] = json!({"milli":10000,"percent":true});
    ui.app.screen.prefs.offsets = serde_json::from_value(json!(offsets)).unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    for (applied, expected) in [(false, 825.), (true, 750.)] {
        state["offsets_applied"] = json!(applied);
        ui.app.observe(&state).unwrap();
        for _ in 0..3 {
            ui.render(&mut pixels).unwrap();
            assert_eq!(ui.app.station.values[2].value, Some(expected));
        }
    }
}

#[test]
fn swipe_translates_the_cached_cards_and_refreshes_new_samples() {
    let mut ui = Preview::new().unwrap();
    let mut state = json!({"version":1,"now_ms":1797340186700_i64,"sensors":{"co2":{"status":"collecting","value":750}}});
    ui.app.observe(&state).unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    let initial = pixels.clone();
    ui.app.navigation.motion.drag = Some(0.25);
    ui.render(&mut pixels).unwrap();
    for row in 80..SIDE {
        let at = row * SIDE;
        assert!(
            pixels[at..at + 540] == initial[at + 180..at + SIDE],
            "row {row}"
        );
    }
    ui.app.navigation.motion.drag = None;
    ui.render(&mut pixels).unwrap();
    assert!(pixels == initial);
    state["sensors"]["co2"]["value"] = json!(1800);
    ui.app.observe(&state).unwrap();
    ui.render(&mut pixels).unwrap();
    assert!(pixels[100 * SIDE..400 * SIDE] != initial[100 * SIDE..400 * SIDE]);
}

#[test]
fn expanded_light_and_sensor_columns_move_together_without_shortcuts_underneath() {
    use std::time::Duration;
    use touch::Pointer;
    for automatic in [false, true] {
        let mut ui = Preview::new().unwrap();
        ui.app.screen.prefs.automatic = automatic;
        ui.app.screen.prefs.manual = 510;
        ui.app.navigation.page = Page::Sensors;
        let mut cards = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut cards).unwrap();
        ui.app.navigation.page = Page::Light;
        let mut light = cards.clone();
        ui.render(&mut light).unwrap();
        let mut frame = light.clone();
        ui.app
            .input_at(Pointer::Down(point(40., 240.)), Duration::from_millis(10));
        for dx in [60_usize, 180, 360, 540, 180] {
            ui.app.input_at(
                Pointer::Move(point(40. + dx as f32, 240.)),
                ui.app.navigation.motion.now + Duration::from_millis(20),
            );
            ui.render(&mut frame).unwrap();
            assert!(frame[..72 * SIDE] == light[..72 * SIDE]);
            for row in 72..SIDE {
                let i = row * SIDE;
                assert!(
                    frame[i..i + dx] == cards[i + SIDE - dx..i + SIDE],
                    "sensors {row} dx={dx}"
                );
                assert!(
                    frame[i + dx..i + SIDE] == light[i..i + SIDE - dx],
                    "drawer {row} dx={dx}"
                );
            }
        }
        ui.app
            .input_at(Pointer::Up(point(220., 240.)), Duration::from_millis(120));
        let released = frame.clone();
        ui.render(&mut frame).unwrap();
        assert!(released == frame);
        ui.app.tick_ui(Duration::from_secs(1));
        ui.render(&mut frame).unwrap();
        assert!(cards == frame);
    }
}

#[test]
fn flick_bounces_both_ways_without_wrapping_or_moving_the_header() {
    use std::time::Duration;
    for (page, target, sign) in [
        (Page::Sensors, Page::Quick, 1.),
        (Page::Quick, Page::Sensors, -1.),
    ] {
        let mut ui = Preview::new().unwrap();
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        ui.app.navigation.page = target;
        ui.render(&mut pixels).unwrap();
        let settled = pixels.clone();
        ui.app.navigation.page = page;
        ui.app.input_at(
            touch::Pointer::button(355., 350., true),
            Duration::from_millis(50),
        );
        ui.app.input_at(
            touch::Pointer::button(355. - sign * 240., 350., false),
            Duration::from_millis(130),
        );
        assert_eq!(ui.app.navigation.page, target);
        let quick = target == Page::Quick;
        let peak = (130..450)
            .find(|t| {
                ui.app.tick_ui(Duration::from_millis(*t));
                ((ui.app.navigation.motion.position(quick) - f32::from(quick)) * sign * 720.)
                    .round()
                    == 8.
            })
            .expect("fast flick should overshoot by 8 px");
        ui.render(&mut pixels).unwrap();
        assert!(pixels[..70 * SIDE] == settled[..70 * SIDE]);
        for row in 70..SIDE {
            let r = row * SIDE;
            let mut expected = settled[r..r + SIDE].to_vec();
            if quick {
                expected.copy_within(8.., 0);
                expected[SIDE - 8..].fill(crate::ui::PANEL_BACKGROUND);
            } else {
                expected.copy_within(..SIDE - 8, 8);
                expected[..8].fill(crate::ui::PANEL_BACKGROUND);
            }
            assert!(pixels[r..r + SIDE] == expected, "{target:?}: row {row}");
        }
        let at_peak = pixels.clone();
        ui.app.input_at(
            touch::Pointer::button(355., 350., true),
            Duration::from_millis(peak),
        );
        ui.app.tick_ui(Duration::from_millis(peak + 300));
        ui.render(&mut pixels).unwrap();
        assert!(pixels == at_peak);
        ui.app.input_at(
            touch::Pointer::button(355., 350., false),
            Duration::from_millis(peak + 400),
        );
        ui.app.tick_ui(Duration::from_millis(peak + 600));
        ui.render(&mut pixels).unwrap();
        assert_eq!(ui.app.navigation.page, target);
        assert!(pixels == settled);
    }
}

#[test]
fn prewarm_restores_visible_pixels_and_live_selection() {
    let mut ui = Preview::new().unwrap();
    let mut state = json!({"version":1,"now_ms":1797340186700_i64,
            "sensors":{"co2":{"status":"collecting","value":950},
                "humidity":{"status":"collecting","value":32.8},
                "temperature":{"status":"collecting","value":24.0},
                "tvoc":{"status":"preparing"},"pm25":{"status":"disabled"}}});
    ui.app.observe(&state).unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    let initial = pixels.clone();
    ui.egui.prepare_cards(&mut ui.app, &mut pixels).unwrap();
    assert_eq!(ui.app.navigation.selected, 2);
    assert!(pixels == initial);
    ui.app.input(touch::Pointer::button(132., 620., true));
    ui.app.input(touch::Pointer::button(132., 620., false));
    assert_eq!(ui.app.navigation.selected, 4);
    ui.render(&mut pixels).unwrap();
    let previous = pixels.clone();
    state["sensors"]["temperature"]["value"] = json!(26.);
    ui.app.observe(&state).unwrap();
    ui.render(&mut pixels).unwrap();
    assert!(pixels != previous);
    assert_eq!(ui.app.navigation.selected, 4);
}

#[test]
fn home_comes_back_from_the_menu_as_it_was_or_as_it_changed() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut menu = frame.clone();
    ui.app.navigation.page = Page::Quick;
    ui.render(&mut frame).unwrap();
    let home = frame.clone();
    ui.app.navigation.page = Page::Menu;
    ui.render(&mut menu).unwrap();
    ui.app.navigation.page = Page::Quick;
    ui.render(&mut frame).unwrap();
    assert!(frame == home);
    ui.app.navigation.page = Page::Menu;
    ui.render(&mut frame).unwrap();
    assert!(frame == menu);
    ui.app.set_link(Link::NoAddress, std::time::Duration::ZERO);
    ui.app.navigation.page = Page::Quick;
    ui.render(&mut frame).unwrap();
    let mut fresh = Preview::new().unwrap();
    fresh
        .app
        .set_link(Link::NoAddress, std::time::Duration::ZERO);
    fresh.app.navigation.page = Page::Quick;
    let mut expected = home.clone();
    fresh.render(&mut expected).unwrap();
    assert!(expected != home);
    assert!(frame == expected);
}
