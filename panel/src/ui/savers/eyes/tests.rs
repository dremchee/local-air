use super::*;
use light::SAMPLE;

#[test]
fn shadow_needs_three_consecutive_dips_against_a_recent_peak() {
    let mut shadow = Shadow::default();
    for (i, lux) in [7, 6, 7, 4, 4, 6, 4, 4, 4, 4, 4].into_iter().enumerate() {
        let now = SAMPLE * i as u32;
        assert_eq!(
            shadow.poll(now, || Some(lux)),
            (i == 8).then_some(Reaction::Wink)
        );
        assert!(shadow
            .poll(now + SAMPLE / 2, || panic!("oversampling"))
            .is_none());
    }
    for i in 11..40 {
        assert!(shadow.poll(SAMPLE * i, || Some(4)).is_none());
    }
    for (i, lux) in [100, 97, 98, 97].into_iter().enumerate() {
        assert!(shadow
            .poll(SAMPLE * (40 + i as u32), || Some(lux))
            .is_none());
    }
}

#[test]
fn missing_samples_and_pauses_invalidate_the_baseline() {
    let mut shadow = Shadow::default();
    for (i, lux) in [
        Some(7),
        Some(7),
        Some(7),
        Some(4),
        Some(4),
        None,
        Some(4),
        Some(4),
        Some(4),
        Some(7),
        Some(7),
        Some(7),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(shadow.poll(SAMPLE * i as u32, || lux).is_none());
    }
    for i in 16..20 {
        assert!(shadow.poll(SAMPLE * i, || Some(4)).is_none());
    }
}

#[test]
fn eyes_animate_without_wall_clock_and_stop_on_exit() {
    let mut ui = Preview::new().unwrap();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.prefs.automatic = false;
    ui.app.screen.clock_unavailable = true;
    ui.egui
        .poll_eyes_light(&ui.app, Duration::ZERO, || panic!("active"));
    ui.app.screen.mode = screen::Mode::Saver;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.render(&mut pixels).unwrap();
    assert!(ui.egui.saver_animating(&ui.app));
    let initial = pixels.clone();
    for (i, lux) in [7, 7, 7, 4, 4, 4].into_iter().enumerate() {
        let now = SAMPLE * i as u32;
        ui.app.tick_ui(now);
        ui.egui.poll_eyes_light(&ui.app, now, || Some(lux));
    }
    assert_eq!(ui.egui.saver_motion.eyes.greeting, Some(SAMPLE * 5));
    assert_eq!(ui.egui.eyes_light_status(&ui.app), Some((7, 0, 1)));
    ui.app.tick_ui(Duration::from_millis(1500));
    ui.render(&mut pixels).unwrap();
    assert_ne!(pixels, initial);
    assert!(pixels.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
    assert!(pixels.iter().any(|p| p[0] == 255));
    ui.app.screen.mode = screen::Mode::Off;
    ui.egui
        .poll_eyes_light(&ui.app, Duration::from_secs(2), || panic!("off"));
    ui.render(&mut pixels).unwrap();
    assert!(!ui.egui.saver_animating(&ui.app));
    assert_eq!(ui.egui.eyes_light_status(&ui.app), None);
    assert!(ui.egui.saver_motion.eyes.greeting.is_none());
}

#[test]
fn sensor_expressions_follow_valid_readings_and_respect_the_pm_scale() {
    let mut face = Face::default();
    let mut readings = [None; 5];
    readings[CO2] = Some(3000.);
    readings[PM25] = Some(35.);
    readings[TVOC] = Some(1250.);
    face.update(Duration::ZERO, readings, true);
    assert_eq!((face.tired, face.squint, face.wary), (1., 0., 1.));
    face.update(Duration::from_secs(1), readings, false);
    assert!(face.squint > 0.3);
    face.update(Duration::from_secs(3), [None; 5], false);
    assert!(face.tired.max(face.wary).max(face.squint) < 0.01);
    readings[CO2] = Some(900.);
    face.update(Duration::from_secs(4), readings, false);
    assert!(face.greeting.is_none());
    readings[CO2] = Some(1500.);
    face.update(Duration::from_secs(5), readings, false);
    readings[CO2] = Some(900.);
    face.update(Duration::from_secs(6), readings, false);
    face.greet(Duration::from_secs(7));
    assert_eq!(face.greeting, Some(Duration::from_secs(6)));
}

#[test]
fn adapts_to_room_light_and_rejects_spikes_and_flicker() {
    for (ambient, dip, expected) in [
        (5, 4, (1, 0)),
        (5, 3, (0, 1)),
        (2, 1, (0, 0)),
        (100, 98, (0, 0)),
        (100, 85, (1, 0)),
        (100, 75, (0, 1)),
    ] {
        let mut face = Face::default();
        for i in 0..70 {
            let value = match i {
                5 | 6 => 400,
                12 | 13 => dip,
                20.. => dip,
                _ => ambient,
            };
            face.poll_light(SAMPLE * i, || Some(value));
        }
        assert_eq!(
            (face.light_focuses, face.light_winks),
            expected,
            "{ambient} to {dip}"
        );
        assert_eq!(face.shadow.baseline, Some(dip));
    }
}

#[test]
fn gradual_shadow_can_deepen_from_focus_to_a_single_wink() {
    let mut face = Face::default();
    for i in 0..40 {
        let lux = match i {
            0..=5 => 5,
            6..=18 => 4,
            24..=26 => 5,
            _ => 3,
        };
        face.poll_light(SAMPLE * i, || Some(lux));
        if i == 12 {
            assert_eq!(face.focus, Some(SAMPLE * 12));
        }
    }
    assert_eq!(face.greeting, Some(SAMPLE * 21));
    assert!(face.focus.is_none());
    assert_eq!((face.light_focuses, face.light_winks), (1, 1));
}
