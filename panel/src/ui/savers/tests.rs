use super::*;
use serde_json::json;
use std::time::Duration as D;

#[test]
fn cached_flip_matches_fresh_face_through_midnight_and_live_samples() {
    let mut cached = Preview::new().unwrap();
    let mut fresh = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut reference = frame.clone();
    for kind in [1, 2] {
        for (ms, ppm) in [
            (0, 811),
            (100, 811),
            (175, 812),
            (300, 1200),
            (440, 1200),
            (520, 1200),
        ] {
            let sample = json!({
                "version": 1, "now_ms": if ms == 0 { 86_399_000 } else { 86_400_000 },
                "sensors": {"co2": {"status": "collecting", "value": ppm}}
            });
            for ui in [&mut cached, &mut fresh] {
                ui.app.observe(&sample).unwrap();
                ui.app.screen.mode = screen::Mode::Saver;
                ui.app.screen.prefs.saver = kind;
                ui.app.screen.prefs.clock.offset_min = 0;
                ui.app.screen.seconds = if ms == 0 { 86399 } else { 0 };
                ui.app.navigation.motion.now = D::from_millis(ms);
            }
            fresh.egui.layer = None;
            cached.render(&mut frame).unwrap();
            fresh.render(&mut reference).unwrap();
            assert!(frame == reference, "saver={kind} ms={ms}");
            assert_eq!(
                cached.egui.saver_motion.flaps.iter().all(Flap::moving),
                (100..510).contains(&ms)
            );
        }
    }
}

#[test]
fn cold_state_shows_readings_without_a_clock_and_recovers() {
    let mut ui = Preview::new().unwrap();
    let mut state = json!({
        "version": 1,
        "simulated": false,
        "clock_available": false,
        "clock_trusted": false,
        "now_ms": 0,
        "sensors": {"co2": {"status": "collecting", "value": 812.0}}
    });
    ui.app.observe(&state).unwrap();
    assert_eq!(ui.egui.header_clock(&ui.app), crate::datetime::NO_CLOCK);
    assert_eq!(ui.app.station.values[2].display, "812");
    assert!(ui.egui.display_time(&ui.app).is_none());
    ui.app.navigation.page = Page::History;
    assert!(ui.app.history_request().is_none());
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    ui.app.screen.mode = screen::Mode::Saver;
    for saver in [0, 1, 2] {
        ui.app.screen.prefs.saver = saver;
        ui.render(&mut pixels).unwrap();
        assert!(ui.egui.saver_motion.date.is_none());
    }

    state["clock_available"] = true.into();
    state["clock_trusted"] = true.into();
    state["now_ms"] = 1_797_336_000_000_i64.into();
    ui.app.observe(&state).unwrap();
    assert_ne!(ui.egui.header_clock(&ui.app), crate::datetime::NO_CLOCK);
    assert!(ui.egui.display_time(&ui.app).is_some());
    assert!(ui.app.history_request().is_some());
}
#[test]
fn sample_scheduling_tracks_corrected_color_and_actual_clock_mode() {
    let mut ui = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let sample = |ppm, status, corrected| {
        serde_json::json!({
            "version":1,"now_ms":1500000000,"offsets_applied":corrected,
            "sensors":{"co2":{"status":status,"value":ppm}}
        })
    };
    ui.app.screen.mode = screen::Mode::Saver;
    ui.app.screen.prefs.saver = 1;
    ui.app.observe(&sample(998., "collecting", false)).unwrap();
    assert!(ui.egui.sample_needs_frame(&ui.app));
    ui.render(&mut frame).unwrap();
    ui.app.observe(&sample(1000., "collecting", false)).unwrap();
    assert!(!ui.egui.sample_needs_frame(&ui.app));
    let stable = frame.clone();
    ui.render(&mut frame).unwrap();
    assert!(stable == frame);
    let mut offsets = serde_json::to_value(ui.app.screen.prefs.offsets).unwrap();
    offsets[2]["milli"] = serde_json::json!(1000);
    ui.app.screen.prefs.offsets = serde_json::from_value(offsets).unwrap();
    assert!(ui.egui.sample_needs_frame(&ui.app));
    ui.render(&mut frame).unwrap();
    assert!(ui.egui.saver_animating(&ui.app));
    assert!(!ui.egui.sample_needs_frame(&ui.app));
    ui.app.observe(&sample(1000., "collecting", true)).unwrap();
    assert!(ui.egui.sample_needs_frame(&ui.app));
    ui.app.observe(&sample(1001., "stale", true)).unwrap();
    assert!(ui.egui.sample_needs_frame(&ui.app));
    ui.render(&mut frame).unwrap();
    ui.app.observe(&sample(1001., "collecting", false)).unwrap();
    assert!(ui.egui.sample_needs_frame(&ui.app));
    ui.render(&mut frame).unwrap();
    ui.app.screen.unix += 86400;
    assert!(ui.egui.sample_needs_frame(&ui.app));
    ui.app.screen.unix -= 86400;
    for kind in [0, 2] {
        ui.app.screen.prefs.saver = kind;
        assert!(ui.egui.sample_needs_frame(&ui.app));
    }
    ui.app.screen.mode = screen::Mode::Off;
    assert!(!ui.egui.sample_needs_frame(&ui.app));
    ui.app.screen.wake(D::from_secs(10));
    assert!(ui.egui.sample_needs_frame(&ui.app));
}
#[test]
fn all_clocks_share_the_demo_weather_and_clear_it_when_unavailable() {
    let mut ui = Preview::new().unwrap();
    let ready = crate::app::forecast::tests::state();
    let mut offline = ready.clone();
    offline["forecast"]["status"] = json!("offline");
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.screen.mode = screen::Mode::Saver;
    for kind in [0, 1, 2, screen::EYES] {
        ui.app.screen.prefs.select_saver(kind);
        ui.app.observe(&ready).unwrap();
        let weather = ui.egui.outside(&ui.app).unwrap();
        assert_eq!(weather.temp, "-6°");
        assert_eq!(weather.aqi, Some(43));
        assert!(ui.app.outdoor_key().is_none());
        ui.render(&mut frame).unwrap();
        let header = frame[..175 * SIDE].to_vec();
        ui.app.observe(&offline).unwrap();
        assert!(ui.egui.outside(&ui.app).is_none());
        ui.render(&mut frame).unwrap();
        assert!(frame[..175 * SIDE] != header, "saver={kind}");
    }
    ui.app.observe(&ready).unwrap();
    ui.app.screen.prefs.location = crate::location::Selection::from_key("America/New_York");
    assert!(ui.egui.outside(&ui.app).is_none());
    ui.app.screen.prefs.location = Default::default();
    ui.app.sync_display_time(None);
    assert!(ui.egui.outside(&ui.app).is_none());
}

