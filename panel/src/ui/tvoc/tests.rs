use crate::input::geometry::point;
use crate::{
    locale::Locale,
    nav::Page,
    screen::{Mode, Preferences},
    system::Power,
    touch::Pointer,
    Preview, SIDE,
};
use serde_json::json;
use std::{fs, time::Duration};

fn sample(ui: &mut Preview, status: &str, ms: u64) {
    ui.app
        .observe(&json!({"version":1,"now_ms":0,"sensors":{
            "tvoc":{"status":status,"remaining_ms":ms,"value":65}
        }}))
        .unwrap();
}

fn gesture(ui: &mut Preview, start: (f32, f32), end: (f32, f32)) {
    ui.app.input(Pointer::Down(point(start.0, start.1)));
    ui.app.input(Pointer::Up(point(end.0, end.1)));
}
fn tap(ui: &mut Preview, x: f32, y: f32) {
    gesture(ui, (x, y), (x, y));
}

#[test]
fn acknowledgment_migrates_once_and_survives_restart() {
    let dir = std::env::temp_dir().join(format!("tvoc-ack-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let disabled = "[sensors]\ntvoc_warning_enabled=0\n[other]\ntvoc_warning_enabled=1";
    assert!(!Preferences::from_vendor("[other]\ntvoc_warning_enabled=0").tvoc_warning_dismissed);
    assert!(
        Preferences::load_station(&dir, disabled)
            .unwrap()
            .tvoc_warning_dismissed
    );
    let mut old = serde_json::to_value(Preferences::default()).unwrap();
    old.as_object_mut()
        .unwrap()
        .remove("tvoc_warning_dismissed");
    Preferences::default().save(&dir).unwrap();
    fs::write(dir.join("display.json"), old.to_string()).unwrap();
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs = Preferences::load_station(&dir, disabled).unwrap();
    ui.app.update_supply("Discharging");
    sample(&mut ui, "initializing", 14_400_000);
    assert!(!ui.app.tvoc_modal());
    assert_eq!(
        fs::read_to_string(dir.join("display.json")).unwrap(),
        old.to_string()
    );

    // A settings reset writes an explicit false, overriding the old INI.
    Preferences::default().save(&dir).unwrap();
    ui.app.screen.prefs = Preferences::load_station(&dir, disabled).unwrap();
    sample(&mut ui, "preparing", 720_000);
    assert!(ui.app.tvoc_modal());
    tap(&mut ui, 360., 600.);
    assert!(!ui.app.tvoc_modal());
    ui.app.screen.prefs.save(&dir).unwrap();
    let mut next = Preview::new().unwrap();
    next.app.screen.prefs =
        Preferences::load_station(&dir, "[sensors]\ntvoc_warning_enabled=1").unwrap();
    next.app.update_supply("Discharging");
    sample(&mut next, "initializing", 14_400_000);
    assert!(!next.app.tvoc_modal());
    assert!(next.app.screen.prefs.tvoc_warning_dismissed);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_supply_during_warmup_keeps_the_battery_warning() {
    let mut ui = Preview::new().unwrap();
    sample(&mut ui, "collecting", 0);
    ui.app.update_supply("Discharging");
    for status in ["", "Unknown", "Not charging"] {
        ui.app.update_supply(status);
    }
    sample(&mut ui, "initializing", 720_000);
    assert!(ui.app.tvoc_modal());
}

#[test]
fn alert_latches_until_acknowledged_or_initialization_ends() {
    let mut ui = Preview::new().unwrap();
    sample(&mut ui, "preparing", 0);
    ui.app.update_supply("Discharging");
    assert!(!ui.app.tvoc_modal());
    for power in ["Full", "Charging", "Unknown", "Not charging"] {
        ui.app.update_supply(power);
        sample(&mut ui, "preparing", 720_000);
        assert!(!ui.app.tvoc_modal());
    }
    assert!(ui.app.update_supply("Discharging"));
    assert!(ui.app.tvoc_modal());
    ui.app.update_supply("Charging");
    assert!(ui.app.tvoc_modal());
    sample(&mut ui, "preparing", 0);
    assert!(ui.app.tvoc_modal());
    sample(&mut ui, "collecting", 0);
    assert!(!ui.app.tvoc_modal());
    assert!(!ui.app.screen.prefs.tvoc_warning_dismissed);
    ui.app.update_supply("Discharging");
    for state in ["collecting", "disabled", "stale", "abnormal"] {
        sample(&mut ui, "initializing", 14_400_000);
        assert!(ui.app.tvoc_modal());
        sample(&mut ui, state, 500_000);
        assert!(!ui.app.tvoc_modal());
    }
}

#[test]
fn warning_blocks_other_controls_and_cancels_touches_across_transitions() {
    let mut ui = Preview::new().unwrap();
    sample(&mut ui, "initializing", 1_000_000);
    ui.app.input(Pointer::Down(point(200., 601.)));
    ui.app.update_supply("Discharging");
    ui.app.input(Pointer::Up(point(200., 601.)));
    tap(&mut ui, 645., 256.);
    gesture(&mut ui, (620., 310.), (45., 310.));
    gesture(&mut ui, (190., 600.), (470., 610.));
    ui.app.input(Pointer::Down(point(330., 602.)));
    assert!(ui.app.sensors.tvoc.pressed);
    ui.app.input(Pointer::Cancel);
    assert!(!ui.app.sensors.tvoc.pressed);
    ui.app.screen.mode = Mode::Off;
    tap(&mut ui, 360., 600.);
    assert_eq!(ui.app.screen.mode, Mode::Active);
    assert!(ui.app.tvoc_modal());
    ui.app.power = Power::Menu;
    tap(&mut ui, 360., 600.);
    assert!(ui.app.tvoc_modal());
    ui.app.input(Pointer::Down(point(200., 600.)));
    sample(&mut ui, "collecting", 0);
    ui.app.input(Pointer::Up(point(200., 600.)));
    assert_eq!(
        (ui.app.navigation.page, ui.app.navigation.selected),
        (Page::Sensors, 2)
    );
    assert!(!ui.app.screen.prefs.tvoc_warning_dismissed);
    sample(&mut ui, "preparing", 450_000);
    tap(&mut ui, 360., 600.);
    assert!(ui.app.screen.prefs.tvoc_warning_dismissed);
    assert_eq!(
        (ui.app.navigation.page, ui.app.navigation.selected),
        (Page::Sensors, 2)
    );
}

#[test]
fn help_button_and_scroll_work_in_each_language_without_leaking_into_history() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.navigation.selected = 1;
    for locale in Locale::ALL {
        ui.app.screen.prefs.locale = locale;
        for (status, ms) in [("preparing", 720_000), ("initializing", 14_400_000)] {
            sample(&mut ui, status, ms);
            ui.render(&mut frame).unwrap();
            let r = ui.app.sensors.tvoc.help.get().unwrap();
            assert!(r.max.x <= SIDE as f32 && r.min.x > 120.);
            tap(&mut ui, r.center().x, r.center().y);
            assert_eq!(ui.app.navigation.page, Page::TvocHelp);
            assert_eq!(ui.app.history_request(), None);
            assert_eq!(ui.app.navigation.scroll, 0.);
            ui.render(&mut frame).unwrap();
            let header = frame[..120 * SIDE].to_owned();
            assert!(ui.app.vertical_limit() > 0.);
            gesture(&mut ui, (350., 684.), (350., 20.));
            assert_eq!(ui.app.navigation.scroll, ui.app.vertical_limit());
            ui.render(&mut frame).unwrap();
            // The body scrolls behind the title. Only the opaque foreground
            // of the arrow and title must stay identical.
            let white = [255; 4];
            assert!(header.contains(&white));
            assert!(header
                .iter()
                .zip(&frame)
                .all(|(a, b)| (*a == white) == (*b == white)));
            if status == "initializing" {
                tap(&mut ui, 60., 60.);
            } else {
                gesture(&mut ui, (60., 270.), (400., 280.));
            }
            assert_eq!(
                (ui.app.navigation.page, ui.app.navigation.selected),
                (Page::Sensors, 1)
            );
            sample(&mut ui, "collecting", 0);
            tap(&mut ui, r.center().x, r.center().y);
            assert_eq!(ui.app.navigation.page, Page::Sensors);
            assert!(ui.app.sensors.tvoc.help.get().is_none());
        }
    }
}

#[test]
fn warning_is_live_above_card_cache_and_help_has_bounded_inertia() {
    let mut ui = Preview::new().unwrap();
    let initial_locale = ui.app.screen.prefs.locale;
    ui.app.navigation.selected = 1;
    sample(&mut ui, "initializing", 14_400_000);
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut frame).unwrap();
    let plain = frame.clone();
    ui.app.update_supply("Discharging");
    for locale in Locale::ALL {
        ui.app.screen.prefs.locale = locale;
        ui.render(&mut frame).unwrap();
        // The full-screen warning covers the sensor header and shows a plug
        // above the message. Its position depends on the translated text.
        let bg = crate::ui::layers::PANEL_BACKGROUND;
        assert!(frame[..100 * SIDE].iter().all(|px| *px == bg));
        assert!(frame[100 * SIDE..330 * SIDE].contains(&[83, 187, 255, 255]));
        assert!(frame[540 * SIDE..567 * SIDE].iter().all(|px| *px == bg));
        let [b, g, r, _] = frame[610 * SIDE + 108];
        assert_eq!(egui::Color32::from_rgb(r, g, b), crate::ui::ACCENT);
    }
    ui.app.screen.prefs.locale = initial_locale;
    tap(&mut ui, 360., 603.);
    ui.render(&mut frame).unwrap();
    assert!(plain == frame);
    let button = ui.app.sensors.tvoc.help.get().unwrap().center();
    tap(&mut ui, button.x, button.y);
    ui.render(&mut frame).unwrap();
    ui.app
        .input_at(Pointer::Down(point(350., 550.)), Duration::from_millis(100));
    ui.app
        .input_at(Pointer::Up(point(350., 470.)), Duration::from_millis(160));
    assert_eq!(ui.app.navigation.scroll, 80.);
    ui.app.tick_ui(Duration::from_millis(200));
    assert!(ui.app.navigation.scroll > 80.);
    ui.app.tick_ui(Duration::from_secs(2));
    assert!(ui.app.navigation.scroll <= ui.app.vertical_limit());
}

#[test]
fn compact_warmup_ticks_in_place_without_starting_a_spinner() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    assert_eq!(ui.app.navigation.selected, 2);
    for (state, ms) in [("initializing", 14_400_000), ("preparing", 15_400)] {
        sample(&mut ui, state, ms);
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.egui.preparation_interval(&ui.app), None);
        let before = frame.clone();
        let data = json!({"version":1,"now_ms":0,"sensors":{
            "tvoc":{"status":state,"remaining_ms":ms - 1000}
        }});
        assert!(ui.app.countdown_changed(&data));
        ui.app.observe(&data).unwrap();
        ui.render(&mut frame).unwrap();
        assert!(!ui.app.countdown_changed(&data));
        let mut changed = 0;
        for (i, (a, b)) in frame.iter().zip(&before).enumerate() {
            if a != b {
                assert!((460..690).contains(&(i % SIDE)) && (430..466).contains(&(i / SIDE)));
                changed += 1;
            }
        }
        assert!(changed > 10);
        assert!(ui.app.station.values[1].value.is_none());
        assert_eq!(ui.egui.preparation_interval(&ui.app), None);
    }
}

