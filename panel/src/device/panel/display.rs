//! DRM card, scanout checks and the double-buffered panel surface.
use super::*;
#[cfg(all(feature = "gpu", target_env = "gnu", target_arch = "arm"))]
#[path = "gpu/mod.rs"]
pub(super) mod gpu;

pub(super) struct Card(fs::File);
impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
impl drm::Device for Card {}
impl ControlDevice for Card {}

pub(super) fn screen(card: &Card) -> Result<crtc::Info> {
    let res = card.resource_handles()?;
    let &[id] = res.crtcs() else {
        return Err("expected one CGS1 display".into());
    };
    Ok(card.get_crtc(id)?)
}

pub(super) fn geometry() -> Result<()> {
    for (name, expected) in [
        ("virtual_size", "720,720"),
        ("bits_per_pixel", "32"),
        ("pan", "0,0"),
        ("stride", "2880"),
        ("rotate", "0"),
        ("state", "0"),
    ] {
        if fs::read_to_string(format!("/sys/class/graphics/fb0/{name}"))?.trim() != expected {
            return Err(format!("invalid framebuffer {name}").into());
        }
    }
    Ok(())
}

/// Read the live controller without opening the touchscreen or binding a buffer.
pub fn scanout() -> Result<()> {
    let c = screen(&Card(fs::File::open("/dev/dri/card0")?))?;
    println!(
        "mode={:?} framebuffer={:?}",
        c.mode().map(|m| m.size()),
        c.framebuffer()
    );
    Ok(())
}

pub fn inspect() -> Result<()> {
    let raw = touch::input()?;
    geometry()?;
    let card = Card(fs::File::open("/dev/dri/card0")?);
    let c = screen(&card)?;
    println!("connectors={:?}", card.resource_handles()?.connectors());
    println!(
        "input={:?} mode={:?} framebuffer={:?}",
        raw.name(),
        c.mode().map(|m| m.size()),
        c.framebuffer()
    );
    Ok(())
}

pub(super) type Surface<'a> = (DumbMapping<'a>, framebuffer::Handle);

pub(super) fn allocate<'a>(card: &Card, slot: &'a mut Option<DumbBuffer>) -> Result<Surface<'a>> {
    let db = slot.insert(card.create_dumb_buffer((720, 720), DrmFourcc::Xrgb8888, 32)?);
    if db.pitch() != 2880 {
        return Err("unexpected pitch".into());
    }
    let fb = card.add_framebuffer(db, 24, 32)?;
    let mapped = card.map_dumb_buffer(db)?;
    if mapped.len() < SIDE * SIDE * 4 {
        return Err("short scanout".into());
    }
    Ok((mapped, fb))
}

pub(super) struct Panel<'a> {
    pub(super) card: Card,
    pub(super) fb: Option<fs::File>,
    // The storage belongs to run(), so the mapping cannot outlive the buffer.
    pub(super) storage: Option<&'a mut [Option<DumbBuffer>; 2]>,
    pub(super) dedicated: Option<Surface<'a>>,
    pub(super) back: Option<Surface<'a>>,
    pub(super) crtc: crtc::Handle,
    pub(super) flips: u64,
    #[cfg(all(feature = "gpu", target_env = "gnu", target_arch = "arm"))]
    gpu_fb: std::rc::Rc<std::cell::Cell<Option<framebuffer::Handle>>>,
}
impl<'a> Panel<'a> {
    pub(super) fn open(storage: &'a mut [Option<DumbBuffer>; 2], drm_only: bool) -> Result<Self> {
        let fb = if drm_only {
            None
        } else {
            geometry()?;
            Some(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open("/dev/fb0")?,
            )
        };
        use std::os::unix::fs::OpenOptionsExt;
        let card = Card(
            fs::OpenOptions::new()
                .custom_flags(libc::O_NONBLOCK)
                .read(true)
                .write(true)
                .open("/dev/dri/card0")?,
        );
        let c = screen(&card)?;
        println!(
            "handoff mode={:?} fb={:?}",
            c.mode().map(|m| m.size()),
            c.framebuffer()
        );
        Ok(Self {
            card,
            fb,
            storage: Some(storage),
            crtc: c.handle(),
            back: None,
            flips: 0,
            #[cfg(all(feature = "gpu", target_env = "gnu", target_arch = "arm"))]
            gpu_fb: Default::default(),
            dedicated: None,
        })
    }

