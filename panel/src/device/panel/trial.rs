//! Trial-only screenshots and timing/health reports. Keep the existing wire
//! format for the host tools and leave installed-device heartbeats separate.
use super::{
    backlight::{self, Backlight},
    input::TouchInput,
    samples::Samples,
    system::System,
    Panel,
};
use crate::{fs, save, Egui, Page, Pixel, Result, KEYS};
use air_display::{
    app::{preferences::Preferences, App},
    history::Window,
    screen::{Mode, Screen},
    touch::Pointer,
    ui::gpu::Lcd,
};
use air_sensors::state::{StationState, Status};
use serde_json::json;
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct Trial {
    installed: bool,
    full: bool,
    generation: u64,
    start: Instant,
    ready: bool,
    readbacks: u64,
    checked_view: Option<(Page, usize, Window, Mode)>,
    last_check: Instant,
    previous_continuous: bool,
    max_state_us: u128,
    max_render_us: u128,
    max_update_us: u128,
    motion_frames: u32,
    motion_us: u128,
    render_us: u128,
    last_motion: Option<Instant>,
    intervals: Vec<u128>,
}

impl Trial {
    pub fn new(
        installed: bool,
        full: bool,
        generation: u64,
        begin: Instant,
        start: Instant,
    ) -> Self {
        Self {
            installed,
            full,
            generation,
            start,
            ready: false,
            readbacks: 0,
            checked_view: None,
            last_check: begin,
            previous_continuous: false,
            max_state_us: 0,
            max_render_us: 0,
            max_update_us: 0,
            motion_frames: 0,
            motion_us: 0,
            render_us: 0,
            last_motion: None,
            intervals: Vec::with_capacity(128),
        }
    }

    pub fn poll_time(&mut self, elapsed: Duration) {
        self.max_state_us = self.max_state_us.max(elapsed.as_micros());
    }
    pub fn controls_time(&mut self, elapsed: Duration) {
        self.max_update_us = self.max_update_us.max(elapsed.as_micros());
    }

    pub fn frame(
        &mut self,
        ui: &Egui,
        frames: u64,
        before: Instant,
        render: Duration,
        animate: bool,
        new_touch: bool,
    ) {
        if !self.installed && (animate || ui.app.touching()) {
            let t = Instant::now();
            // Exclude a stationary finger or a pause between gestures.
            if let Some(prev) = self
                .last_motion
                .replace(t)
                .filter(|_| self.previous_continuous && !new_touch)
            {
                self.intervals.push(t.duration_since(prev).as_micros());
            }
            self.max_render_us = self.max_render_us.max(render.as_micros());
            self.render_us += render.as_micros();
            self.motion_frames += 1;
            self.motion_us += before.elapsed().as_micros();
        }
        if !self.full {
            println!(
                "frame={frames} render_us={} total_us={}",
                render.as_micros(),
                before.elapsed().as_micros()
            );
        }
    }

    pub fn capture(
        &mut self,
        output: &Panel<'_>,
        ui: &Egui,
        pixels: &mut [Pixel],
        frames: u64,
        snapshot: &StationState,
    ) -> Result<()> {
        if frames == 1
            && !self.installed
            && self.generation == 0
            && ui.app.navigation.page == Page::Sensors
        {
            output.read_front(pixels)?;
            save(Path::new("."), "first", pixels)?;
        }
        if !self.ready
            && snapshot.sensors.temperature.status == Some(Status::Collecting)
            && ui.app.navigation.page == Page::Sensors
        {
            if !self.installed && self.generation == 0 {
                output.read_front(pixels)?;
                save(Path::new("."), "ready", pixels)?;
            }
            self.ready = true;
        }
        Ok(())
    }

    pub fn settle(&mut self, ui: &Egui, frames: u64, redraw: bool, animate: bool) {
        self.previous_continuous = animate || (redraw && ui.app.touching());
        if self
            .last_motion
            .is_some_and(|t| t.elapsed() > Duration::from_millis(120))
            || self.intervals.len() >= 120
        {
            if self.intervals.len() >= 3 {
                self.intervals.sort_unstable();
                let n = self.intervals.len();
                println!(
                    "timing page={:?} n={n} median_us={} p95_us={} longest_us={} flips={} render_max_us={max_render_us} poll_max_us={max_state_us} controls_max_us={max_update_us}",
                    ui.app.navigation.page,
                    self.intervals[n / 2],
                    self.intervals[(n - 1) * 95 / 100],
                    self.intervals[n - 1],
                    frames.saturating_sub(1),
                    max_render_us=self.max_render_us, max_state_us=self.max_state_us, max_update_us=self.max_update_us
                );
            }
            self.intervals.clear();
            self.last_motion = None;
            self.max_render_us = 0;
            self.max_state_us = 0;
            self.max_update_us = 0;
        }
    }

