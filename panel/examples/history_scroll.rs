//! Replay an identical drag through populated and sparse history, without LCD or API I/O.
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
    for win in [Window::Day, Window::Month] {
        for sparse in [false, true] {
            ui.app.clear_history();
            ui.app.open_history(win);
            let col: Vec<Value> = (0..win.count())
                .map(|i| {
                    let v = 550 + (i * 73 % 1750);
                    if sparse && (i < win.count() * 3 / 4 || i % 6 == 0) {
                        Value::Null
                    } else if win == Window::Day {
                        json!(v)
                    } else {
                        json!({"min":v-125,"max":v+75})
                    }
                })
                .collect();
            ui.app
                .set_history(&json!({"simulated":true,"window":win.name(),"now_ms":at,
                "end_ms":at,"step_ms":win.step(),"sensors":{"co2":col}}))?;
            let start = Instant::now();
            ui.render(&mut pixels)?;
            let initial = start.elapsed().as_micros();
            let mut times = Vec::new();
            for run in 0..4 {
                let x = |step| {
                    if run < 2 {
                        45. + step as f32 * 15.
                    } else {
                        645. - step as f32 * 15.
                    }
                };
                ui.app.input_at(Pointer::Down(point(x(0), 407.)), t);
                for i in 1..=40 {
                    t += Duration::from_micros(16667);
                    ui.app.input_at(Pointer::Move(point(x(i), 407.)), t);
                    ui.app.tick_ui(t);
                    let before = Instant::now();
                    ui.render(&mut pixels)?;
                    times.push(before.elapsed().as_micros());
                    std::hint::black_box(&pixels);
                }
                ui.app.input_at(Pointer::Up(point(x(40), 407.)), t);
                ui.app.navigation.motion.cancel();
                t += Duration::from_secs(1);
            }
            times.sort_unstable();
            println!(
                "{} sparse={sparse} first_us={initial} drag_us p50={} p95={} max={} over_16ms={}",
                win.name(),
                times[80],
                times[151],
                times[159],
                times.iter().filter(|&&v| v > 16667).count()
            );
        }
    }
    Ok(())
}
