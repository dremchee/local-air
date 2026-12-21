//! Draws the display at the size the window gives it.
use air_display::{Pixel, SIDE};

/// The pixel a position falls on, the next one and the share of the next,
/// out of 256.
fn axis(side: usize) -> Vec<(usize, usize, u32)> {
    (0..side)
        .map(|i| {
            let at = (i as f32 + 0.5) * SIDE as f32 / side as f32 - 0.5;
            let at = at.clamp(0., (SIDE - 1) as f32);
            let first = at as usize;
            let share = ((at - first as f32) * 256.) as u32;
            (first, (first + 1).min(SIDE - 1), share)
        })
        .collect()
}

/// Give `put` every pixel of the display, `side` pixels wide and high. A
/// whole number of times larger keeps pixels sharp, other sizes blend them.
pub fn copy(pixels: &[Pixel], side: usize, mut put: impl FnMut(usize, usize, Pixel)) {
    if side.is_multiple_of(SIDE) {
        let times = side / SIDE;
        for y in 0..side {
            for x in 0..side {
                put(x, y, pixels[y / times * SIDE + x / times]);
            }
        }
        return;
    }
    let axis = axis(side);
    let blend = |a: Pixel, b: Pixel, share: u32| -> Pixel {
        std::array::from_fn(|i| {
            ((u32::from(a[i]) * (256 - share) + u32::from(b[i]) * share) >> 8) as u8
        })
    };
    for (y, &(top, bottom, down)) in axis.iter().enumerate() {
        let (top, bottom) = (
            &pixels[top * SIDE..][..SIDE],
            &pixels[bottom * SIDE..][..SIDE],
        );
        for (x, &(left, right, across)) in axis.iter().enumerate() {
            let above = blend(top[left], top[right], across);
            let below = blend(bottom[left], bottom[right], across);
            put(x, y, blend(above, below, down));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_sizes_stay_sharp_and_others_blend() {
        let pixels: Vec<Pixel> = (0..SIDE * SIDE)
            .map(|i| [if i % SIDE == 1 { 200 } else { 0 }; 4])
            .collect();
        let line = |side| {
            let mut line = vec![0; side];
            copy(&pixels, side, |x, y, pixel| {
                if y == 0 {
                    line[x] = pixel[0];
                }
            });
            line
        };
        assert_eq!(line(SIDE * 2)[..6], [0, 0, 200, 200, 0, 0]);
        assert_eq!(line(SIDE * 3 / 2)[..4], [0, 100, 167, 33]);
    }
}
