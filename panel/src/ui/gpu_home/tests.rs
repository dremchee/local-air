use super::*;
use crate::screen::EFFECTS;
use serde_json::json;

fn changed_pixels(a: &[Pixel], b: &[Pixel]) -> usize {
    a.iter()
        .zip(b)
        .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 16))
        .count()
}

#[test]
fn direct_home_tracks_swipes_and_updates_without_bitmaps() {
    let (mut ui, pixels) = gpu::capture();
    let mut reference = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut scratch = frame.clone();
    let mut initial = Vec::new();
    for (reading, effect, pos) in [
        (750, Effect::Slide, 0.),
        (750, Effect::Slide, 0.25),
        (750, Effect::Slide, -0.5),
        (750, Effect::Slide, 1.5),
        (750, Effect::Parallax, 0.5),
        (750, Effect::Cover, -0.5),
        (1800, Effect::Slide, 0.),
    ] {
        let state = json!({
            "version": 1,
            "now_ms": 1797340186700_i64,
            "sensors": {"co2": {"status": "collecting", "value": reading}}
        });
        for renderer in [&mut ui, &mut reference] {
            renderer.app.observe(&state).unwrap();
            renderer.app.sync_display_time(Some(1_797_411_600));
            renderer.app.screen.prefs.effect = effect;
            renderer.app.screen.prefs.wrap = true;
            renderer.app.navigation.motion.drag = Some(pos);
        }
        reference.render(&mut frame).unwrap();
        ui.render(&mut scratch).unwrap();
        assert!(ui.egui.gpu_active() && ui.egui.layer.is_none());
        let actual = pixels.borrow();
        let diff = changed_pixels(&frame, &actual);
        // Cover scales the glyph meshes directly, whereas the CPU
        // scales a bitmap with nearest-neighbour sampling.
        let tolerance = if effect == Effect::Cover { 3000 } else { 100 };
        assert!(diff < tolerance, "{effect:?} {pos} {diff}");
        if initial.is_empty() {
            initial = actual.clone();
        }
    }
    assert!(pixels.borrow()[100 * SIDE..400 * SIDE] != initial[100 * SIDE..400 * SIDE]);
    ui.app.station.values[0].state = "preparing".into();
    assert!(ui.egui.preparation_interval(&ui.app).is_some());
    ui.app.station.values[0].remaining_ms = Some(500);
    assert!(ui.egui.preparation_interval(&ui.app).is_none());
}

#[test]
fn live_readings_refresh_both_card_sizes_mid_swipe() {
    let (mut ui, pixels) = gpu::capture();
    let mut scratch = vec![[0; 4]; SIDE * SIDE];
    let mut reference = Preview::new().unwrap();
    let sample = |now_ms: i64, co2, pm25| {
        json!({
            "version": 1,
            "now_ms": now_ms,
            "sensors": {
                "co2": {"status": "collecting", "value": co2},
                "pm25": {"status": "collecting", "value": pm25}
            }
        })
    };
    let updated = sample(1_797_340_187_700, 1800, 115);
    ui.app.observe(&sample(1_797_340_186_700, 750, 7)).unwrap();
    for renderer in [&mut ui, &mut reference] {
        renderer.app.navigation.selected = 2;
        renderer.app.screen.prefs.effect = Effect::Slide;
        renderer.app.navigation.motion.drag = Some(0.25);
    }
    ui.render(&mut scratch).unwrap();
    let before = pixels.borrow().clone();

    // Hold the finger still while the collector sends another packet.
    ui.app.observe(&updated).unwrap();
    ui.render(&mut scratch).unwrap();
    assert!(ui.egui.gpu_active() && ui.egui.layer.is_none());
    assert_eq!(ui.app.navigation.motion.drag, Some(0.25));
    let after = pixels.borrow();
    for rows in [150..345, 615..675] {
        let span = rows.start * SIDE..rows.end * SIDE;
        assert!(changed_pixels(&before[span.clone()], &after[span]) > 100);
    }
    // The exposed quick controls on the right must stay in place.
    for (a, b) in before
        .as_chunks::<SIDE>()
        .0
        .iter()
        .zip(after.as_chunks::<SIDE>().0)
    {
        assert_eq!(&a[540..], &b[540..]);
    }

    // A cold CPU UI has never seen the first sample.
    reference.app.observe(&updated).unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    reference.render(&mut frame).unwrap();
    let diff = changed_pixels(&frame, &after);
    assert!(diff < 100, "mid-swipe pixel differences: {diff}");
}

