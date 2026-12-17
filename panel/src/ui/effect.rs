//! Page turn effects. Every effect composes one row from the page on the
//! left and the page on the right, `o` pixels into the turn from left to
//! right, so page changes and home swipes share them.
//!
//! With cover and parallax the page on the right always lies on top: it
//! comes over the left one going forward and slides off it going back.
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
        // The page underneath drifts at a third of the speed and darkens to
        // half as it is covered, and comes out of the shade as it is uncovered.
        Effect::Parallax => {
            let drift = o / 3;
            shade(&mut dst[..keep], &left[drift..drift + keep], o, side);
            dst[keep..].copy_from_slice(&right[..o]);
        }
    }
}

/// Copies `src` darkened by half of the `covered` part of the width.
fn shade(dst: &mut [Pixel], src: &[Pixel], covered: usize, side: usize) {
    let k = 256 - (covered * 128 / side) as u16;
    for (d, s) in dst.iter_mut().zip(src) {
        for c in 0..3 {
            d[c] = ((u16::from(s[c]) * k) >> 8) as u8;
        }
        d[3] = s[3];
    }
}

/// Cover and parallax: `top` moved `shift` pixels past its place, to the
/// left when positive, over `under` that stays put. Without `under` the
/// uncovered strip is `background`.
pub(super) fn bounce(
    dst: &mut [Pixel],
    top: &[Pixel],
    under: Option<&[Pixel]>,
    shift: isize,
    background: Pixel,
) {
    let side = dst.len();
    let d = shift.unsigned_abs().min(side);
    let (shown, strip) = if shift >= 0 {
        dst[..side - d].copy_from_slice(&top[d..]);
        (side - d..side, side - d..side)
    } else {
        dst[d..].copy_from_slice(&top[..side - d]);
        (0..d, 0..d)
    };
    match under {
        Some(under) => dst[shown].copy_from_slice(&under[strip]),
        None => dst[shown].fill(background),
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
    fn a_bounce_moves_the_top_page_over_the_still_one() {
        let top: Vec<Pixel> = (0..6).map(|i| [100 + i; 4]).collect();
        let under: Vec<Pixel> = (0..6).map(|i| [i; 4]).collect();
        let first = |under, shift| {
            let mut dst = vec![[0; 4]; 6];
            bounce(&mut dst, &top, under, shift, [9; 4]);
            dst.iter().map(|p| p[0]).collect::<Vec<_>>()
        };
        assert_eq!(first(Some(&under[..]), 2), [102, 103, 104, 105, 4, 5]);
        assert_eq!(first(Some(&under[..]), -2), [0, 1, 100, 101, 102, 103]);
        assert_eq!(first(None, 2), [102, 103, 104, 105, 9, 9]);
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
    }
}
