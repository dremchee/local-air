use super::scene::{Mode, Scene};
use air_display::{history::Window, Pixel, Result, SIDE};
use std::{cell::Cell, rc::Rc, time::Instant};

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

fn replay(scene: Scene, mode: Mode, reference: Option<&[Vec<Pixel>]>) -> Result<Vec<Vec<Pixel>>> {
    let capture = Rc::new(Cell::new(false));
    let mut ui = scene.setup(mode, capture.clone(), None)?;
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
    // Check full, absent and partial shadows. Include a selected visible
    // column in the two extra captures, outside the measurement loop.
    let checks: &[usize] = match scene {
        Scene::History(_) => &[19, 0, 5],
        _ => &[19],
    };
    let mut samples = Vec::new();
    for (index, &step) in checks.iter().enumerate() {
        scene.step(&mut ui, step);
        if index != 0 {
            ui.app
                .focus_slot(ui.app.history.window.index(360., ui.app.navigation.scroll));
        }
        ui.render(&mut frame)?;
        let Some(reference) = reference.map(|samples| &samples[index]) else {
            samples.push(frame.clone());
            continue;
        };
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
            "image={scene:?} mode={mode:?} step={step} mae={mae:.4} pixels_gt16={large}/{}",
            frame.len()
        );
        if mae > 2. || large > frame.len() / 50 {
            return Err("GPU image diverged".into());
        }
    }
    Ok(samples)
}
pub fn run() -> Result<()> {
    for scene in [
        Scene::Screen,
        Scene::Light,
        Scene::Swipe,
        Scene::History(Window::Day),
        Scene::History(Window::Month),
    ] {
        let cpu = replay(scene, Mode::Cpu, None)?;
        replay(scene, Mode::Readback, Some(&cpu))?;
        replay(scene, Mode::Gbm, Some(&cpu))?;
    }
    Ok(())
}