#[test]
fn reset_countdown_survives_switching_from_tvoc_to_co2() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let reset = |ms: u64| {
        let phase = if ms == 0 { "finished" } else { "initializing" };
        let status = if ms == 0 {
            "collecting"
        } else {
            "initializing"
        };
        json!({"version":1,"now_ms":0,"simulated":true,"scenario":"reset",
            "sensors":{"co2":{"status":"collecting","value":750},
                "tvoc":{"status":status,"remaining_ms":ms,"value":300}},
            "reset":{"tvoc":{"phase":phase,"remaining_ms":ms}}})
    };
    ui.app.navigation.selected = 1;
    ui.app.observe(&reset(250_000)).unwrap();
    ui.render(&mut frame).unwrap();
    assert!(ui.app.station.values[1].value.is_none());
    tap(&mut ui, 150., 470.);
    assert_eq!(ui.app.navigation.selected, 2);
    ui.app.tick_ui(Duration::from_secs(1));
    ui.render(&mut frame).unwrap();
    let before = frame.clone();
    let next = reset(249_000);
    assert!(ui.app.countdown_changed(&next));
    ui.app.observe(&next).unwrap();
    ui.render(&mut frame).unwrap();
    assert!(!ui.app.countdown_changed(&next));
    assert!(frame[..420 * SIDE] == before[..420 * SIDE]);
    assert!((430..466).any(|y| {
        let timer = y * SIDE + 460..y * SIDE + 690;
        frame[timer.clone()] != before[timer]
    }));
    assert_eq!(ui.app.station.values[2].value, Some(750.));
    assert_eq!(ui.app.station.values[1].remaining_ms, Some(249_000));
    assert!(ui.app.station.values[1].value.is_none());
    ui.app.observe(&reset(0)).unwrap();
    assert_eq!(ui.app.station.values[1].value, Some(300.));
    assert_eq!(ui.app.station.values[2].value, Some(750.));
}

