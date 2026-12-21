//! Host-only replay. Compare an always-rendered reference against the station
//! scheduling decision, including every animation frame, without opening DRM.
#[cfg(target_os = "linux")]
fn main() {
    eprintln!("Use the Mac preview host. This comparison allocates two renderers.");
}

#[cfg(not(target_os = "linux"))]
fn main() -> air_display::Result<()> {
    use air_display::{screen::Mode, Preview, SIDE};
    use std::{io::BufRead, time::Duration};
    let mut full = Preview::new()?;
    let mut station = Preview::new()?;
    let mut reference = vec![[0; 4]; SIDE * SIDE];
    let mut frame = reference.clone();
    let mut samples = 0;
    let mut skipped = 0;
    let mut animations = 0;
    let mut start = None;
    let mut last = None;
    for line in std::io::stdin().lock().lines() {
        let data: serde_json::Value = serde_json::from_str(&line?)?;
        let ms = data["now_ms"].as_u64().ok_or("missing timestamp")?;
        if last.is_some_and(|t| t >= ms) {
            return Err("timestamps must increase".into());
        }
        let elapsed = Duration::from_millis(ms - *start.get_or_insert(ms));
        last = Some(ms);
        let mut clock = false;
        for ui in [&mut full, &mut station] {
            ui.app.observe(&data)?;
            let s = &mut ui.app.screen;
            s.mode = Mode::Saver;
            s.prefs.saver = 1;
            s.prefs.night = false;
            let seconds = s.prefs.clock.seconds_since_midnight(s.unix);
            clock |= s.tick(elapsed, seconds, true);
            ui.app.navigation.motion.now = elapsed;
        }
        samples += 1;
        full.render(&mut reference)?;
        if clock
            || station.egui.sample_needs_frame(&station.app)
            || station.egui.saver_animating(&station.app)
        {
            station.render(&mut frame)?;
        } else {
            skipped += 1;
        }
        if frame != reference {
            return Err(format!("sample {samples} differs").into());
        }
        for tick in 1..=62 {
            if full.egui.saver_animating(&full.app) != station.egui.saver_animating(&station.app) {
                return Err("animation mismatch".into());
            }
            if !full.egui.saver_animating(&full.app) {
                break;
            }
            let now = elapsed + Duration::from_micros(16667 * tick);
            station.app.navigation.motion.now = now;
            full.app.navigation.motion.now = now;
            full.render(&mut reference)?;
            station.render(&mut frame)?;
            if frame != reference {
                return Err(format!("animation {tick} differs").into());
            }
            animations += 1;
        }
    }
    if samples < 2 {
        return Err("expected at least two samples".into());
    }
    println!("PASS {samples} snapshots, {skipped} redundant frames skipped, {animations} animation frames, identical BGRA");
    Ok(())
}
