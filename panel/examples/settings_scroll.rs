//! Replay vertical drags without taking over the screen or changing device settings.
use air_display::input::geometry::point;
use air_display::{location::View, nav::Page, touch::Pointer, Preview, Result, SIDE};
use std::time::{Duration, Instant};

fn main() -> Result<()> {
    let mut ui = Preview::new()?;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut now = Duration::from_secs(1);
    for page in [Page::Menu, Page::Location(View::List)] {
        if page == Page::Menu {
            ui.app.navigation.page = page;
        } else {
            ui.app.navigation.page = Page::Location(View::Main);
            ui.app.input_at(Pointer::Down(point(300., 160.)), now);
            ui.app.input_at(Pointer::Up(point(300., 160.)), now);
        }
        assert_eq!(ui.app.navigation.page, page);
        ui.render(&mut frame)?;
        for down in [true, false] {
            let y = |i| {
                if down {
                    680. - i as f32 * 11.
                } else {
                    240. + i as f32 * 11.
                }
            };
            let mut times = Vec::new();
            now += Duration::from_secs(2);
            ui.app.input_at(Pointer::Down(point(310., y(0))), now);
            for i in 1..=40 {
                now += Duration::from_micros(16667);
                let before = Instant::now();
                ui.app.input_at(Pointer::Move(point(310., y(i))), now);
                ui.app.tick_ui(now);
                ui.render(&mut frame)?;
                times.push(before.elapsed().as_micros());
                std::hint::black_box(&frame);
            }
            ui.app.input_at(Pointer::Up(point(310., y(40))), now);
            assert_eq!(ui.app.navigation.page, page);
            times.sort_unstable();
            println!(
                "{page:?} down={down} us p50={} p95={} max={} over_16ms={}/40",
                times[20],
                times[37],
                times[39],
                times.iter().filter(|&&v| v > 16667).count()
            );
        }
    }
    Ok(())
}
