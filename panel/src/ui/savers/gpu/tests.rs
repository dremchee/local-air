use super::*;
use crate::ui::gpu::capture;
use serde_json::json;

fn set_clock(ui: &mut Preview, kind: u8, ms: u64) {
    let sec = if ms == 0 { 86_399 } else { 86_400 };
    ui.app
        .observe(&json!({"version":1,"simulated":true,"now_ms":sec*1000,"sensors":{}}))
        .unwrap();
    ui.app.screen.mode = screen::Mode::Saver;
    ui.app.screen.prefs.select_saver(kind);
    ui.app.navigation.motion.now = Duration::from_millis(ms);
}

#[test]
fn gpu_savers_follow_the_reference_through_midnight() {
    let mut cpu = Preview::new().unwrap();
    let (mut direct, capture) = capture();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut scratch = frame.clone();
    for kind in [0, 1, 2, screen::EYES] {
        for ms in [0, 10, 60, 110, 210, 310, 410, 421] {
            set_clock(&mut cpu, kind, ms);
            set_clock(&mut direct, kind, ms);
            cpu.render(&mut frame).unwrap();
            direct.render(&mut scratch).unwrap();
            assert!(direct.egui.gpu_active());
            assert_eq!(
                cpu.egui.saver_animating(&cpu.app),
                direct.egui.saver_animating(&direct.app)
            );
            let pixels = capture.borrow();
            // The projections differ only in texture filtering.
            let diff = |a: &Pixel, b: &Pixel| (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap();
            let mismatches = frame
                .iter()
                .zip(pixels.iter())
                .filter(|(a, b)| diff(a, b) > 32)
                .count();
            assert!(mismatches < 180, "kind={kind} ms={ms} pixels={mismatches}");
            if matches!(kind, 1 | 2) {
                assert_eq!(
                    direct
                        .egui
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
    assert!(direct.egui.saver_animating(&direct.app));
    set_clock(&mut direct, 2, 421);
    direct.render(&mut frame).unwrap();
    assert!(!direct.egui.saver_animating(&direct.app));
    assert!(direct.egui.gpu_active());
    assert!(frame.iter().all(|pixel| *pixel == [0; 4]));
}

#[test]
fn every_saver_fades_on_idle_and_touch_without_opening_the_row_underneath() {
    use crate::{nav::Page, screen::Mode, touch::Pointer};
    let mut cpu = Preview::new().unwrap();
    let (mut direct, capture) = capture();
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut scratch = frame.clone();
    let ms = Duration::from_millis;
    for (n, kind) in screen::SAVERS.into_iter().enumerate() {
        let start = 60_000 + n as u64 * 70_000;
        for ui in [&mut cpu, &mut direct] {
            ui.app.navigation.page = Page::Saver;
            let screen = &mut ui.app.screen;
            screen.prefs.select_saver(kind);
            screen.prefs.saver_min = 1;
            screen.activity(ms(start - 60_000));
            assert!(screen.tick(ms(start), 12 * 3600, true));
        }
        let mut light = Vec::new();
        for elapsed in [0, 92, 184, 322, 480, 600, 690, 780, 840, 910] {
            let at = ms(start + elapsed);
            for ui in [&mut cpu, &mut direct] {
                if elapsed == 600 || elapsed == 690 {
                    ui.app.input_at(Pointer::button(250., 150., true), at);
                    ui.app.input_at(Pointer::button(250., 150., false), at);
                }
                ui.app.tick_ui(at);
            }
            cpu.render(&mut frame).unwrap();
            direct.render(&mut scratch).unwrap();
            assert_eq!(cpu.app.navigation.page, Page::Saver);
            assert_eq!(
                cpu.app.screen.mode,
                if elapsed < 600 {
                    Mode::Saver
                } else {
                    Mode::Active
                }
            );
            assert_eq!(
                cpu.app.screen.fading(),
                elapsed < 480 || (600..910).contains(&elapsed)
            );
            let brightness = |f: &[Pixel]| f.iter().map(|p| u64::from(p[1])).sum::<u64>();
            let value = brightness(&frame);
            let gpu = brightness(&capture.borrow());
            assert!(
                gpu.abs_diff(value) <= value / 20 + 100,
                "kind={kind} ms={elapsed} gpu={gpu} cpu={value}"
            );
            light.push(value);
        }
        assert!(light[0] > light[1] && light[1] > light[2] && light[2] == 0);
        assert!(light[3] > 0 && light[3] < light[4]);
        assert!(light[5] > light[6] && light[6] > light[7] && light[7] == 0);
        assert!(light[7] < light[8] && light[8] < light[9]);
        assert!(!cpu.egui.saver_animating(&cpu.app) && !direct.egui.saver_animating(&direct.app));
    }
}
