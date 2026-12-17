//! Replay page slides frame by frame, without LCD or network I/O.
use air_display::{location::View, nav::Page, Egui, Result, SIDE};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_micros(16_667);

fn main() -> Result<()> {
    let mut ui = Egui::new()?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut now = Duration::from_secs(1);
    let slides = [
        (Page::Sensors, Page::Menu, false),
        (Page::Menu, Page::Screen, false),
        (Page::Screen, Page::Menu, true),
        (Page::Menu, Page::Location(View::Main), false),
        (Page::Location(View::Main), Page::Menu, true),
        (Page::Menu, Page::Sensors, true),
        (Page::Sensors, Page::History, false),
        (Page::History, Page::Sensors, true),
    ];
    for (from, to, back) in slides {
        let mut times = Vec::new();
        let mut first = Vec::new();
        for _ in 0..4 {
            ui.nav.page = from;
            ui.nav.scroll = 0.;
            ui.nav.motion.cancel();
            ui.nav.tick_ui(now);
            ui.render(&mut pixels)?;
            now += Duration::from_secs(1);
            ui.nav.tick_ui(now);
            ui.nav.motion.page(from, to, back);
            ui.nav.page = to;
            let mut frame = 0;
            while frame == 0 || ui.nav.motion.transition().is_some() {
                let before = Instant::now();
                ui.render(&mut pixels)?;
                let us = before.elapsed().as_micros();
                if frame == 0 {
                    first.push(us);
                } else {
                    times.push(us);
                }
                std::hint::black_box(&pixels);
                frame += 1;
                now += FRAME;
                ui.nav.tick_ui(now);
            }
        }
        times.sort_unstable();
        first.sort_unstable();
        let at = |q: usize| times[(times.len() - 1) * q / 100];
        println!(
            "{from:?} -> {to:?} frames={} first_us p50={} max={} slide_us p50={} p95={} max={} over_16ms={}/{}",
            times.len() / 4 + 1,
            first[1],
            first[3],
            at(50),
            at(95),
            at(100),
            times.iter().chain(&first).filter(|&&v| v > 16667).count(),
            times.len() + first.len()
        );
    }
    Ok(())
}