#[test]
fn clock_demo_matches_a_live_frame_without_relabeling_history_or_requesting_a_feed() {
    use crate::{datetime::Clock, location::Selection};
    const BASE: i64 = 1_797_411_600;
    let mut demo = Preview::new().unwrap();
    let mut live = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut reference = pixels.clone();
    for (elapsed, zone, correction, time) in [
        (0, "Europe/Moscow", 0, "12:00 PM"),
        (43199, "Europe/Moscow", 0, "11:59 PM"),
        (43200, "Europe/Moscow", 0, "12:00 AM"),
        (43260, "America/New_York", 60, "04:02 PM"),
        (43260, "Asia/Katmandu", 0, "02:46 AM"),
    ] {
        let stamp = BASE + elapsed;
        let clock = Clock::from_vendor(&format!(
            "is_24h=false\n[datetime]\nis_automatically=0\ntimezone={zone}"
        ));
        for ui in [&mut demo, &mut live] {
            ui.app.screen.prefs.clock = clock;
            ui.app.screen.prefs.correction = correction;
            ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
        }
        demo.app.observe(&json!({"version":1,"simulated":true,"now_ms":elapsed * 1000,
                "sensors":{},"forecast":{"source":"moscow_demo_v1","clock_s":stamp,"status":"offline"}})).unwrap();
        live.app
            .observe(&json!({"version":1,"simulated":false,"now_ms":stamp * 1000,"sensors":{}}))
            .unwrap();
        live.app.screen.seconds = clock.seconds_since_midnight(stamp + correction);
        assert_eq!(demo.egui.header_clock(&demo.app), time);
        assert_eq!(
            demo.egui.header_clock(&demo.app),
            live.egui.header_clock(&live.app)
        );
        assert_eq!(
            demo.egui.display_time(&demo.app),
            live.egui.display_time(&live.app)
        );
        assert_eq!(demo.app.history_quarter(), elapsed / 900);
        assert!(demo.app.outdoor_key().is_none());
        for kind in [0, 1, 2, screen::EYES] {
            for ui in [&mut demo, &mut live] {
                ui.app.screen.mode = screen::Mode::Saver;
                ui.app.screen.prefs.select_saver(kind);
            }
            demo.render(&mut pixels).unwrap();
            live.render(&mut reference).unwrap();
            assert!(pixels == reference, "saver={kind} {time}");
        }
    }
}

