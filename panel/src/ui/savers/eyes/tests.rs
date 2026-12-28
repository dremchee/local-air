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
fn clock_stays_centered_with_or_without_weather() {
    let mut ui = Preview::new().unwrap();
    let mut state = crate::app::forecast::tests::state();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.mode = screen::Mode::Saver;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    for h24 in [true, false] {
        ui.app.screen.prefs.clock.h24 = h24;
        state["forecast"]["status"] = "ready".into();
        ui.app.observe(&state).unwrap();
        ui.render(&mut frame).unwrap();
        let header = frame[..150 * SIDE].to_vec();
        let lit = |pixel: &Pixel| pixel[0] > 64;
        assert!(header
            .as_chunks::<SIDE>()
            .0
            .iter()
            .any(|row| row[..220].iter().any(lit)));
        state["forecast"]["status"] = "offline".into();
        ui.app.observe(&state).unwrap();
        ui.render(&mut frame).unwrap();
        let mut clock = (0..SIDE).filter(|&x| {
            frame[..header.len()]
                .as_chunks::<SIDE>()
                .0
                .iter()
                .any(|row| lit(&row[x]))
        });
        let center = (clock.next().unwrap() + clock.next_back().unwrap()) / 2;
        assert!(center.abs_diff(SIDE / 2) <= 5, "clock center {center}");
        for (before, after) in header
            .as_chunks::<SIDE>()
            .0
            .iter()
            .zip(frame.as_chunks::<SIDE>().0)
        {
            assert!(!after[..220].iter().any(lit));
            assert_eq!(before[220..], after[220..]);
        }
    }
}