#[test]
fn card_animation_and_expanded_light_move_on_the_mesh_path() {
    use std::time::Duration;
    let (mut ui, pixels) = gpu::capture();
    let mut reference = Preview::new().unwrap();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut scratch = frame.clone();
    for renderer in [&mut ui, &mut reference] {
        renderer.app.navigation.selected = 3;
        renderer.app.navigation.motion.select(1);
    }
    for ms in [50, 180, 240, 260] {
        for renderer in [&mut ui, &mut reference] {
            renderer.app.navigation.motion.now = Duration::from_millis(ms);
            if ms == 260 {
                renderer.app.navigation.page = Page::Light;
                renderer.app.navigation.motion.grab_page(Page::Light);
                renderer.app.navigation.motion.drag = Some(0.5);
                assert!(renderer.app.navigation.motion.sliding_light());
            }
        }
        reference.render(&mut frame).unwrap();
        ui.render(&mut scratch).unwrap();
        let diff = changed_pixels(&frame, &pixels.borrow());
        assert!(diff < 100, "ms={ms}, diff={diff}");
    }
}

#[test]
fn wraps_join_the_same_page_pair_on_both_ends() {
    for first in [-1, 0] {
        for effect in EFFECTS {
            for pos in [1.25, first as f32 - 0.75] {
                let [Some(a), Some(b)] = slices(pos, first, 1, true, effect, None) else {
                    panic!()
                };
                assert_eq!((a.page, b.page), (1, first));
                assert_eq!((a.start, a.end, b.start, b.end), (0, 540, 540, 720));
                assert_eq!(b.dx, 540);
                let (dx, cover) = match effect {
                    Effect::Slide => (-180, 0.),
                    Effect::Cover => (0, 0.25),
                    Effect::Parallax => (-60, 0.25),
                };
                assert_eq!((a.dx, a.cover), (dx, cover));
            }
        }
    }
}

#[test]
fn unwrapped_overscroll_and_cover_rebound_preserve_the_correct_edge() {
    for effect in EFFECTS {
        for (pos, page, dx) in [(-1.25, -1, 180), (1.25, 1, -180)] {
            let [Some(a), None] = slices(pos, -1, 1, false, effect, None) else {
                panic!()
            };
            assert_eq!((a.page, a.dx, a.end - a.start), (page, dx, 540));
        }
    }
    let [Some(a), Some(b)] = slices(0.05, -1, 1, false, Effect::Cover, Some((-0.3, 0.))) else {
        panic!()
    };
    assert_eq!((a.page, a.start, a.cover), (-1, 684, 1.));
    assert_eq!((b.page, b.dx, b.end), (0, -36, 684));
    let [None, Some(b)] = slices(-0.05, -1, 1, false, Effect::Parallax, Some((0.3, 0.))) else {
        panic!()
    };
    assert_eq!((b.page, b.dx, b.end), (0, 0, 720));
}

#[test]
fn package_screens_extend_the_row_after_the_quick_panel() {
    let pages = |pos, wrap| {
        let [a, b] = slices(pos, 0, 3, wrap, Effect::Slide, None);
        (a.map(|s| s.page), b.map(|s| s.page))
    };
    assert_eq!(pages(1.5, false), (Some(1), Some(2)));
    assert_eq!(pages(2.5, false), (Some(2), Some(3)));
    // Past the last screen: background without wrap-around, the readings
    // with it.
    assert_eq!(pages(3.25, false), (Some(3), None));
    assert_eq!(pages(3.5, true), (Some(3), Some(0)));
    assert_eq!(pages(-0.5, true), (Some(3), Some(0)));
}