#[test]
fn preparing_icon_tracks_the_card_and_only_wakes_visible_sensors() {
    let mut ui = Preview::new().unwrap();
    // The pixel bounds below depend on the width of the Russian label.
    ui.app.screen.prefs.locale = Locale::Ru;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let data = json!({"version":1,"now_ms":0,"sensors":{
        "tvoc":{"status":"initializing","remaining_ms":720_000},
        "humidity":{"status":"preparing","remaining_ms":12_000},
        "co2":{"status":"collecting","value":750}
    }});
    ui.app.observe(&data).unwrap();
    ui.render(&mut frame).unwrap();
    let first = frame.clone();
    assert_eq!(
        ui.egui.preparation_interval(&ui.app),
        Some(Duration::from_millis(50))
    );
    assert!(
        ui.app.station.values[3].value.is_none() && ui.app.station.values[3].display.is_empty()
    );
    ui.app.tick_ui(Duration::from_millis(500));
    ui.render(&mut frame).unwrap();
    let mut changed = 0;
    for (i, (a, b)) in frame.iter().zip(&first).enumerate() {
        if a != b {
            assert!((204..236).contains(&(i % SIDE)) && (432..464).contains(&(i / SIDE)));
            changed += 1;
        }
    }
    assert!(changed > 10);
    ui.app.tick_ui(Duration::from_secs(2));
    ui.render(&mut frame).unwrap();
    assert!(frame == first);
    ui.app.navigation.motion.drag = Some(0.25);
    ui.render(&mut frame).unwrap();
    for row in 430..SIDE {
        let start = row * SIDE;
        assert!(
            frame[start..start + 540] == first[start + 180..start + SIDE],
            "row {row}"
        );
    }
    ui.app.navigation.motion.drag = None;
    for mode in [Mode::Saver, Mode::Off] {
        ui.app.screen.mode = mode;
        assert_eq!(ui.egui.preparation_interval(&ui.app), None);
    }
    ui.app.screen.mode = Mode::Active;
    for page in [Page::Quick, Page::Menu, Page::Summary] {
        ui.app.navigation.page = page;
        assert_eq!(ui.egui.preparation_interval(&ui.app), None);
    }
    ui.app.navigation.page = Page::Sensors;
    ui.app.power = Power::Menu;
    assert_eq!(ui.egui.preparation_interval(&ui.app), None);
    ui.app.power = Power::Closed;
    ui.app.navigation.selected = 3;
    ui.render(&mut frame).unwrap();
    assert_eq!(ui.egui.preparation_interval(&ui.app), None);
    ui.app.navigation.selected = 2;
    for status in [
        "collecting",
        "disabled",
        "stale",
        "abnormal",
        "initializing",
    ] {
        let mut next = data.clone();
        next["sensors"]["humidity"] = json!({"status":status,"value":45});
        ui.app.observe(&next).unwrap();
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.egui.preparation_interval(&ui.app), None);
    }
}

#[test]
fn the_power_warning_leaves_the_way_it_entered() {
    let mut ui = Preview::new().unwrap();
    ui.app.tick_ui(Duration::from_secs(1));
    ui.app.update_supply("Discharging");
    sample(&mut ui, "initializing", 14_400_000);
    assert!(ui.app.navigation.motion.transition().is_some_and(|t| !t.2));
    let button = crate::app::tvoc::OK.center();
    ui.app
        .input_at(Pointer::Down(button.into()), Duration::from_secs(2));
    ui.app
        .input_at(Pointer::Up(button.into()), Duration::from_secs(2));
    assert!(!ui.app.tvoc_modal());
    assert!(ui.app.navigation.motion.transition().is_some_and(|t| t.2));
}
