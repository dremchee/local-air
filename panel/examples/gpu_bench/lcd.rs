//! One supervised startup trial, then hand the device back to the normal panel.
#[allow(unsafe_code)]
#[path = "egl.rs"]
mod egl;
#[allow(unsafe_code)]
#[path = "renderer.rs"]
mod renderer;
// The readback mode and rapidly toggling battery are offscreen only.
#[allow(dead_code)]
#[path = "scene.rs"]
mod scene;

use super::{screen, station_panel::Session, Card, Panel};
use air_display::{history::Window, Result, SIDE};
use drm::{
    buffer::{self, Buffer, DrmFourcc},
    control::{crtc, framebuffer, Device, Event, PageFlipFlags},
};
use scene::{Mode, Scene};
use std::{
    cell::Cell,
    fs::{self, File},
    io::{self, Write},
    num::NonZeroU32,
    os::unix::fs::OpenOptionsExt,
    rc::Rc,
    thread::sleep,
    time::{Duration, Instant},
};

struct GbmBuffer {
    handle: buffer::Handle,
    pitch: u32,
}
impl Buffer for GbmBuffer {
    fn size(&self) -> (u32, u32) {
        (SIDE as u32, SIDE as u32)
    }
    fn format(&self) -> DrmFourcc {
        DrmFourcc::Xrgb8888
    }
    fn pitch(&self) -> u32 {
        self.pitch
    }
    fn handle(&self) -> buffer::Handle {
        self.handle
    }
}

struct Scanout {
    card: Card,
    original: crtc::Info,
    buffers: Vec<(buffer::Handle, u32, framebuffer::Handle)>,
    bound: bool,
    log: File,
}

impl Scanout {
    fn bind(&self, fb: framebuffer::Handle) -> Result<()> {
        let resources = self.card.resource_handles()?;
        let &[connector] = resources.connectors() else {
            return Err("expected one connector".into());
        };
        let mode = self.original.mode().ok_or("missing LCD mode")?;
        self.card.set_crtc(
            self.original.handle(),
            Some(fb),
            (0, 0),
            &[connector],
            Some(mode),
        )?;
        self.verify(fb)
    }

    fn verify(&self, fb: framebuffer::Handle) -> Result<()> {
        let active = self.card.get_crtc(self.original.handle())?;
        if active.framebuffer() != Some(fb) || active.mode() != self.original.mode() {
            return Err("unexpected scanout".into());
        }
        Ok(())
    }

    fn register(&mut self, bo: GbmBuffer) -> Result<framebuffer::Handle> {
        if let Some(&(_, pitch, fb)) = self.buffers.iter().find(|b| b.0 == bo.handle) {
            if pitch != bo.pitch {
                return Err("GBM pitch changed".into());
            }
            return Ok(fb);
        }
        let fb = self.card.add_framebuffer(&bo, 24, 32)?;
        self.buffers.push((bo.handle, bo.pitch, fb));
        writeln!(self.log, "gbm_fb={} pitch={}", u32::from(fb), bo.pitch)?;
        Ok(fb)
    }
}
impl egl::Presenter for Scanout {
    fn present(&mut self, handle: u32, pitch: u32) -> Result<()> {
        let handle = NonZeroU32::new(handle).ok_or("invalid GBM handle")?.into();
        let fb = self.register(GbmBuffer { handle, pitch })?;
        if !self.bound {
            self.bound = true;
            return self.bind(fb);
        }
        let crtc = self.original.handle();
        self.card.page_flip(crtc, fb, PageFlipFlags::EVENT, None)?;
        let deadline = Instant::now() + Duration::from_millis(90);
        while Instant::now() < deadline {
            match self.card.receive_events() {
                Ok(mut events) => {
                    if events.any(|e| matches!(e, Event::PageFlip(f) if f.crtc == crtc)) {
                        return self.verify(fb);
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e.into()),
            }
            sleep(Duration::from_micros(450));
        }
        Err("GBM flip timed out".into())
    }
    fn restore(&mut self) -> Result<()> {
        if self.bound {
            self.bind(
                self.original
                    .framebuffer()
                    .ok_or("missing software framebuffer")?,
            )?;
        }
        for &(_, _, fb) in &self.buffers {
            self.card.destroy_framebuffer(fb)?;
        }
        Ok(())
    }
}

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
    for scene in [Scene::Light, Scene::Swipe, Scene::History(Window::Day)] {
        for mode in [Mode::Cpu, Mode::Gbm] {
            if session.stop_reason()?.is_some() || Instant::now() >= deadline {
                return Err("LCD trial interrupted".into());
            }
            writeln!(
                log,
                "start scene={scene:?} mode={mode:?} elapsed_ms={}",
                began.elapsed().as_millis()
            )?;
            let target: Option<egl::Target> = if mode == Mode::Gbm {
                let output = Scanout {
                    card: Card(panel.card.0.try_clone()?),
                    original: screen(&panel.card)?,
                    buffers: Vec::new(),
                    bound: false,
                    log: log.try_clone()?,
                };
                Some((panel.card.0.try_clone()?, Box::new(output)))
            } else {
                None
            };
            let mut ui = scene.setup(mode, Rc::new(Cell::new(false)), target)?;
            let mut times = Vec::with_capacity(FRAMES);
            let mut last = Instant::now();
            for i in 0_usize..=FRAMES + 2 {
                if Instant::now() >= deadline || std::path::Path::new("panel.stop").try_exists()? {
                    return Err("LCD trial interrupted".into());
                }
                scene.step(&mut ui, (i.saturating_sub(2) * 40).div_ceil(FRAMES));

                ui.render(&mut pixels)?;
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
            drop(ui);
            let restored = panel.verify_scanout()?;
            times.sort_unstable();
            let fps = 1_000_000. * times.len() as f64 / times.iter().sum::<u128>() as f64;
            writeln!(log,
                "scene={scene:?} mode={mode:?} flips={} p50_us={} p95_us={} max_us={} fps={fps:.1} cpu_fb={restored}",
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
