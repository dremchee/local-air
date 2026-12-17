//! Page turn effects. Every effect composes one row from the page on the
//! left and the page on the right, `o` pixels into the turn from left to
//! right, so page changes and home swipes share them.
use crate::{screen::Effect, Pixel};

pub(super) fn row(effect: Effect, dst: &mut [Pixel], left: &[Pixel], right: &[Pixel], o: usize) {
    let side = dst.len();
    let o = o.min(side);
    let keep = side - o;
    match effect {
        Effect::Slide => {
            dst[..keep].copy_from_slice(&left[o..]);
            dst[keep..].copy_from_slice(&right[..o]);
        }
        Effect::Cover => {
            dst[..keep].copy_from_slice(&left[..keep]);
            dst[keep..].copy_from_slice(&right[..o]);
        }
        Effect::Parallax => {
            let drift = o / 3;
            dst[..keep].copy_from_slice(&left[drift..drift + keep]);
            dst[keep..].copy_from_slice(&right[..o]);
        }
        Effect::Fade => {
            let a = (o * 256 / side) as u16;
            if a == 0 {
                dst.copy_from_slice(left);
            } else if a >= 256 {
                dst.copy_from_slice(right);
            } else {
                let b = 256 - a;
                for ((d, l), r) in dst.iter_mut().zip(left).zip(right) {
                    for c in 0..4 {
                        d[c] = ((u16::from(l[c]) * b + u16::from(r[c]) * a) >> 8) as u8;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::EFFECTS;

    #[test]
    fn every_effect_starts_on_the_left_page_and_ends_on_the_right_one() {
        let left: Vec<Pixel> = (0..8).map(|i| [i; 4]).collect();
        let right: Vec<Pixel> = (0..8).map(|i| [100 + i; 4]).collect();
        let mut dst = vec![[0; 4]; 8];
        for effect in EFFECTS {
            row(effect, &mut dst, &left, &right, 0);
            assert_eq!(dst, left, "{effect:?}");
            row(effect, &mut dst, &left, &right, 8);
            assert_eq!(dst, right, "{effect:?}");
        }
    }

    #[test]
    fn effects_differ_halfway() {
        let left: Vec<Pixel> = (0..6).map(|i| [i; 4]).collect();
        let right: Vec<Pixel> = (0..6).map(|i| [100 + i; 4]).collect();
        let first = |effect| {
            let mut dst = vec![[0; 4]; 6];
            row(effect, &mut dst, &left, &right, 3);
            dst.iter().map(|p| p[0]).collect::<Vec<_>>()
        };
        assert_eq!(first(Effect::Slide), [3, 4, 5, 100, 101, 102]);
        assert_eq!(first(Effect::Cover), [0, 1, 2, 100, 101, 102]);
        assert_eq!(first(Effect::Parallax), [1, 2, 3, 100, 101, 102]);
        assert_eq!(first(Effect::Fade), [50, 51, 52, 53, 54, 55]);
    }
}
