//! Identical 20 Hz workloads for battery measurements, without LCD scanout,
//! frame readback or per-frame logging. One UI and one scratch buffer per run.
use super::{
    renderer::Live,
    scene::{Mode, Scene},
};
use air_display::{history::Window, Pixel, Preview, Result, SIDE};
use std::{
    io::{self, Write},
    thread,
    time::{Duration, Instant},
};

const SCENES: [Scene; 4] = [
    Scene::Swipe,
    Scene::History(Window::Day),
    Scene::History(Window::Month),
    Scene::Light,
];
const PERIOD: Duration = Duration::from_millis(50);
const FRAMES_PER_SCENE: usize = 200;

fn process_ms() -> io::Result<u64> {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // CLOCK_PROCESS_CPUTIME_ID includes driver threads but excludes sleep.
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000)
}

fn draw(ui: &mut Preview, pixels: &mut [Pixel], mali: bool) -> Result<()> {
    ui.render(pixels)?;
    if ui.egui.gpu_active() != mali {
        return Err("renderer changed during battery replay".into());
    }
    Ok(())
}

pub(super) fn run(mali: bool) -> Result<()> {
    let backend = if mali { "mali" } else { "cpu" };
    let mut ui = Scene::Swipe.setup(Mode::Cpu, Default::default(), None)?;
    if mali {
        ui = ui.with_gpu(Live::new(None)?);
    }
    let mut pixels = vec![[0; 4]; SIDE * SIDE];
    // Populate the atlas for every scene before signaling the sampler.
    for scene in SCENES {
        scene.prepare(&mut ui)?;
        scene.step(&mut ui, 20);
        draw(&mut ui, &mut pixels, mali)?;
    }

    println!("load_start backend={backend}");
    io::stdout().flush()?;
    let cpu_start = process_ms()?;
    let start = Instant::now();
    let mut deadline = start;
    let mut late = 0;
    let mut frames = 0;
    for scene in SCENES {
        scene.prepare(&mut ui)?;
        for i in 0..FRAMES_PER_SCENE {
            // A four-second sweep from step 0 to 40 and back.
            scene.step(&mut ui, 40 - (i % 80).abs_diff(40));
            draw(&mut ui, &mut pixels, mali)?;
            frames += 1;
            // Absolute deadlines avoid accumulating scheduler jitter. A late
            // frame shortens the next wait without dropping any work.
            deadline += PERIOD;
            if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
                thread::sleep(wait);
            } else {
                late += 1;
            }
        }
    }
    let elapsed_ms = start.elapsed().as_millis();
    let cpu_ms = process_ms()? - cpu_start;
    println!("load_end backend={backend} frames={frames} late={late} cpu_ms={cpu_ms} elapsed_ms={elapsed_ms}");
    Ok(())
}
