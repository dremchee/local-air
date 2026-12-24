//! An add-on with shaders on the path of the panel, offscreen: that the driver
//! takes them, how long a frame is and what it looks like.
use super::renderer::Live;
use air_display::{nav::Page, services::addon::Host, Preview, Result, SIDE};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

pub(super) fn run(program: &str) -> Result<()> {
    // Copying a frame out costs far more than drawing it, so the times and the
    // pictures are of separate runs.
    for screen in 0..2 {
        let ui = Preview::new()?.with_gpu(Live::new(None)?);
        let (mut times, seconds) = frames(ui, program, screen, 120)?;
        times.sort_unstable();
        println!(
            "screen={screen} frames={} fps={:.0} p50_us={} p95_us={}",
            times.len(),
            times.len() as f32 / seconds,
            times[times.len() / 2],
            times[times.len() * 95 / 100]
        );
        let shot = Rc::new(RefCell::new(vec![[0; 4]; SIDE * SIDE]));
        let ui = Preview::new()?.with_gpu(Live::new(None)?.capture_to(shot.clone()));
        frames(ui, program, screen, 30)?;
        std::fs::write(format!("screen{screen}.bgra"), shot.borrow().concat())?;
    }
    Ok(())
}

/// Draw each frame the add-on sends: the time of each and of all of them.
fn frames(mut ui: Preview, program: &str, screen: u8, count: usize) -> Result<(Vec<u128>, f32)> {
    let mut host = Host::new(program.into());
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    ui.app.navigation.page = Page::Addon(screen);
    let (mut times, began) = (Vec::new(), Instant::now());
    while times.len() < count && began.elapsed() < Duration::from_secs(20) {
        if host.pump(&mut ui.app) {
            let before = Instant::now();
            ui.render(&mut pixels)?;
            times.push(before.elapsed().as_micros());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    if let Some(error) = &ui.app.addons.open().error {
        return Err(error.clone().into());
    }
    if times.is_empty() {
        return Err("the add-on drew nothing".into());
    }
    Ok((times, began.elapsed().as_secs_f32()))
}
