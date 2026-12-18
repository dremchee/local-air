//! One supervised startup trial, then hand the device back to the normal panel.
use super::{egl, renderer, Panel};
use crate::device::station_panel::Session;
use air_display::{history::Window, Result, SIDE};
use std::{
    cell::Cell,
    fs::{self, File},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    rc::Rc,
    time::{Duration, Instant},
};
#[allow(dead_code)]
#[path = "scene.rs"]
mod scene;
use scene::{Mode, Scene};

fn run(session: &Session, log: &mut File) -> Result<()> {
    // Supervised replacements must start reporting actual sensor cycles
    // within 12 seconds. Reserve 3.5 for the normal panel startup.
    const FRAMES: usize = 24;
    let began = Instant::now();
    let deadline = began + Duration::from_millis(8500);
    let mut storage = [None, None];
    let mut panel = Panel::open(&mut storage, true)?;
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    air_display::ui::render_boot(&mut pixels)?;
    panel.present(&pixels)?;
    panel.present(&pixels)?;
    panel.verify_scanout()?;
    if panel.flips == 0 {
        return Err("CPU flip events unavailable".into());
    }
    // Load assets just once per backend. A cold read from flash must
    // leave time for all scenarios and the supervised startup heartbeat.
    for mode in [Mode::Cpu, Mode::Gbm] {
        let fault = Rc::new(Cell::new(false));
        let mut ui = air_display::Egui::new()?;
        if mode == Mode::Gbm {
            let target = super::target(&panel, Some(log.try_clone()?), fault.clone())?;
            ui = ui.with_gpu(renderer::Live::new(Some(target))?);
        }
        for scene in [Scene::Light, Scene::Swipe, Scene::History(Window::Day)] {
            if session.stop_reason()?.is_some() || Instant::now() >= deadline {
                return Err("LCD trial interrupted".into());
            }
            writeln!(
                log,
                "start scene={scene:?} mode={mode:?} elapsed_ms={}",
                began.elapsed().as_millis()
            )?;
            scene.prepare(&mut ui)?;
            let mut times = Vec::with_capacity(FRAMES);
            let mut last = Instant::now();
            for i in 0_usize..=FRAMES + 2 {
                if Instant::now() >= deadline || std::path::Path::new("panel.stop").try_exists()? {
                    return Err("LCD trial interrupted".into());
                }
                scene.step(&mut ui, (i.saturating_sub(2) * 40).div_ceil(FRAMES));

                ui.render(&mut pixels)?;
                if mode == Mode::Gbm && !ui.gpu_active() {
                    return Err("unexpected software fallback".into());
                }
                if mode == Mode::Cpu {
                    let before = panel.flips;
                    panel.present(&pixels)?;
                    if panel.flips != before + 1 {
                        return Err("CPU flip failed".into());
                    }
                    panel.verify_scanout()?;
                }
                let now = Instant::now();
                if i >= 3 {
                    times.push((now - last).as_micros());
                }
                last = now;
            }
            if mode == Mode::Gbm && scene == Scene::History(Window::Day) {
                fault.set(true);
                ui.render(&mut pixels)?;
                if fault.get() || ui.gpu_active() || panel.gpu_fb.get().is_some() {
                    return Err("GPU rollback did not restore CPU scanout".into());
                }
                panel.verify_scanout()?;
                let before = panel.flips;
                panel.present(&pixels)?;
                if panel.flips != before + 1 {
                    return Err("fallback CPU flip failed".into());
                }
                writeln!(log, "fallback={scene:?} cpu_fb={}", panel.verify_scanout()?)?;
            }
            let active = panel.verify_scanout()?;
            times.sort_unstable();
            let fps = 1_000_000. * times.len() as f64 / times.iter().sum::<u128>() as f64;
            writeln!(log,
                "scene={scene:?} mode={mode:?} flips={} p50_us={} p95_us={} max_us={} fps={fps:.1} fb={active}",
                times.len(), times[FRAMES/2-1], times[(95*FRAMES).div_ceil(100)-1], times[FRAMES-1]
            )?;
        }
    }
    writeln!(log, "elapsed_ms={}", began.elapsed().as_millis())?;
    Ok(())
}

pub(in crate::device::panel) fn trial(session: &Session) {
    // Only an explicitly armed, hash-selected trial may draw synthetic data.
    let Ok(digest) = std::env::var("LOCAL_AIR_PANEL_SHA256") else {
        return;
    };
    let request = "gpu-lcd.request";
    if fs::read_to_string(request).ok().as_deref().map(str::trim) != Some(digest.as_str())
        || fs::remove_file(request).is_err()
    {
        return;
    }
    let Ok(mut log) = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open("gpu-lcd.log")
    else {
        return;
    };
    match run(session, &mut log) {
        Ok(()) => {
            let _ = writeln!(log, "GPU_LCD_OK");
        }
        Err(e) => {
            let _ = writeln!(log, "GPU_LCD_ERROR {e}");
        }
    }
}
