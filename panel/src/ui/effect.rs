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
            // The page underneath drifts and darkens to half as it is
            // covered, and comes out of the shade as it is uncovered.
            let drift = o / 3;
            let shade = 256 - (o * 128 / side) as u16;
            for (d, l) in dst[..keep].iter_mut().zip(&left[drift..drift + keep]) {
                for c in 0..3 {
                    d[c] = ((u16::from(l[c]) * shade) >> 8) as u8;
                }
                d[3] = l[3];
            }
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

/// Cover and parallax: the right page moved `extra` pixels past covering
/// the left one, as in the overshoot of a released swipe. The left page
/// stays where the turn left it.
pub(super) fn past_end(
    effect: Effect,
    dst: &mut [Pixel],
    left: &[Pixel],
    right: &[Pixel],
    extra: usize,
    background: Pixel,
) {
    let extra = extra.min(dst.len());
    let keep = dst.len() - extra;
    dst[..keep].copy_from_slice(&right[extra..]);
    if effect == Effect::Cover {
        dst[keep..].copy_from_slice(&left[keep..]);
    } else {
        // A drifted page no longer reaches the right edge.
        dst[keep..].fill(background);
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
    fn parallax_shades_the_page_underneath() {
        let left = vec![[200; 4]; 6];
        let right = vec![[0; 4]; 6];
        let mut dst = vec![[0; 4]; 6];
        row(Effect::Parallax, &mut dst, &left, &right, 3);
        assert_eq!(dst[0], [150, 150, 150, 200]);
        row(Effect::Parallax, &mut dst, &left, &right, 0);
        assert_eq!(dst, left);
    }

    #[test]
    fn only_the_covering_page_overshoots() {
        let left: Vec<Pixel> = (0..6).map(|i| [i; 4]).collect();
        let right: Vec<Pixel> = (0..6).map(|i| [100 + i; 4]).collect();
        let first = |effect| {
            let mut dst = vec![[0; 4]; 6];
            past_end(effect, &mut dst, &left, &right, 2, [9; 4]);
            dst.iter().map(|p| p[0]).collect::<Vec<_>>()
        };
        assert_eq!(first(Effect::Cover), [102, 103, 104, 105, 4, 5]);
        assert_eq!(first(Effect::Parallax), [102, 103, 104, 105, 9, 9]);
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
        assert_eq!(first(Effect::Parallax), [0, 1, 2, 100, 101, 102]);
        assert_eq!(first(Effect::Fade), [50, 51, 52, 53, 54, 55]);
    }
}
