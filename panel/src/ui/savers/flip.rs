//! Split-flap clock. The old top rotates towards the viewer, then the
//! underside of that same flap reveals the lower half of the new number.
use super::{Pixel, SIDE};
use std::time::Duration;

// QFlipable runs a linear -180° rotation, then drops the page 10 ms later.
pub(super) const TURN_SECONDS: f32 = 0.4;
pub(super) const PAGE_LIFETIME: Duration = Duration::from_millis(410);
// axis.svg covers one scanline on either side of the fold.
pub(super) const SEAM_HALF: usize = 1;
pub(super) const FOCAL_LENGTH: f32 = 1024.;

#[derive(Default)]
pub(super) struct Flap {
    previous: Vec<Pixel>,
    value: Option<u16>,
    started: Option<Duration>,
}

#[derive(Clone, Copy)]
pub(super) struct Card {
    pub(super) x: usize,
    pub(super) hinge: usize,
    pub(super) width: usize,
    pub(super) half: usize,
}

impl Card {
    // The 318 px hinge overhangs the 312 px card by 3 px on either side.
    // Keep both 14 px caps out of the moving surface.
    pub(super) const HOUR: Self = Self {
        x: 45,
        hinge: 360,
        width: 290,
        half: 151,
    };
    pub(super) const MINUTE: Self = Self {
        x: 385,
        ..Self::HOUR
    };

    fn row(self, y: usize) -> std::ops::Range<usize> {
        let start = (self.hinge - self.half + y) * SIDE + self.x;
        start..start + self.width
    }
}

impl Flap {
    pub(super) fn moving(&self) -> bool {
        self.started.is_some()
    }

    pub(super) fn draw(&mut self, now: Duration, value: u16, card: Card, frame: &mut [Pixel]) {
        if self.value == Some(value) {
            self.started = None;
            return;
        }
        let elapsed = now.saturating_sub(*self.started.get_or_insert(now));
        if self.value.is_none() || elapsed >= PAGE_LIFETIME {
            self.previous.clear();
            self.previous.reserve(2 * card.half * card.width);
            for y in 0..2 * card.half {
                self.previous.extend_from_slice(&frame[card.row(y)]);
            }
            self.value = Some(value);
            self.started = None;
            return;
        }
        let phase = elapsed.as_secs_f32() / TURN_SECONDS;
        if phase >= 1. {
            return;
        }
        let front = phase < 0.5;
        let (sin, cos) = (phase * std::f32::consts::PI).sin_cos();
        // The previous top is hidden after 90°. Reuse its memory for
        // the new bottom face before laying down the old stationary one.
        let (source, bottom) = self.previous.split_at_mut(card.half * card.width);
        for y in 0..card.half {
            let row = y * card.width..(y + 1) * card.width;
            let target = &mut frame[card.row(y + card.half)];
            if !front {
                source[row.clone()].copy_from_slice(target);
            }
            target.copy_from_slice(&bottom[row]);
        }
        if phase == 0. {
            for y in 0..card.half {
                frame[card.row(y)].copy_from_slice(&source[y * card.width..(y + 1) * card.width]);
            }
            return;
        }
        if cos.abs() <= 0.0001 {
            return;
        }
        // Invert the pinhole projection per scanline. At distance d from
        // the hinge, projected height is d*cos(a)/(1-d*sin(a)/f).
        let depth = sin / FOCAL_LENGTH;
        for y in SEAM_HALF..card.half {
            let distance = y as f32 + 0.5;
            let d = distance / (cos.abs() + distance * depth);
            if d >= card.half as f32 {
                break;
            }
            let src_y = if front { card.half as f32 - d } else { d };
            let dest_y = if front {
                card.half - 1 - y
            } else {
                card.half + y
            };
            project_row(
                &mut frame[card.row(dest_y)],
                source,
                src_y - 0.5,
                1. - d * depth,
            );
        }
    }
}

// Fixed-point horizontal interpolation avoids per-pixel division on the CGS1.
fn project_row(dest: &mut [Pixel], src: &[Pixel], y: f32, scale: f32) {
    let width = dest.len();
    let row = (y as usize).min(src.len() / width - 1);
    let next = (row + 1).min(src.len() / width - 1);
    let wy = ((y - row as f32).clamp(0., 1.) * 256.) as u32;
    let top = &src[row * width..(row + 1) * width];
    let bottom = &src[next * width..(next + 1) * width];
    let step = (scale * 65536.) as usize;
    let mut x = ((width - 1) * (65536 - step)) / 2;
    for pixel in dest {
        let i = x >> 16;
        let j = (i + 1).min(width - 1);
        let (a, b, c, d) = (top[i], top[j], bottom[i], bottom[j]);
        // Most of the flap is flat ink or paper. Only edges need filtering.
        if a == b && a == c && a == d {
            *pixel = a;
        } else {
            let wx = ((x >> 8) & 255) as u32;
            for k in 0..4 {
                let upper = (256 - wx) * u32::from(a[k]) + wx * u32::from(b[k]);
                let lower = (256 - wx) * u32::from(c[k]) + wx * u32::from(d[k]);
                pixel[k] = (((256 - wy) * upper + wy * lower + 32768) >> 16) as u8;
            }
        }
        x += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_top_folds_then_new_bottom_opens_and_cache_commits() {
        let mut flap = Flap::default();
        let card = Card::MINUTE;
        let mut frame = vec![[1; 4]; SIDE * SIDE];
        flap.draw(Duration::ZERO, 15, card, &mut frame);
        assert!(!flap.moving());
        for (ms, top, bottom) in [
            (0, 1, 1),
            (100, 1, 1),
            (200, 2, 1),
            (300, 2, 2),
            (400, 2, 2),
            (410, 2, 2),
        ] {
            frame.fill([2; 4]);
            flap.draw(Duration::from_millis(10 + ms), 16, card, &mut frame);
            assert_eq!(frame[card.row(card.half - 20).start], [top; 4]);
            assert_eq!(frame[card.row(card.half + 20).start], [bottom; 4]);
            assert_eq!(frame[0], [2; 4]);
            assert_eq!(flap.moving(), ms < 410);
        }
        assert_eq!(flap.value, Some(16));
    }
}
