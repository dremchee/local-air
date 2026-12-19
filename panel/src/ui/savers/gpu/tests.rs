use super::*;
use crate::ui::gpu::capture;
use serde_json::json;

fn set_clock(ui: &mut Egui, kind: u8, ms: u64) {
    let sec = if ms == 0 { 86_399 } else { 86_400 };
    ui.update(&json!({"version":1,"simulated":true,"now_ms":sec*1000,"sensors":{}}))
        .unwrap();
    ui.nav.screen.mode = screen::Mode::Saver;
    ui.nav.screen.prefs.saver = kind;
    ui.nav.motion.now = Duration::from_millis(ms);
}

#[test]
fn gpu_savers_follow_the_reference_through_midnight() {
    let mut cpu = Egui::new().unwrap();
    let (mut direct, capture) = capture();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut scratch = frame.clone();
    for kind in [0, 1, 2] {
        for ms in [0, 10, 60, 110, 210, 310, 410, 421] {
            set_clock(&mut cpu, kind, ms);
            set_clock(&mut direct, kind, ms);
            cpu.render(&mut frame).unwrap();
            direct.render(&mut scratch).unwrap();
            assert!(direct.gpu_active());
            assert_eq!(cpu.saver_animating(), direct.saver_animating());
            let pixels = capture.borrow();
            // The projections differ only in texture filtering.
            let diff = |a: &Pixel, b: &Pixel| (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap();
            let mismatches = frame
                .iter()
                .zip(pixels.iter())
                .filter(|(a, b)| diff(a, b) > 32)
                .count();
            assert!(mismatches < 180, "kind={kind} ms={ms} pixels={mismatches}");
            if kind != 0 {
                assert_eq!(
                    direct
                        .saver_motion
                        .direct
                        .turns
                        .iter()
                        .all(|t| t.start.is_some()),
                    (10..420).contains(&ms)
                );
            }
        }
    }
}

#[test]
fn gpu_clock_finishes_a_turn_without_writing_the_software_buffer() {
    let (mut direct, _) = capture();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    for ms in [0, 10, 110] {
        set_clock(&mut direct, 2, ms);
        direct.render(&mut frame).unwrap();
    }
    assert!(direct.saver_animating());
    set_clock(&mut direct, 2, 421);
    direct.render(&mut frame).unwrap();
    assert!(!direct.saver_animating());
    assert!(direct.gpu_active());
    assert!(frame.iter().all(|pixel| *pixel == [0; 4]));
}
