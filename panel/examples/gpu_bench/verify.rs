//! Exercise the production GLES path offscreen using simulated observations.
//! Keep the driver and both UIs alive to exercise atlas and page reuse.
use super::renderer::Live;
use air_display::{
    history::Window,
    location,
    nav::Page,
    screen::{Effect, Mode},
    Pixel, Preview, Result, SIDE,
};
use serde_json::json;
use std::{cell::RefCell, rc::Rc, time::Duration};

struct Check {
    cpu: Preview,
    gpu: Preview,
    reference: Vec<Pixel>,
    scratch: Vec<Pixel>,
    capture: Rc<RefCell<Vec<Pixel>>>,
    failures: usize,
}

impl Check {
    fn frame(&mut self, scene: &str, setup: impl Fn(&mut Preview) -> Result<()>) -> Result<()> {
        setup(&mut self.cpu)?;
        setup(&mut self.gpu)?;
        self.cpu.render(&mut self.reference)?;
        self.capture.borrow_mut().fill([0; 4]);
        self.gpu.render(&mut self.scratch)?;
        if !self.gpu.egui.gpu_active() {
            return Err(format!("GPU fallback during {scene}").into());
        }
        let pixels = self.capture.borrow();
        if pixels.len() != SIDE * SIDE || pixels.iter().all(|p| *p == [0; 4]) {
            return Err(format!("Missing GPU capture during {scene}").into());
        }
        // XRGB scanout ignores the fourth channel.
        let mut sum = 0u64;
        let mut large = 0;
        for (a, b) in self.reference.iter().zip(pixels.iter()) {
            let mut max = 0;
            for k in 0..3 {
                let d = a[k].abs_diff(b[k]);
                sum += u64::from(d);
                max = max.max(d);
            }
            large += usize::from(max > 32);
        }
        let mae = sum as f64 / (3 * pixels.len()) as f64;
        let ok = mae <= 2. && large <= pixels.len() / 50;
        println!(
            "verify={scene} mae={mae:.4} pixels_gt32={large}/{} ok={ok}",
            pixels.len()
        );
        self.failures += usize::from(!ok);
        Ok(())
    }

    fn turn(&mut self, name: &str, page: Page, back: bool, effect: Effect) -> Result<()> {
        self.frame(&format!("{name}-start"), |ui| {
            ui.app.screen.prefs.effect = effect;
            ui.app
                .navigation
                .motion
                .page(ui.app.navigation.page, page, back);
            ui.app.navigation.page = page;
            ui.app.navigation.scroll = 0.;
            Ok(())
        })?;
        // Software postpones the first animation tick by its render time.
        // Sample each clock relative to its own actual transition start.
        for ms in [50, 250] {
            self.frame(&format!("{name}-{ms}ms"), |ui| {
                let (_, start, _) = ui
                    .app
                    .navigation
                    .motion
                    .transition()
                    .ok_or("missing transition")?;
                ui.app.navigation.motion.now = start + Duration::from_millis(ms);
                Ok(())
            })?;
        }
        Ok(())
    }
}

pub(super) fn run(charts: bool) -> Result<()> {
    let capture = Rc::new(RefCell::new(vec![[0; 4]; SIDE * SIDE]));
    let live = Live::new(None)?.capture_to(capture.clone());
    let mut check = Check {
        cpu: Preview::new()?,
        gpu: Preview::new()?.with_gpu(live),
        reference: vec![[0; 4]; SIDE * SIDE],
        scratch: vec![[0; 4]; SIDE * SIDE],
        capture,
        failures: 0,
    };
    let now = 30_i64 * 86_400_000;
    if charts {
        let sample = json!({"version":1,"simulated":true,"now_ms":now,"sensors":{}});
        check.cpu.app.observe(&sample)?;
        check.gpu.app.observe(&sample)?;
        charts_and_clocks(&mut check, now)?;
    } else {
        pages(&mut check, now)?;
    }
    if check.failures != 0 {
        return Err(format!("{} GPU captures diverged", check.failures).into());
    }
    Ok(())
}