    pub fn report(
        &self,
        output: &Panel<'_>,
        ui: &Egui,
        lcd: &mut Lcd,
        system: Option<&System>,
        samples: &mut Samples,
        input: &TouchInput,
    ) -> Result<()> {
        let frames = lcd.frames();
        if samples.take_dirty() && !self.installed {
            let snapshot = samples.snapshot();
            let actions = input.releases;
            let s = &snapshot.sensors;
            let sample = format!(
                "sample={} at={} co2={} temperature={} humidity={} tvoc={} elapsed_ms={} {}",
                json!(snapshot.cycle),
                json!(s.co2.sampled_ms),
                json!(s.co2.value),
                json!(s.temperature.value),
                json!(s.humidity.value),
                json!(s.tvoc.value),
                self.start.elapsed().as_millis(),
                metrics()?
            );
            if let Some(system) = system {
                let c = &system.backlight;
                let fb = lcd.framebuffer(|| output.verify_scanout())?;
                let held = u8::from(lcd.held());
                let health = format!(
                    "{sample} frames={frames} touches={actions} page={:?} selected={} window={} slot={} fb={fb} renderer=mali held={held} readbacks={readbacks} mode={:?} light={} auto={} lux={:?} key={} save_error={} power={:?} charge={} percent={} clock={} motion_frames={motion_frames} motion_us={motion_us} render_us={render_us} flips={} generation={generation}\n",
                    ui.app.navigation.page, KEYS[ui.app.navigation.selected], ui.app.history.window.name(), ui.app.history.cursor,
                    ui.app.screen.mode,c.actual,ui.app.screen.prefs.automatic,c.lux,system.short_presses,ui.app.screen.save_error,ui.app.power,ui.app.supply == Some(air_display::system::Supply::Charging),ui.app.screen.prefs.percent,ui.app.screen.unix,frames.saturating_sub(1),
                    readbacks=self.readbacks, motion_frames=self.motion_frames, motion_us=self.motion_us, render_us=self.render_us, generation=self.generation
                );
                fs::write("panel.next", health)?;
                fs::rename("panel.next", "panel.health")?;
            } else {
                println!("{sample}");
            }
        }
        Ok(())
    }

    pub fn check_scanout(
        &mut self,
        output: &Panel<'_>,
        ui: &Egui,
        pixels: &mut [Pixel],
    ) -> Result<()> {
        let view = (
            ui.app.navigation.page,
            ui.app.navigation.selected,
            ui.app.history.window,
            ui.app.screen.mode,
        );
        if self.checked_view != Some(view) || self.last_check.elapsed() >= Duration::from_secs(15) {
            output.read_front(pixels)?;
            self.readbacks += 1;
            self.checked_view = Some(view);
            self.last_check = Instant::now();
        }
        Ok(())
    }

    pub fn end(&self, frames: u64, actions: u64) -> Result<()> {
        println!(
            "end frames={frames} releases={actions} elapsed_ms={} {}",
            self.start.elapsed().as_millis(),
            metrics()?
        );
        Ok(())
    }
}

// Only the existing LCD owner may run this explicit USB check. Exercise the
// normal controls with isolated preferences, then restore the previous level.
pub(super) fn verify_backlight(backlight: &mut Backlight, saved: Preferences) -> Result<String> {
    let mut trial = App::co2();
    trial.screen = Screen::new(saved, backlight.applied());
    trial.navigation.page = Page::Light;
    let tap = |nav: &mut App, x, y| {
        nav.input(Pointer::button(x, y, true));
        nav.input(Pointer::button(x, y, false));
    };
    if trial.screen.prefs.automatic {
        tap(&mut trial, 545., 379.);
    }
    tap(&mut trial, 174., 479.);
    let manual = trial.screen.brightness();
    if manual != 51 || trial.screen.prefs.automatic {
        return Err("manual slider failed".into());
    }
    let dir = Path::new(device_paths::CONFIG).join(format!(".screen-test-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let round_trip = trial
        .screen
        .prefs
        .save(&dir)
        .and_then(|_| Preferences::load(&dir, ""));
    let _ = fs::remove_file(dir.join("display.json"));
    fs::remove_dir(&dir)?;
    if round_trip? != trial.screen.prefs {
        return Err("profile round trip failed".into());
    }
    let before = backlight.applied();
    let test = (|| -> Result<()> {
        backlight.apply(manual)?;
        if backlight::read_actual()? != manual {
            return Err("manual readback failed".into());
        }
        trial.power_key(true, Duration::ZERO);
        trial.power_key(false, Duration::from_millis(160));
        backlight.apply(trial.screen.brightness())?;
        if backlight::read_actual()? != 5 {
            return Err("screen dimming failed".into());
        }
        tap(&mut trial, 545., 379.);
        backlight.apply(trial.screen.brightness())?;
        if backlight::read_actual()? != manual
            || trial.screen.prefs.automatic
            || trial.screen.mode != Mode::Active
        {
            return Err("touch wake failed".into());
        }
        Ok(())
    })();
    backlight.apply(before)?;
    if backlight::read_actual()? != before {
        return Err("initial brightness not restored".into());
    }
    test?;
    Ok(format!(
        "PASS profile=ok manual={manual} dim=5 wake={manual} restored={before}"
    ))
}

fn metrics() -> Result<String> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    let fields: Vec<_> = stat.split_whitespace().collect();
    let ticks = fields[13].parse::<u64>()? + fields[14].parse::<u64>()?;
    let status = fs::read_to_string("/proc/self/status")?;
    let peak = status
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("?");
    Ok(format!("ticks={ticks} peak_kib={peak}"))
}
