//! Measure complete flip-clock frames without taking over the LCD.
use air_display::{screen::Mode, Preview, Result, SIDE};
use std::time::{Duration, Instant};

fn main() -> Result<()> {
    let mut ui = Preview::new()?;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    ui.app.screen.prefs.clock.offset_min = 0;
    let mut now = Duration::ZERO;
    for kind in [1, 2] {
        for (name, seconds) in [("minute", 17 * 3600 + 41 * 60), ("midnight", 86400)] {
            let mut times = Vec::new();
            for _ in 0..4 {
                ui.app.screen.mode = Mode::Off;
                ui.render(&mut frame)?;
                ui.app.screen.mode = Mode::Saver;
                ui.app.screen.prefs.saver = kind;
                ui.app.screen.seconds = seconds - 1;
                ui.app.screen.unix = i64::from(seconds - 1);
                ui.app.navigation.motion.now = now;
                ui.render(&mut frame)?;
                ui.app.screen.seconds = seconds % 86400;
                ui.app.screen.unix += 1;
                for tick in 0..=25 {
                    now += Duration::from_micros(16667);
                    ui.app.navigation.motion.now = now;
                    let before = Instant::now();
                    ui.render(&mut frame)?;
                    times.push(before.elapsed().as_micros());
                    std::hint::black_box(&frame);
                    assert_eq!(ui.egui.saver_animating(&ui.app), tick < 25);
                }
            }
            times.sort_unstable();
            let n = times.len();
            println!(
                "saver={kind} {name} render_us p50={} p95={} max={} over_16ms={}/{n}",
                times[n / 2],
                times[n * 95 / 100],
                times[n - 1],
                times.iter().filter(|&&v| v > 16667).count()
            );
        }
    }
    Ok(())
}