fn pages(check: &mut Check, now: i64) -> Result<()> {
    check.frame("cards", |ui| {
        ui.app.navigation.selected = 2;
        ui.app.observe(
            &json!({"version":1,"simulated":true,"now_ms":now,"sensors":{
                "co2":{"status":"collecting","value":750},
                "pm25":{"status":"collecting","value":20},
                "tvoc":{"status":"collecting","value":0.18},
                "temperature":{"status":"collecting","value":24.2},
                "humidity":{"status":"collecting","value":42}
            }}),
        )
    })?;
    check.frame("card-change", |ui| {
        ui.app.navigation.motion.select(1);
        ui.app.navigation.selected = 3;
        ui.app.navigation.motion.now = Duration::from_millis(150);
        Ok(())
    })?;
    for (effect, pos) in [
        (Effect::Slide, 0.25),
        (Effect::Cover, 0.5),
        (Effect::Parallax, 0.5),
        (Effect::Slide, -0.5),
        (Effect::Slide, 1.5),
    ] {
        check.frame(&format!("swipe-{effect:?}-{pos}"), |ui| {
            ui.app.sync_display_time(Some(1_797_411_600));
            ui.app.navigation.motion.now = Duration::from_secs(1);
            ui.app.screen.prefs.wrap = true;
            ui.app.screen.prefs.effect = effect;
            ui.app.navigation.motion.drag = Some(pos);
            Ok(())
        })?;
    }
    check.frame("menu", |ui| {
        ui.app.navigation.motion.cancel();
        ui.app.navigation.page = Page::Menu;
        ui.app.navigation.scroll = 153.;
        Ok(())
    })?;
    check.turn("screen", Page::Screen, false, Effect::Slide)?;
    check.turn("back", Page::Menu, true, Effect::Parallax)?;
    let list = Page::Location(location::View::Main);
    check.turn("location", list, false, Effect::Cover)?;
    check.turn(
        "keyboard-up",
        Page::Location(location::View::Search),
        false,
        Effect::Slide,
    )?;
    check.turn("keyboard-down", list, true, Effect::Slide)?;

    check.turn(
        "cities",
        Page::Location(location::View::List),
        false,
        Effect::Slide,
    )?;
    // Interrupt the dialog while it is still covering the list. The next
    // turn must start with exactly the composite that was on screen.
    check.frame("dialog-opening", |ui| {
        let dialog = Page::Reset(air_display::reset::View::Main);
        ui.app.screen.prefs.effect = Effect::Cover;
        ui.app
            .navigation
            .motion
            .page(ui.app.navigation.page, dialog, false);
        ui.app.navigation.page = dialog;
        Ok(())
    })?;
    check.frame("dialog-midway", |ui| {
        let (_, start, _) = ui
            .app
            .navigation
            .motion
            .transition()
            .ok_or("missing dialog transition")?;
        ui.app.navigation.motion.now = start + Duration::from_millis(60);
        Ok(())
    })?;
    check.turn("dialog-interrupted", Page::Menu, true, Effect::Cover)?;
    check.turn(
        "dialog-open",
        Page::Reset(air_display::reset::View::Main),
        false,
        Effect::Slide,
    )?;
    check.turn("dialog-close", Page::Menu, true, Effect::Slide)?;
    Ok(())
}

fn charts_and_clocks(check: &mut Check, now: i64) -> Result<()> {
    for window in [Window::Day, Window::Month] {
        let values: Vec<_> = (0..window.count())
            .map(|i| match window {
                Window::Day => json!(550 + i * 73 % 1750),
                Window::Month => json!({"min":420+i*23%400,"max":900+i*73%1400}),
            })
            .collect();
        let data = json!({"simulated":true,"window":window.name(),"now_ms":now,
            "end_ms":now,"step_ms":window.step(),"sensors":{"co2":values}});
        check.frame(&format!("history-{window:?}"), |ui| {
            ui.app.navigation.selected = 2;
            ui.app.open_history(window);
            ui.app.set_history(&data)?;
            ui.app.navigation.scroll = 150.;
            ui.app
                .focus_slot(window.index(360., ui.app.navigation.scroll));
            Ok(())
        })?;
    }
    for daily in [false, true] {
        for aqi in [false, true] {
            check.frame(&format!("forecast-daily-{daily}-aqi-{aqi}"), |ui| {
                ui.egui.gpu_sample_forecast(&mut ui.app, daily, aqi);
                ui.app.navigation.scroll = 253.;
                Ok(())
            })?;
        }
    }
    for kind in [0, 1, 2] {
        for ms in [0, 10, 110, 310, 421] {
            check.frame(&format!("clock-{kind}-{ms}ms"), |ui| {
                let sec = if ms == 0 { 86_399 } else { 86_400 };
                ui.app.observe(
                    &json!({"version":1,"simulated":true,"now_ms":sec*1000,"sensors":{}}),
                )?;
                ui.app.screen.mode = Mode::Saver;
                ui.app.screen.prefs.saver = kind;
                ui.app.navigation.motion.now = Duration::from_millis(ms);
                Ok(())
            })?;
        }
    }
    Ok(())
}
