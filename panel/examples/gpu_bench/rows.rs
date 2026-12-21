//! The date and time rows on the path the panel takes, next to the same page
//! where only a switch moves.
use super::renderer::Live;
use air_display::{
    datetime::View, input::geometry::point, nav::Page, touch::Pointer, Preview, Result, SIDE,
};
use std::time::{Duration, Instant};

const FRAME: Duration = Duration::from_micros(16_667);
const TURNS: usize = 24;

pub(super) fn run() -> Result<()> {
    let mut ui = Preview::new()?.with_gpu(Live::new(None)?);
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    let mut now = Duration::from_secs(1);
    ui.app.screen.unix = 1_797_349_260;
    ui.app.navigation.page = Page::DateTime(View::Main);
    // The 24-hour switch moves only its knob, the automatic one also rows.
    for (name, automatic, y) in [
        ("switch, 3 rows", true, 160.),
        ("switch, 5 rows", false, 160.),
        ("automatic time rows", true, 260.),
    ] {
        ui.app.screen.prefs.clock.automatic = automatic;
        let mut times = Vec::new();
        for turn in 0..TURNS + 2 {
            now += Duration::from_secs(1);
            ui.app.tick_ui(now);
            ui.render(&mut pixels)?;
            let at = point(606., y);
            ui.app.input_at(Pointer::Down(at), now);
            ui.app.input_at(Pointer::Up(at), now);
            while ui.app.navigation.motion.animating() {
                now += FRAME;
                ui.app.tick_ui(now);
                let before = Instant::now();
                ui.render(&mut pixels)?;
                // The first two turns fill the font atlas.
                if turn > 1 {
                    times.push(before.elapsed().as_micros());
                }
            }
        }
        if !ui.egui.gpu_active() {
            return Err("GPU fallback during the rows replay".into());
        }
        times.sort_unstable();
        let at = |q: usize| times[(times.len() - 1) * q / 100];
        println!(
            "rows={name:?} frames={} p50_us={} p95_us={} max_us={} over_16ms={}",
            times.len(),
            at(50),
            at(95),
            at(100),
            times.iter().filter(|&&t| t > 16_667).count()
        );
    }
    Ok(())
}
