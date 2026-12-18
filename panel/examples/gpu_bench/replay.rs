use super::renderer::Renderer;
use air_display::{history::Window, nav::Page, Egui, Pixel, Result, SIDE};
use serde_json::json;
use std::{cell::Cell, rc::Rc, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Cpu,
    Readback,
    Gbm,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    Screen,
    Light,
    Swipe,
    History,
}
impl Scene {
    fn solid(self) -> bool {
        matches!(self, Self::Screen | Self::Light)
    }
    fn setup(self, mode: Mode, capture: Rc<Cell<bool>>) -> Result<Egui> {
        let mut ui = Egui::new()?;
        if mode != Mode::Cpu {
            ui = ui.with_bench_renderer(Renderer::new(
                (mode == Mode::Gbm).then_some(capture),
                self.solid(),
            )?);
        }
        let now = 30_i64 * 86_400_000;
        ui.update(&json!({"version":1,"simulated":true,"now_ms":now,"sensors":{}}))?;
        ui.nav.screen.prefs.automatic = false;
        ui.nav.page = match self {
            Self::Screen => Page::Screen,
            Self::Light => Page::Light,
            Self::Swipe => Page::Sensors,
            Self::History => {
                let day = Window::Day;
                let values: Vec<_> = (0..day.count()).map(|i| 550 + i * 73 % 1750).collect();
                ui.nav.open_history(day);
                ui.set_history(&json!({"simulated":true,"window":day.name(),"now_ms":now,
                    "end_ms":now,"step_ms":day.step(),"sensors":{"co2":values}}))?;
                Page::History
            }
        };
        Ok(ui)
    }
    fn step(self, ui: &mut Egui, i: usize) {
        let t = i as f32 / 40.;
        match self {
            Self::Screen => ui.nav.screen.prefs.percent = i.is_multiple_of(2),
            Self::Light => ui.nav.screen.prefs.manual = 20 + (980. * t) as u16,
            Self::Swipe => ui.nav.motion.drag = Some(t),
            Self::History => ui.nav.scroll = 15. * i as f32,
        }
    }
}

fn cpu_us() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) },
        0
    );
    time.tv_sec as u64 * 1_000_000 + time.tv_nsec as u64 / 1000
}

fn replay(scene: Scene, mode: Mode, reference: Option<&[Pixel]>) -> Result<Vec<Pixel>> {
    let capture = Rc::new(Cell::new(false));
    let mut ui = scene.setup(mode, capture.clone())?;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let mut elapsed = Vec::with_capacity(80);
    for i in 0..5 {
        scene.step(&mut ui, i);
        ui.render(&mut frame)?;
    }
    let start = cpu_us();
    for step in (1..=40).chain((1..=40).rev()) {
        scene.step(&mut ui, step);
        let before = Instant::now();
        ui.render(&mut frame)?;
        elapsed.push(before.elapsed().as_micros());
        std::hint::black_box(&frame);
    }
    let cpu = (cpu_us() - start) / elapsed.len() as u64;
    elapsed.sort_unstable();
    println!("scene={scene:?} mode={mode:?} frames={} p50_us={} p95_us={} max_us={} cpu_us={} over_16ms={}",
        elapsed.len(),elapsed[39],elapsed[75],elapsed[79],cpu,elapsed.iter().filter(|&&t|t>16667).count());
    capture.set(true);
    scene.step(&mut ui, 19);
    ui.render(&mut frame)?;
    if let Some(reference) = reference {
        let mut sum = 0u64;
        let mut large = 0;
        for (a, b) in reference.iter().zip(&frame) {
            let diff: [u8; 4] = std::array::from_fn(|i| a[i].abs_diff(b[i]));
            sum += diff.iter().map(|&i| u64::from(i)).sum::<u64>();
            if diff.iter().any(|&v| v > 16) {
                large += 1;
            }
        }
        let mae = sum as f64 / (4 * frame.len()) as f64;
        println!(
            "image={scene:?} mode={mode:?} mae={mae:.4} pixels_gt16={large}/{}",
            frame.len()
        );
        if mae > 2. || large > frame.len() / 50 {
            return Err("GPU image diverged".into());
        }
    }
    Ok(frame)
}
pub fn run() -> Result<()> {
    for scene in [Scene::Screen, Scene::Light, Scene::Swipe, Scene::History] {
        let cpu = replay(scene, Mode::Cpu, None)?;
        replay(scene, Mode::Readback, Some(&cpu))?;
        if scene != Scene::History {
            replay(scene, Mode::Gbm, Some(&cpu))?;
        }
    }
    Ok(())
}
