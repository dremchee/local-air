//! Replay taps between the 24 hour and 30 day history tabs, without LCD or API I/O.
use air_display::input::geometry::point;
use air_display::{history::Window, touch::Pointer, Preview, Result, SIDE};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn main() -> Result<()> {
    let mut ui = Preview::new()?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut t = Duration::from_secs(1);
    let at = 30_i64 * 86_400_000;
    ui.app
        .observe(&json!({"version":1,"simulated":true,"now_ms":at,"sensors":{}}))?;
    ui.app.open_history(Window::Day);
    for win in [Window::Month, Window::Day] {
        let col: Vec<Value> = (0..win.count())
            .map(|i| {
                let v = 550 + (i * 73 % 1750);
                if win == Window::Day {
                    json!(v)
                } else {
                    json!({"min":v-125,"max":v+75})
                }
            })
            .collect();
        ui.app.history.window = win;
        ui.app
            .set_history(&json!({"simulated":true,"window":win.name(),"now_ms":at,
            "end_ms":at,"step_ms":win.step(),"sensors":{"co2":col}}))?;
    }
    ui.app.tick_ui(t);
    ui.render(&mut pixels)?;
    for to in [Window::Month, Window::Day] {
        let x = if to == Window::Month { 520. } else { 200. };
        let mut first = Vec::new();
        let mut times = Vec::new();
        for _ in 0..4 {
            for (target, x) in [(to, x), (other(to), 720. - x)] {
                t += Duration::from_secs(1);
                ui.app.tick_ui(t);
                ui.render(&mut pixels)?;
                ui.app.input_at(Pointer::Down(point(x, 660.)), t);
                ui.app.input_at(Pointer::Up(point(x, 660.)), t);
                assert_eq!(ui.app.history.window, target);
                let mut frame = 0;
                while frame == 0 || ui.app.navigation.motion.animating() {
                    ui.app.tick_ui(t);
                    let before = Instant::now();
                    ui.render(&mut pixels)?;
                    let us = before.elapsed().as_micros();
                    if target == to {
                        if frame == 0 {
                            first.push(us);
                        } else {
                            times.push(us);
                        }
                    }
                    std::hint::black_box(&pixels);
                    frame += 1;
                    t += Duration::from_micros(16_667);
                }
            }
        }
        times.sort_unstable();
        first.sort_unstable();
        let q = |p: usize| times[(times.len() - 1) * p / 100];
        println!(
            "to {} first_us p50={} max={} frames_us p50={} p95={} max={} over_16ms={}/{}",
            to.name(),
            first[1],
            first[3],
            q(50),
            q(95),
            q(100),
            times.iter().chain(&first).filter(|&&v| v > 16667).count(),
            times.len() + first.len()
        );
    }
    Ok(())
}

fn other(w: Window) -> Window {
    if w == Window::Day {
        Window::Month
    } else {
        Window::Day
    }
}