    pub(super) fn present(&mut self, pixels: &[Pixel]) -> Result<()> {
        let bytes = pixels.as_flattened();
        if let Some((mapped, handle)) = &mut self.back {
            mapped[..bytes.len()].copy_from_slice(bytes);
            let target = *handle;
            match self
                .card
                .page_flip(self.crtc, target, drm::control::PageFlipFlags::EVENT, None)
            {
                Ok(()) => {
                    // Only one flip is in flight. Never reuse a front buffer before
                    // completion. A nonblocking fd bounds errors on older kernels.
                    let deadline = Instant::now() + Duration::from_millis(90);
                    while Instant::now() < deadline {
                        match self.card.receive_events() {
                            Ok(mut events) => {
                                if events.any(|e| matches!(e, drm::control::Event::PageFlip(_))) {
                                    std::mem::swap(&mut self.dedicated, &mut self.back);
                                    self.flips += 1;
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
                    if self.card.get_crtc(self.crtc)?.framebuffer() != Some(target) {
                        return Err("display flip stalled".into());
                    }
                    // Some vendor kernels switch buffers but omit the event.
                    self.dedicated = self.back.take();
                    eprintln!("no completion event, keeping active buffer");
                    return Ok(());
                }
                Err(e) => {
                    eprintln!("page flip unavailable, keeping active buffer: {e}");
                    self.back = None;
                }
            }
        }
        if let Some((mapped, _)) = &mut self.dedicated {
            mapped[..bytes.len()].copy_from_slice(bytes);
            return Ok(());
        }
        // bind_scanout takes the storage on the first presentation, even
        // when a trial has to fall back to fb0.
        if self.storage.is_none() {
            return Ok(self
                .fb
                .as_ref()
                .ok_or("no dedicated framebuffer")?
                .write_all_at(bytes, 0)?);
        }
        // Reading fb0 back does not prove that the controller scans it out.
        // Prefer a dedicated KMS buffer and verify its ID on the active CRTC.
        if let Err(e) = self.bind_scanout(bytes) {
            let Some(fb) = &self.fb else {
                return Err(format!("panel requires dedicated DRM scanout: {e}").into());
            };
            eprintln!("KMS unavailable: {e}");
            let c = screen(&self.card)?;
            if c.mode().map(|m| m.size()) != Some((720, 720)) || c.framebuffer().is_none() {
                return Err("no active screen".into());
            }
            let mut check = vec![0; bytes.len()];
            fb.write_all_at(bytes, 0)?;
            fb.read_exact_at(&mut check, 0)?;
            if check != bytes {
                return Err("fb0 readback failed".into());
            }
            println!(
                "verified fb0 readback fb={:?}, visibility unknown",
                c.framebuffer()
            );
        }
        Ok(())
    }
    // A running render loop alone does not prove that the display controller
    // is still scanning our buffer. Check the binding on each dev heartbeat.
    pub(super) fn verify_scanout(&self) -> Result<u32> {
        let (_, fb) = self.dedicated.as_ref().ok_or("no dedicated framebuffer")?;
        let fb = *fb;
        #[cfg(all(feature = "gpu", target_env = "gnu", target_arch = "arm"))]
        let fb = self.gpu_fb.get().unwrap_or(fb);
        let active = screen(&self.card)?;
        if active.framebuffer() != Some(fb) || active.mode().map(|m| m.size()) != Some((720, 720)) {
            return Err("LCD lost the active framebuffer".into());
        }
        Ok(fb.into())
    }

    // Reading uncached DRM memory is much slower than writing it. Check a
    // few lines per idle iteration and restart if a new frame is presented.
    pub(super) fn verify_rows(&self, pixels: &[Pixel], row: usize) -> Result<usize> {
        let (mapped, _) = self.dedicated.as_ref().ok_or("no dedicated framebuffer")?;
        let end = (row + 8).min(SIDE);
        let range = row * SIDE * 4..end * SIDE * 4;
        if mapped[range.clone()] != pixels.as_flattened()[range] {
            return Err("displayed pixels differ from the rendered frame".into());
        }
        Ok(end)
    }

    pub(super) fn bind_scanout(&mut self, bytes: &[u8]) -> Result<()> {
        let c = screen(&self.card)?;
        let res = self.card.resource_handles()?;
        let &[id] = res.connectors() else {
            return Err("unexpected connector count".into());
        };
        let mode = if let Some(mode) = c.mode().filter(|m| m.size() == (720, 720)) {
            mode
        } else {
            *self
                .card
                .get_connector(id, true)?
                .modes()
                .iter()
                .find(|m| m.size() == (720, 720))
                .ok_or("missing panel mode")?
        };
        let [front, back] = self.storage.take().ok_or("already bound")?;
        let (mut mapped, fb) = allocate(&self.card, front)?;
        mapped[..bytes.len()].copy_from_slice(bytes);
        if mapped[..bytes.len()] != *bytes {
            return Err("DRM readback failed".into());
        }
        self.card
            .set_crtc(c.handle(), Some(fb), (0, 0), &[id], Some(mode))?;
        if screen(&self.card)?.framebuffer() != Some(fb) {
            return Err("scanout failed".into());
        }
        self.dedicated = Some((mapped, fb));
        match allocate(&self.card, back) {
            Ok(surface) => self.back = Some(surface),
            Err(e) => eprintln!("second buffer unavailable: {e}"),
        }
        println!("verified DRM readback fb={fb:?}");
        Ok(())
    }
}