#[test]
fn clock_replay_keeps_minute_deadlines_and_discarded_dates_off_the_face() {
    let mut ui = Preview::new().unwrap();
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.app.screen.mode = screen::Mode::Saver;
    ui.app.screen.prefs.saver = 1;
    ui.app.screen.prefs.night = false;
    let mut sample = json!({"version":1,"simulated":true,"sensors":{},"now_ms":58_000,
            "forecast":{"source":"moscow_demo_v1","clock_s":1_797_411_658,"status":"offline"}});
    for sec in [58, 59, 60] {
        sample["now_ms"] = (sec * 1000).into();
        sample["forecast"]["clock_s"] = (1_797_411_600 + sec).into();
        ui.app.observe(&sample).unwrap();
        let s = &mut ui.app.screen;
        let tick = D::from_secs(sec as u64);
        let seconds = s.prefs.clock.seconds_since_midnight(s.unix);
        let due = s.tick(tick, seconds, true);
        assert_eq!(due || ui.egui.sample_needs_frame(&ui.app), sec != 59);
        ui.app.navigation.motion.now = tick;
        ui.render(&mut pixels).unwrap();
    }
    assert!(ui.egui.saver_animating(&ui.app));
    sample["clock_available"] = false.into();
    ui.app.observe(&sample).unwrap();
    assert!(ui.egui.sample_needs_frame(&ui.app));
    ui.render(&mut pixels).unwrap();
    assert!(!ui.egui.saver_animating(&ui.app));
    assert!(ui.egui.display_time(&ui.app).is_none());
    assert_eq!(ui.egui.header_clock(&ui.app), crate::datetime::NO_CLOCK);
    assert!(!ui.app.has_summary());
    sample["clock_available"] = true.into();
    sample["forecast"]["clock_s"] = 1_797_411_599.into();
    ui.app.observe(&sample).unwrap();
    assert!(!ui.app.has_summary());
    assert_eq!(ui.egui.header_clock(&ui.app), "00:01");
    assert_eq!(ui.egui.saver_seconds(&ui.app), 60);
}

#[test]
fn hour_format_and_rollover() {
    assert_eq!(flip_values(0, false), [12, 0]);
    assert_eq!(flip_values(0, true), [0, 0]);
    assert_eq!(flip_values(43200, false), [12, 0]);
    assert_eq!(flip_values(86399, false), [11, 59]);
    assert_eq!(flip_values(86399, true), [23, 59]);
}
#[test]
fn date_uses_user_offset_and_simulation_uses_utc() {
    let mut ui = Preview::new().unwrap();
    ui.app.screen.unix = 23 * 3600;
    ui.app.screen.prefs.clock.offset_min = 90;
    ui.app.station.now_ms = 23 * 3600 * 1000;
    assert_eq!(ui.egui.display_time(&ui.app).unwrap().day(), 2);
    ui.app.screen.prefs.clock.offset_min = 0;
    assert_eq!(ui.egui.display_time(&ui.app).unwrap().day(), 1);
    ui.app.screen.prefs.clock.offset_min = 90;
    ui.app.station.simulated = true;
    assert_eq!(ui.egui.display_time(&ui.app).unwrap().day(), 1);
}

#[test]
fn second_hand_reaches_midnight_clockwise() {
    let mut h = Hands::default();
    h.update(D::ZERO, 86399, true);
    h.update(D::from_secs(1), 0, false);
    h.update(D::from_millis(1050), 0, false);
    for (angle, prev) in h.turns.into_iter().zip(clock_turns(86399)) {
        assert!(angle > prev && angle < 1.);
    }
    h.update(D::from_millis(1100), 0, false);
    assert_eq!(h.turns, [0.; 3]);
    assert!(h.start.is_none());
}
#[test]
fn color_retarget_starts_at_current_tint() {
    let mut c = Tint::default();
    c.update(D::ZERO, Color32::RED, true);
    c.update(D::ZERO, Color32::BLUE, false);
    c.update(D::from_millis(500), Color32::GREEN, false);
    assert!((127..=128).contains(&c.current.r()));
    assert!((127..=128).contains(&c.current.b()));
    assert_eq!(c.current.g(), 0);
    c.update(D::from_millis(1500), Color32::GREEN, false);
    assert_eq!(c.current, Color32::GREEN);
    assert!(c.start.is_none());
}

#[test]
fn hidden_weather_and_sensor_changes_do_not_invalidate_the_flip_face() {
    let mut ui = Preview::new().unwrap();
    let mut state = crate::app::forecast::tests::state();
    ui.app.observe(&state).unwrap();
    ui.app.screen.mode = screen::Mode::Saver;
    ui.app.screen.prefs.select_saver(2);
    let options = &mut ui.app.screen.prefs.saver_options.flip;
    options.hide_weather = true;
    options.hidden[0] = true;
    ui.egui.update_saver_motion(&ui.app);
    let first = ui.egui.flip_face(&ui.app);
    assert!(first.outside.is_none());
    state["sensors"]["pm25"]["value"] = json!(5);
    state["forecast"]["status"] = json!("offline");
    ui.app.observe(&state).unwrap();
    ui.app.tick_ui(D::from_secs(1));
    ui.egui.update_saver_motion(&ui.app);
    assert!(first == ui.egui.flip_face(&ui.app));
    ui.app.screen.prefs.saver_options.flip.hidden[0] = false;
    assert!(first != ui.egui.flip_face(&ui.app));
}
