//! Replay page slides and home swipes frame by frame, for every page turn
//! effect, without LCD or network I/O.
use air_display::input::geometry::point;
use air_display::{
    location::View, nav::Page, screen::Effect, touch::Pointer, Preview, Result, SIDE,
};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_micros(16_667);

fn main() -> Result<()> {
    let mut ui = Preview::new()?;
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
    for effect in [Effect::Slide, Effect::Cover, Effect::Parallax] {
        ui.app.screen.prefs.effect = effect;
        println!("effect={effect:?}");
        slide_pages(&mut ui, &mut pixels, &mut now, &slides)?;
        swipe_home(&mut ui, &mut pixels, &mut now)?;
    }
    turn_automatic_time(&mut ui, &mut pixels, &mut now)
}

fn report(name: &str, mut times: Vec<u128>) {
    times.sort_unstable();
    let at = |q: usize| times[(times.len() - 1) * q / 100];
    println!(
        "  {name} frames={} p50_us={} p95_us={} max_us={} over_16ms={}",
        times.len(),
        at(50),
        at(95),
        at(100),
        times.iter().filter(|&&v| v > 16667).count(),
    );
}

/// The date and time rows slide out below the automatic switch and back.
fn turn_automatic_time(
    ui: &mut Preview,
    pixels: &mut [air_display::Pixel],
    now: &mut Duration,
) -> Result<()> {
    ui.app.navigation.page = Page::DateTime(air_display::datetime::View::Main);
    ui.app.navigation.motion.cancel();
    let mut times = Vec::new();
    for _ in 0..8 {
        *now += Duration::from_secs(1);
        let at = point(606., 260.);
        ui.app.input_at(Pointer::Down(at), *now);
        ui.app.input_at(Pointer::Up(at), *now);
        while ui.app.navigation.motion.animating() {
            *now += FRAME;
            ui.app.tick_ui(*now);
            let before = Instant::now();
            ui.render(pixels)?;
            times.push(before.elapsed().as_micros());
        }
    }
    report("automatic time rows", times);
    Ok(())
}

/// A finger dragging across the home pages: settled sensors to quick
/// settings and, with wrap-around, on past the last page to the first one.
fn swipe_home(
    ui: &mut Preview,
    pixels: &mut [air_display::Pixel],
    now: &mut Duration,
) -> Result<()> {
    for (name, wrap, from, to) in [
        ("swipe sensors->quick", false, 0., 1.),
        ("swipe wrap quick->sensors", true, 1., 2.),
    ] {
        ui.app.screen.prefs.wrap = wrap;
        let mut times = Vec::new();
        for _ in 0..4 {
            ui.app.navigation.page = if from < 1. {
                Page::Sensors
            } else {
                Page::Quick
            };
            ui.app.navigation.motion.cancel();
            ui.app.tick_ui(*now);
            ui.render(pixels)?;
            for step in 1..40 {
                ui.app.navigation.motion.drag = Some(from + (to - from) * step as f32 / 40.);
                let before = Instant::now();
                ui.render(pixels)?;
                times.push(before.elapsed().as_micros());
                std::hint::black_box(&pixels);
                *now += FRAME;
                ui.app.tick_ui(*now);
            }
            ui.app.navigation.motion.drag = None;
        }
        report(name, times);
    }
    ui.app.screen.prefs.wrap = false;
    Ok(())
}

fn slide_pages(
    ui: &mut Preview,
    pixels: &mut [air_display::Pixel],
    now: &mut Duration,
    slides: &[(Page, Page, bool)],
) -> Result<()> {
    for &(from, to, back) in slides {
        let mut times = Vec::new();
        let mut first = Vec::new();
        for _ in 0..4 {
            ui.app.navigation.page = from;
            ui.app.navigation.scroll = 0.;
            ui.app.navigation.motion.cancel();
            ui.app.tick_ui(*now);
            ui.render(pixels)?;
            *now += Duration::from_secs(1);
            ui.app.tick_ui(*now);
            ui.app.navigation.motion.page(from, to, back);
            ui.app.navigation.page = to;
            let mut frame = 0;
            while frame == 0 || ui.app.navigation.motion.transition().is_some() {
                let before = Instant::now();
                ui.render(pixels)?;
                let us = before.elapsed().as_micros();
                if frame == 0 {
                    first.push(us);
                } else {
                    times.push(us);
                }
                std::hint::black_box(&pixels);
                frame += 1;
                *now += FRAME;
                ui.app.tick_ui(*now);
            }
        }
        times.sort_unstable();
        first.sort_unstable();
        let at = |q: usize| times[(times.len() - 1) * q / 100];
        println!(
            "  {from:?} -> {to:?} frames={} first_us p50={} max={} slide_us p50={} p95={} max={} over_16ms={}/{}",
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
