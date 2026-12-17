//! Save the framebuffer the CGS1 controller is scanning out as a PNG.
//! Maps the buffer read-only and never sets a mode, flips or opens input.
//! Usage: scanout_snapshot OUT.png [UNIX_MS]. With UNIX_MS it waits until that
//! wall-clock time, so captures can line up with a quarter boundary.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("scanout_snapshot requires CGS1 Linux");
    std::process::exit(2);
}

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use drm::control::Device;
    use std::{
        fs,
        os::fd::{AsFd, AsRawFd, BorrowedFd},
        thread::sleep,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    struct Card(fs::File);
    impl AsFd for Card {
        fn as_fd(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
    }
    impl drm::Device for Card {}
    impl Device for Card {}

    const SIDE: u32 = 720;
    const PITCH: usize = SIDE as usize * 4;
    let now_ms = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    };

    let mut args = std::env::args().skip(1);
    let out = args.next().ok_or("missing OUT.png")?;
    if fs::symlink_metadata(&out).is_ok() {
        return Err("output already exists".into());
    }
    if let Some(at) = args.next() {
        let at: u64 = at.parse()?;
        let wait = at.checked_sub(now_ms()).ok_or("capture time has passed")?;
        if wait > 3_600_000 {
            return Err("capture time is more than an hour away".into());
        }
        sleep(Duration::from_millis(wait));
    }

    let card = Card(fs::File::open("/dev/dri/card0")?);
    let res = card.resource_handles()?;
    let &[crtc] = res.crtcs() else {
        return Err("expected a single controller".into());
    };
    let c = card.get_crtc(crtc)?;
    if c.mode().map(|m| m.size()) != Some((SIDE as u16, SIDE as u16)) {
        return Err("unexpected scanout mode".into());
    }
    let fb = c.framebuffer().ok_or("no scanout")?;
    let info = card.get_framebuffer(fb)?;
    if info.size() != (SIDE, SIDE) || info.bpp() != 32 || info.pitch() as usize != PITCH {
        return Err(format!(
            "unexpected framebuffer {:?} bpp={} pitch={}",
            info.size(),
            info.bpp(),
            info.pitch()
        )
        .into());
    }
    // GETFB only returns a handle to root or the DRM master.
    let handle = info.buffer().ok_or("no buffer handle; run as root")?;
    let taken = now_ms();
    let pixels = read_mapped(&card, handle.into(), PITCH * SIDE as usize);
    card.close_buffer(handle)?;
    let pixels = pixels?;

    // XRGB8888 little endian: bytes are B, G, R, X.
    let rgb: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&out)?;
    let mut png = png::Encoder::new(std::io::BufWriter::new(file), SIDE, SIDE);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(&rgb)?;
    println!("taken_ms={taken} fb={} out={out}", u32::from(fb));
    return Ok(());

    /// Copies a dumb buffer through a read-only shared mapping of the card.
    #[allow(unsafe_code)]
    fn read_mapped(card: &Card, handle: u32, len: usize) -> std::io::Result<Vec<u8>> {
        #[repr(C)]
        struct MapDumb {
            handle: u32,
            pad: u32,
            offset: u64,
        }
        // DRM_IOCTL_MODE_MAP_DUMB = _IOWR('d', 0xB3, struct drm_mode_map_dumb)
        const MAP_DUMB: libc::c_ulong = 0xC010_64B3;
        let fd = card.0.as_raw_fd();
        let mut map = MapDumb {
            handle,
            pad: 0,
            offset: 0,
        };
        // SAFETY: MapDumb matches struct drm_mode_map_dumb and outlives the call.
        if unsafe { libc::ioctl(fd, MAP_DUMB as _, &mut map) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: a fresh read-only mapping of `len` bytes at the offset the
        // kernel just returned. It is copied out and unmapped before returning.
        unsafe {
            let ptr = libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fd,
                map.offset as libc::off_t,
            );
            if ptr == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error());
            }
            let copy = std::slice::from_raw_parts(ptr as *const u8, len).to_vec();
            libc::munmap(ptr, len);
            Ok(copy)
        }
    }
}