#[test]
fn header_fades_the_gaps_without_darkening_unlit_tiles() {
    let mut ui = Preview::new().unwrap();
    ui.app
        .observe(&crate::app::forecast::tests::state())
        .unwrap();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.mode = screen::Mode::Saver;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    for size in screen::options::GridSize::ALL {
        ui.app.screen.prefs.saver_options.grid = size;
        ui.render(&mut frame).unwrap();
        // Sample the left margin, clear of the weather and the moving eyes.
        let pitch = SIDE / size.cells();
        let middle = pitch / 2;
        let row = |y: usize| y / pitch * pitch + middle;
        let gap = |y| frame[row(y) * SIDE][0];
        let tile = |y| frame[row(y) * SIDE + middle];
        assert_eq!(frame[middle * SIDE], tile(247));
        assert_eq!(tile(157), tile(247));
        assert!(gap(7) > gap(157) && gap(157) > gap(247));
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
    // Only the unlit matrix is visible in the empty header.
    let top = &pixels[..150 * SIDE];
    assert!(top.iter().all(|p| p[..3].iter().all(|&v| v <= 15)));
    assert!(top.iter().any(|p| p[0] == 15));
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
fn tvoc_keeps_eye_heights_close_even_mid_blink() {
    let mut ui = Preview::new().unwrap();
    let mut state = crate::app::forecast::tests::state();
    state["sensors"] = serde_json::json!({"tvoc":{"status":"collecting","value":1500}});
    ui.app.observe(&state).unwrap();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.mode = screen::Mode::Saver;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    for ms in [0, 950] {
        ui.app.tick_ui(Duration::from_millis(ms));
        ui.render(&mut frame).unwrap();
        // At these two phases the eyes lie on opposite sides of the midpoint.
        let height = |columns: std::ops::Range<usize>| {
            frame[150 * SIDE..]
                .chunks_exact(SIDE)
                .filter(|row| row[columns.clone()].iter().any(|pixel| pixel[0] > 128))
                .count()
        };
        let left = height(0..SIDE / 2);
        let right = height(SIDE / 2..SIDE);
        assert!(
            right > 0 && left.abs_diff(right) <= 30,
            "{ms} ms: {left} vs {right}"
        );
    }
}

#[test]
fn sensor_expressions_follow_valid_readings_and_respect_the_pm_scale() {
    let mut face = Face::default();
    let mut readings = [None; 5];
    readings[CO2] = Some(3000.);
    readings[PM25] = Some(35.);
    readings[TVOC] = Some(1250.);
    face.update(Duration::ZERO, readings, true, None, &Default::default());
    assert_eq!((face.tired, face.squint, face.wary), (1., 0., 1.));
    face.update(
        Duration::from_secs(1),
        readings,
        false,
        None,
        &Default::default(),
    );
    assert!(face.squint > 0.3);
    face.update(
        Duration::from_secs(3),
        [None; 5],
        false,
        None,
        &Default::default(),
    );
    assert!(face.tired.max(face.wary).max(face.squint) < 0.01);
    readings[CO2] = Some(900.);
    face.update(
        Duration::from_secs(4),
        readings,
        false,
        None,
        &Default::default(),
    );
    assert!(face.greeting.is_none());
    readings[CO2] = Some(1500.);
    face.update(
        Duration::from_secs(5),
        readings,
        false,
        None,
        &Default::default(),
    );
    readings[CO2] = Some(900.);
    face.update(
        Duration::from_secs(6),
        readings,
        false,
        None,
        &Default::default(),
    );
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

#[test]
fn sleep_is_relative_to_entry_and_a_shadow_starts_another_minute() {
    let mut face = Face::default();
    let start = Duration::from_secs(180);
    let at = |seconds| start + Duration::from_secs(seconds);
    for (sec, sleep, header) in [
        (0, 0., 1.),
        (7, 0., 0.),
        (58, 0., 0.),
        (59, 0.5, 0.),
        (60, 1., 0.),
    ] {
        face.update(at(sec), [None; 5], false, None, &Default::default());
        assert_eq!(face.activity.sleep(), sleep);
        assert_eq!(face.activity.header(start, at(sec)), header);
    }
    for i in 0..6 {
        let now = at(61) + SAMPLE * i;
        face.poll_light(now, || Some(if i < 3 { 10 } else { 3 }));
        face.update(now, [None; 5], false, None, &Default::default());
    }
    for (sec, sleep, header) in [(63, 0., 1.), (69, 0., 0.), (120, 0., 0.), (122, 1., 0.)] {
        face.update(at(sec), [None; 5], false, None, &Default::default());
        assert_eq!(face.activity.sleep(), sleep);
        assert_eq!(face.activity.header(start, at(sec)), header);
    }
}

#[test]
fn glances_follow_changes_without_replaying_noise_or_missing_samples() {
    use air_offsets::{HUMIDITY, TEMPERATURE};
    let t = Duration::from_secs;
    for (i, delta) in [
        (CO2, 300.),
        (PM25, 15.),
        (TVOC, 150.),
        (HUMIDITY, 8.),
        (TEMPERATURE, 2.),
    ] {
        let mut activity = Activity::default();
        let mut readings = [None; 5];
        for (sec, value) in [
            (0, Some(0.)),
            (1, None),
            (2, Some(delta)),
            (3, Some(delta + 1.)),
        ] {
            readings[i] = value;
            activity.observe(t(sec), readings, None);
            assert!(activity.glance(t(sec)).is_none());
        }
        readings[i] = Some(delta * 2.);
        activity.observe(t(4), readings, None);
        assert_eq!(activity.glance(t(5)), Some((Change::Room(i), 1.)));
        readings[i] = Some(0.);
        for sec in [10, 25] {
            activity.observe(t(sec), readings, None);
            assert!(activity.glance(t(sec)).is_none());
        }
    }
    let mut activity = Activity::default();
    for (sec, weather) in [
        (0, Some((Sky::Sun, 10))),
        (1, None),
        (2, Some((Sky::Sun, 12))),
    ] {
        activity.observe(t(sec), [None; 5], weather);
        assert!(activity.glance(t(sec)).is_none());
    }
    for (sec, sky) in [(3, Sky::Snow), (23, Sky::Snow)] {
        activity.observe(
            t(sec),
            [None; 5],
            Some((sky, if sec == 3 { 12 } else { 9 })),
        );
        assert_eq!(activity.glance(t(sec + 1)), Some((Change::Weather, 1.)));
    }
}

#[test]
fn header_keeps_weather_clock_and_available_co2_even_during_sleep() {
    let mut ui = Preview::new().unwrap();
    let mut state = crate::app::forecast::tests::state();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.mode = screen::Mode::Saver;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let lit = |frame: &[Pixel]| {
        frame[..150 * SIDE]
            .as_chunks::<SIDE>()
            .0
            .iter()
            .any(|row| row[510..].iter().any(|pixel| pixel[0] > 64))
    };
    ui.app.observe(&state).unwrap();
    ui.render(&mut pixels).unwrap();
    assert!(!lit(&pixels));
    state["sensors"]["co2"] = serde_json::json!({"status":"collecting","value":747});
    ui.app.observe(&state).unwrap();
    for hidden in [false, true, false] {
        ui.app.screen.prefs.hidden_cards[CO2] = hidden;
        ui.render(&mut pixels).unwrap();
        assert_eq!(lit(&pixels), !hidden);
    }
    // Compare the digits only. The unit can have descenders.
    let digit_bounds = |columns: std::ops::Range<usize>| {
        let mut rows = (0..150).filter(|&y| columns.clone().any(|x| pixels[y * SIDE + x][0] > 64));
        (rows.next().unwrap(), rows.next_back().unwrap())
    };
    let (top, bottom) = digit_bounds(88..136);
    let (start, end) = digit_bounds(558..616);
    assert!(top.abs_diff(start) <= 1 && bottom.abs_diff(end) <= 1);
    let top = pixels[..150 * SIDE].to_owned();
    for seconds in [8, 61] {
        ui.app.tick_ui(Duration::from_secs(seconds));
        ui.render(&mut pixels).unwrap();
        assert!(pixels[..top.len()] == top);
    }
    ui.app.screen.prefs.saver_options.reading = None;
    ui.render(&mut pixels).unwrap();
    assert!(!lit(&pixels));
}

#[test]
fn eyes_and_sleep_marks_center_only_when_the_last_header_item_disappears() {
    use screen::options::Clock;
    let mut ui = Preview::new().unwrap();
    let mut state = crate::app::forecast::tests::state();
    state["sensors"]["co2"] = serde_json::json!({"status":"collecting","value":747});
    ui.app.observe(&state).unwrap();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.mode = screen::Mode::Saver;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    for seconds in [0, 61] {
        ui.app.tick_ui(Duration::from_secs(seconds));
        let mut render = |clock, weather, reading| {
            let options = &mut ui.app.screen.prefs.saver_options;
            options.clock = clock;
            options.weather = weather;
            options.reading = reading;
            ui.render(&mut frame).unwrap();
            let header = frame[..150 * SIDE].iter().any(|pixel| pixel[0] > 64);
            let rows = frame[150 * SIDE..]
                .as_chunks::<SIDE>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, row)| row.iter().any(|pixel| pixel[0] > 64))
                .map(|(y, _)| y)
                .collect::<Vec<_>>();
            (header, rows)
        };
        let (header, center) = render(Clock::Never, false, None);
        assert!(!header && !center.is_empty());
        let lower: Vec<_> = center.iter().map(|y| y + 60).collect();
        for args in [
            (Clock::Always, false, None),
            (Clock::Never, true, None),
            (Clock::Never, false, Some(CO2)),
            (Clock::Always, true, Some(CO2)),
        ] {
            let (header, rows) = render(args.0, args.1, args.2);
            assert!(header);
            assert_eq!(rows, lower);
        }
        let (header, rows) = render(Clock::Never, false, Some(TVOC));
        assert!(!header);
        assert_eq!(rows, center);
    }
}

#[test]
fn disabling_reactions_keeps_the_weather_visible_and_skips_light_samples() {
    use screen::options::Sleep;
    let mut ui = Preview::new().unwrap();
    let mut state = crate::app::forecast::tests::state();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.mode = screen::Mode::Saver;
    let o = &mut ui.app.screen.prefs.saver_options;
    o.changes = false;
    o.shadow = false;
    o.sleep = Sleep::Never;
    for (sec, value) in [(0, 10), (310, 210)] {
        let now = Duration::from_secs(sec);
        state["sensors"]["pm25"]["value"] = value.into();
        ui.app.observe(&state).unwrap();
        ui.app.tick_ui(now);
        ui.egui.update_saver_motion(&ui.app);
        ui.egui
            .poll_eyes_light(&ui.app, now, || panic!("shadow detection is off"));
        let face = &ui.egui.saver_motion.eyes;
        assert!(face.weather.is_some());
        assert_eq!(face.activity.sleep(), 0.);
        assert!(face.activity.glance(now).is_none());
        assert_eq!(face.squint, 0.);
    }
}

#[test]
fn each_reading_has_an_icon_clear_of_the_clock_and_value() {
    let mut ui = Preview::new().unwrap();
    let mut state = crate::app::forecast::tests::state();
    for (key, value) in KEYS.into_iter().zip([999., 3000., 5000., 100., -20.5]) {
        state["sensors"][key] = serde_json::json!({"status":"collecting","value":value});
    }
    ui.app.observe(&state).unwrap();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.mode = screen::Mode::Saver;
    ui.app.screen.prefs.clock.h24 = false;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let lit = |x: std::ops::Range<usize>, pixels: &[Pixel]| {
        pixels[..SIDE * 130].chunks_exact(SIDE).any(|row| {
            row[x.clone()]
                .iter()
                .any(|px| px[..3].iter().any(|&v| v > 64))
        })
    };
    for i in 0..SENSORS.len() {
        ui.app.screen.prefs.saver_options.reading = Some(i);
        ui.render(&mut frame).unwrap();
        assert!(lit(504..550, &frame), "icon for {}", KEYS[i]);
        assert!(!lit(495..503, &frame));
        assert!(!lit(550..555, &frame));
        assert!(lit(560..700, &frame));
        assert!(!lit(700..SIDE, &frame));
    }
}

#[test]
fn full_clock_waits_for_quiet_sleep_and_yields_to_glances_and_shadows() {
    let mut face = Face::default();
    let mut values = [None; 5];
    let mut step = |ms, co2| {
        values[CO2] = Some(co2);
        face.update(
            Duration::from_millis(ms),
            values,
            false,
            None,
            &Default::default(),
        );
        face.activity.clock_mix
    };
    assert_eq!(step(0, 750.), 0.);
    assert_eq!(step(75_000, 750.), 0.);
    assert_eq!(step(75_500, 750.), 0.5);
    assert_eq!(step(76_000, 750.), 1.);
    assert!(step(76_100, 1200.) < 1.);
    assert_eq!(step(76_500, 1200.), 0.);
    assert_eq!(step(97_100, 1200.), 0.);
    assert_eq!(step(98_100, 1200.), 1.);
    for i in 0..8 {
        let now = Duration::from_secs(99) + SAMPLE * i;
        face.poll_light(now, || Some(if i < 3 { 10 } else { 3 }));
        face.update(now, values, false, None, &Default::default());
    }
    assert_eq!(face.activity.clock_mix, 0.);
    assert_eq!(face.activity.sleep(), 0.);
}

#[test]
fn only_an_always_visible_clock_takes_over_and_the_date_is_optional() {
    use screen::options::{Clock, Sleep};
    for size in screen::options::GridSize::ALL {
        let pitch = SIDE / size.cells();
        let mut ui = Preview::new().unwrap();
        ui.app
            .observe(&crate::app::forecast::tests::state())
            .unwrap();
        ui.app.screen.prefs.select_saver(screen::EYES);
        ui.app.screen.prefs.saver_options.grid = size;
        ui.app.screen.mode = screen::Mode::Saver;
        let mut frame = vec![[0; 4]; SIDE * SIDE];
        ui.render(&mut frame).unwrap();
        for (sec, clock, available, date, sleep, full) in [
            (61, Clock::Always, true, true, Sleep::One, false),
            (77, Clock::Always, true, true, Sleep::One, true),
            (78, Clock::Always, true, false, Sleep::One, true),
            (79, Clock::Wake, true, true, Sleep::One, false),
            (80, Clock::Never, true, true, Sleep::One, false),
            (81, Clock::Always, false, true, Sleep::One, false),
            (82, Clock::Always, true, true, Sleep::Never, false),
        ] {
            let options = &mut ui.app.screen.prefs.saver_options;
            options.clock = clock;
            options.date = date;
            options.sleep = sleep;
            ui.app.screen.clock_unavailable = !available;
            ui.app.tick_ui(Duration::from_secs(sec));
            ui.render(&mut frame).unwrap();
            let lit = |y: std::ops::Range<usize>, x: std::ops::Range<usize>| {
                y.into_iter().any(|row| {
                    frame[row * SIDE + x.start..row * SIDE + x.end]
                        .iter()
                        .any(|p| p[0] > 80)
                })
            };
            // At 12:00 the narrow leading digit puts the colon two cells left of center.
            let top = SIDE / 2 - (if date { 10 } else { 8 }) * pitch;
            let colon_row = |row: usize| {
                lit(
                    top + row * pitch..top + (row + 1) * pitch,
                    SIDE / 2 - 3 * pitch..SIDE / 2 - pitch,
                )
            };
            let colon = colon_row(4) && !colon_row(7) && colon_row(10);
            assert_eq!(colon, full, "colon at {sec}");
            assert_eq!(lit(480..540, 300..420), full && date, "date at {sec}");
            assert_eq!(
                lit(113..143, 300..420),
                !full && available && clock == Clock::Always && date,
                "header at {sec}"
            );
        }
    }
}

#[test]
fn full_clock_delay_starts_at_sleep_and_never_keeps_the_small_clock() {
    use screen::options::{FullClockDelay, Sleep};
    let mut ui = Preview::new().unwrap();
    ui.app
        .observe(&crate::app::forecast::tests::state())
        .unwrap();
    ui.app.screen.prefs.select_saver(screen::EYES);
    ui.app.screen.mode = screen::Mode::Saver;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let options = &mut ui.app.screen.prefs.saver_options;
    options.sleep = Sleep::Two;
    options.full_clock_delay = FullClockDelay::ThirtySeconds;
    for (ms, mix) in [
        (0, 0.),
        (136_000, 0.),
        (150_000, 0.),
        (150_500, 0.5),
        (151_000, 1.),
    ] {
        ui.app.tick_ui(Duration::from_millis(ms));
        ui.render(&mut frame).unwrap();
        assert_eq!(ui.egui.saver_motion.eyes.activity.clock_mix, mix);
    }
    ui.app.screen.prefs.saver_options.full_clock_delay = FullClockDelay::Never;
    ui.app.tick_ui(Duration::from_secs(600));
    ui.render(&mut frame).unwrap();
    let face = &ui.egui.saver_motion.eyes;
    assert_eq!(face.activity.sleep(), 1.);
    assert_eq!(face.activity.clock_mix, 0.);
    let clock_pixels = |pixels: &[Pixel]| {
        pixels[..SIDE * 108]
            .as_chunks::<SIDE>()
            .0
            .iter()
            .flat_map(|row| row[240..480].iter().copied())
            .collect::<Vec<_>>()
    };
    let clock = clock_pixels(&frame);
    assert!(clock.iter().any(|p| p[0] > 128));
    ui.app.screen.prefs.saver_options.date = true;
    ui.render(&mut frame).unwrap();
    assert!(
        clock_pixels(&frame) == clock,
        "date must not shift the time"
    );
}
