//! Replay an identical drag through the forecast charts, without LCD or network I/O.
use air_display::input::geometry::point;
use air_display::{location::Selection, touch::Pointer, Preview, Result, SIDE};
use serde_json::json;
use std::time::{Duration, Instant};

// Moscow noon, the same instant the outdoor tests use.
const NOON: i64 = 1_797_411_600;

fn main() -> Result<()> {
    let mut ui = Preview::new()?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut t = Duration::from_secs(1);
    ui.app.screen.prefs.location = Selection::from_key("Europe/Moscow");
    ui.app.sync_display_time(Some(NOON));
    let skies = [
        "sun",
        "partly_cloudy",
        "cloud",
        "rain",
        "snow",
        "partly_cloudy_night",
        "cloud",
        "moon",
    ];
    let hourly: Vec<_> = (0..24)
        .map(|i| json!({"at_s": NOON + i * 3600, "temp": -6 + i % 9, "sky": skies[i as usize % 8], "aqi": 20 + i * 7 % 160}))
        .collect();
    let daily: Vec<_> = (0..15)
        .map(|i| json!({"at_s": NOON + i * 86_400, "low": -10 + i % 5, "high": -2 + i % 7, "day": skies[i as usize % 8], "night": "moon", "aqi_min": 20 + i * 5, "aqi_max": 60 + i * 9}))
        .collect();
    let report = json!({"status":"ready", "city":"Europe/Moscow", "source":"open_meteo_v1",
        "issued_s":NOON, "hourly":hourly, "uv":1, "daily":daily});
    ui.app.outdoor_update(Some(Ok(&report)));
    assert!(ui.app.outdoor_ready(), "the benchmark report was rejected");
    for aqi in [false, true] {
        for daily in [false, true] {
            ui.app.open_forecast_chart(aqi, daily);
            let start = Instant::now();
            ui.render(&mut pixels)?;
            let initial = start.elapsed().as_micros();
            let mut times = Vec::new();
            let mut reach = 0_f32;
            for run in 0..4 {
                let x = |step| {
                    if run % 2 == 0 {
                        645. - step as f32 * 15.
                    } else {
                        45. + step as f32 * 15.
                    }
                };
                ui.app.input_at(Pointer::Down(point(x(0), 360.)), t);
                for i in 1..=40 {
                    t += Duration::from_micros(16667);
                    ui.app.input_at(Pointer::Move(point(x(i), 360.)), t);
                    ui.app.tick_ui(t);
                    let before = Instant::now();
                    ui.render(&mut pixels)?;
                    times.push(before.elapsed().as_micros());
                    reach = reach.max(ui.app.navigation.scroll);
                    std::hint::black_box(&pixels);
                }
                ui.app.input_at(Pointer::Up(point(x(40), 360.)), t);
                ui.app.navigation.motion.cancel();
                t += Duration::from_secs(1);
            }
            times.sort_unstable();
            println!(
                "aqi={aqi} daily={daily} reach={reach:.0} first_us={initial} drag_us p50={} p95={} max={} over_16ms={}",
                times[80],
                times[151],
                times[159],
                times.iter().filter(|&&v| v > 16667).count()
            );
        }
    }
    Ok(())
}
