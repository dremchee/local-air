//! DRM and EGL share the same open card, including its GEM handle namespace.
#[allow(unsafe_code)]
mod egl;
#[cfg(feature = "gpu-lcd")]
#[path = "../../../../examples/gpu_bench/lcd.rs"]
pub(in crate::device::panel) mod lcd;
#[allow(unsafe_code)]
mod renderer;
use super::{screen, Card, Panel};
use air_display::{Result, SIDE};
use drm::{
    buffer::{self, Buffer, DrmFourcc},
    control::{crtc, framebuffer, Device, Event, PageFlipFlags},
};

use std::{
    cell::Cell,
    fs::File,
    io::{self, Write},
    num::NonZeroU32,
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

#[derive(Clone, Copy)]
pub(super) struct Front {
    pub(super) fb: framebuffer::Handle,
    handle: u32,
    pitch: u32,
}

impl Front {
    pub(super) fn read(self, card: &Card, pixels: &mut [air_display::Pixel]) -> Result<()> {
        use std::os::fd::AsRawFd;
        egl::copy_front(card.0.as_raw_fd(), self.handle, self.pitch as usize, pixels)
    }
}

struct Scanout {
    card: Card,
    original: crtc::Info,
    buffers: Vec<(buffer::Handle, u32, framebuffer::Handle)>,
    bound: bool,
    pending: bool,
    #[cfg(feature = "gpu-lcd")]
    inject_failure: Rc<Cell<bool>>,
    log: Option<File>,
    active: Rc<Cell<Option<Front>>>,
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
        if let Some(log) = self.log.as_mut() {
            writeln!(log, "gbm_fb={} pitch={}", u32::from(fb), bo.pitch)?;
        }
        Ok(fb)
    }
    fn wait_for_flip(&mut self) -> Result<()> {
        let crtc = self.original.handle();
        let deadline = Instant::now() + Duration::from_millis(90);
        while Instant::now() < deadline {
            match self.card.receive_events() {
                Ok(mut events) => {
                    if events.any(|e| matches!(e, Event::PageFlip(f) if f.crtc == crtc)) {
                        self.pending = false;
                        return Ok(());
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
}
impl egl::Presenter for Scanout {
    fn present(&mut self, handle: u32, pitch: u32) -> Result<()> {
        let bo = NonZeroU32::new(handle).ok_or("invalid GBM handle")?.into();
        let fb = self.register(GbmBuffer { handle: bo, pitch })?;
        if !self.bound {
            self.bound = true;
            self.bind(fb)?;
        } else {
            let crtc = self.original.handle();
            self.card.page_flip(crtc, fb, PageFlipFlags::EVENT, None)?;
            self.pending = true;
            #[cfg(feature = "gpu-lcd")]
            if self.inject_failure.replace(false) {
                return Err("simulated failure with flip in flight".into());
            }
            self.wait_for_flip()?;
            self.verify(fb)?;
        }
        self.active.set(Some(Front { fb, handle, pitch }));
        Ok(())
    }
    fn restore(&mut self) -> Result<()> {
        // The driver can complete a late flip while both GBM buffers are
        // still locked. Drain its event before handing this fd back to CPU.
        if self.pending {
            if let Err(e) = self.wait_for_flip() {
                air_journal::report!("GPU drain: {e}");
            }
        }
        if self.bound {
            self.bind(
                self.original
                    .framebuffer()
                    .ok_or("missing software framebuffer")?,
            )?;
        }
        self.active.set(None);
        for &(_, _, fb) in &self.buffers {
            self.card.destroy_framebuffer(fb)?;
        }
        Ok(())
    }
}

fn target(
    panel: &Panel<'_>,
    log: Option<File>,
    #[cfg(feature = "gpu-lcd")] inject_failure: Rc<Cell<bool>>,
) -> Result<egl::Target> {
    panel.verify_scanout()?;
    let output = Scanout {
        card: Card(panel.card.0.try_clone()?),
        original: screen(&panel.card)?,
        buffers: Vec::new(),
        bound: false,
        pending: false,
        #[cfg(feature = "gpu-lcd")]
        inject_failure,
        log,
        active: panel.gpu_fb.clone(),
    };
    Ok((panel.card.0.try_clone()?, Box::new(output)))
}

pub(in crate::device::panel) fn attach(
    panel: &Panel<'_>,
    ui: air_display::Egui,
) -> Result<air_display::Egui> {
    let output = target(
        panel,
        None,
        #[cfg(feature = "gpu-lcd")]
        Rc::new(Cell::new(false)),
    )?;
    Ok(ui.with_gpu(renderer::Live::new(Some(output))?))
}
