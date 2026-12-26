//! Startup artwork, shared by the LCD and the desktop preview.
use super::{icons, layers::PANEL_BACKGROUND};
use crate::{Pixel, Result, SIDE};
use std::time::Duration;

const WIDTH: usize = 204;
const HEIGHT: usize = 48;
const HOLD: Duration = Duration::from_millis(640);
const SPREAD: Duration = Duration::from_millis(1040);
const FRAME: Duration = Duration::from_millis(20);
pub const BOOT_DURATION: Duration = Duration::from_secs(3);

// Cuts through transparent columns of the original 204 × 48 wordmark.
// Leave two increments between LOCAL and AIR.
const CUTS: [usize; 9] = [0, 21, 49, 74, 103, 131, 166, 177, WIDTH];
const OFFSETS: [f32; 8] = [-4., -3., -2., -1., 0., 2., 3., 4.];

/// Only the white lettering's alpha mask is needed between frames.
pub struct BootLogo {
    mask: Vec<u8>,
    next: Duration,
}

impl BootLogo {
    pub fn new(pixels: &mut [Pixel]) -> Result<Self> {
        let wordmark = icons::load(icons::artwork!("local-air"), None)?;
        if (wordmark.width() as usize, wordmark.height() as usize) != (WIDTH, HEIGHT) {
            return Err("invalid boot wordmark dimensions".into());
        }
        let logo = Self {
            mask: wordmark.pixels().iter().map(|p| p.alpha()).collect(),
            next: HOLD + FRAME,
        };
        pixels.fill(PANEL_BACKGROUND);
        logo.paint(pixels, 0.)?;
        Ok(logo)
    }

    /// Absolute deadline from startup. No redraws during either hold.
    pub fn next_frame(&self) -> Duration {
        self.next
    }

    pub fn advance(&mut self, pixels: &mut [Pixel], elapsed: Duration) -> Result<bool> {
        if elapsed < self.next || self.next == BOOT_DURATION {
            return Ok(false);
        }
        let motion = (elapsed - HOLD).min(SPREAD);
        self.paint(pixels, easing(motion.as_secs_f32() / SPREAD.as_secs_f32()))?;
        self.next = if motion == SPREAD {
            BOOT_DURATION
        } else {
            HOLD + FRAME * (1 + (motion.as_millis() / FRAME.as_millis()) as u32)
        };
        Ok(true)
    }

    fn paint(&self, pixels: &mut [Pixel], amount: f32) -> Result<()> {
        if pixels.len() != SIDE * SIDE {
            return Err("invalid BGRA buffer".into());
        }
        let top = (SIDE - HEIGHT) / 2 * SIDE;
        let band = &mut pixels[top..top + HEIGHT * SIDE];
        band.fill(PANEL_BACKGROUND);
        for (pair, offset) in CUTS.windows(2).zip(OFFSETS) {
            let x = ((SIDE - WIDTH) / 2 + pair[0]) as f32 + offset * 14.28 * amount;
            let fraction = (x.fract() * 256.).round() as u32;
            for (row, dst) in self
                .mask
                .as_chunks::<WIDTH>()
                .0
                .iter()
                .zip(band.as_chunks_mut::<SIDE>().0)
            {
                let src = &row[pair[0]..pair[1]];
                // Blend adjacent columns for fractional shifts, including the trailing edge.
                let mut prev = 0;
                for (&a, pixel) in src.iter().chain([&0]).zip(&mut dst[x as usize..]) {
                    let alpha = (prev * fraction + u32::from(a) * (256 - fraction) + 128) >> 8;
                    prev = u32::from(a);
                    if alpha != 0 {
                        for channel in &mut pixel[..3] {
                            let bg = u32::from(*channel);
                            *channel = (bg + ((255 - bg) * alpha + 127) / 255) as u8;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

// Same cubic-bezier(.38, 0, .14, 1) as the installation preview.
fn easing(time: f32) -> f32 {
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let t = (lo + hi) / 2.;
        let x = 3. * t * (1. - t) * (0.38 * (1. - t) + 0.14 * t) + t * t * t;
        if x < time {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) / 2.;
    t * t * (3. - 2. * t)
}

pub fn render_boot(pixels: &mut [Pixel]) -> Result<()> {
    BootLogo::new(pixels).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(pixels: &[Pixel]) -> (usize, usize) {
        let band = &pixels[(SIDE - HEIGHT) / 2 * SIDE..(SIDE + HEIGHT) / 2 * SIDE];
        let mut left = SIDE;
        let mut right = 0;
        for (i, &pixel) in band.iter().enumerate() {
            if pixel[2] >= 128 {
                left = left.min(i % SIDE);
                right = right.max(i % SIDE);
            }
        }
        (left, right)
    }

    #[test]
    fn wordmark_spreads_once_and_stays_centered() {
        let mut pixels = vec![[0; 4]; SIDE * SIDE];
        let mut logo = BootLogo::new(&mut pixels).unwrap();
        for row in logo.mask.as_chunks::<WIDTH>().0 {
            for &cut in &CUTS[1..8] {
                assert_eq!(row[cut], 0);
            }
        }
        assert!(!logo.advance(&mut pixels, HOLD).unwrap());
        let mut previous = span(&pixels);
        assert_eq!(previous, (258, 461));
        for n in 1..=52 {
            let at = HOLD + FRAME * n;
            assert_eq!(logo.next_frame(), at);
            assert!(logo.advance(&mut pixels, at).unwrap());
            let (left, right) = span(&pixels);
            assert!(left <= previous.0 && right >= previous.1);
            assert!((left + right).abs_diff(SIDE - 1) <= 1);
            previous = (left, right);
        }
        assert_eq!(previous, (201, 518));
        assert_eq!(logo.next_frame(), BOOT_DURATION);
        assert!(!logo.advance(&mut pixels, BOOT_DURATION).unwrap());

        // A delayed refresh still lands on the same final frame without trails.
        let mut skipped = vec![[0; 4]; SIDE * SIDE];
        let mut other = BootLogo::new(&mut skipped).unwrap();
        assert!(other.advance(&mut skipped, Duration::from_secs(2)).unwrap());
        assert_eq!(other.next_frame(), BOOT_DURATION);
        assert!(pixels == skipped);
    }
}
