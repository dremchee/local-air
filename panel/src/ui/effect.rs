//! Page turn effects. Every effect composes a frame from the page on the
//! left and the page on the right, `o` pixels into the turn from left to
//! right, so page changes and home swipes share them. Pages are read one
//! row at a time, since their rows live in different buffers.
//!
//! With cover and parallax the page on the right always lies on top: it
//! comes over the left one going forward and slides off it going back.
use crate::{screen::Effect, Pixel};

/// Row `y` of a page.
pub(super) type Rows<'a, 'b> = &'a dyn Fn(usize) -> &'b [Pixel];

/// How much a fully covered page shrinks under cover.
const SHRINK: f32 = 0.1;

pub(super) fn frame(
    effect: Effect,
    dst: &mut [Pixel],
    left: Rows,
    right: Rows,
    o: usize,
    background: Pixel,
) {
    let side = left(0).len();
    let o = o.min(side);
    let keep = side - o;
    let rows = dst.len() / side;
    // Under cover and parallax the page underneath darkens to half as it is
    // covered. Under cover it also shrinks towards its centre, under
    // parallax it drifts at a third of the speed.
    let shrink = effect == Effect::Cover;
    let under = (effect != Effect::Slide && o > 0).then(|| Under::new(o, side, rows, shrink));
    let drift = if effect == Effect::Parallax { o / 3 } else { 0 };
    for (y, dst) in dst.chunks_exact_mut(side).enumerate() {
        match &under {
            None => dst[..keep].copy_from_slice(&left(y)[o..o + keep]),
            Some(under) => under.row(&mut dst[..keep], drift, left, y, background),
        }
        dst[keep..].copy_from_slice(&right(y)[..o]);
    }
}

/// A page `covered` pixels under another one: darkened, and shrunk around
/// its centre if `shrink`. Maps each of its pixels to the pixel it shows.
struct Under {
    // Source column and row per pixel, `NONE` outside the shrunk page.
    // Empty when the page keeps its size.
    xs: Vec<u16>,
    ys: Vec<u16>,
    shade: u32,
}

const NONE: u16 = u16::MAX;

impl Under {
    fn new(covered: usize, side: usize, rows: usize, shrink: bool) -> Self {
        let s = 1. - SHRINK * covered as f32 / side as f32;
        let map = |n: usize| {
            let c = (n - 1) as f32 / 2.;
            (0..n)
                .map(|i| {
                    let v = (c + (i as f32 - c) / s).round();
                    if v >= 0. && v < n as f32 {
                        v as u16
                    } else {
                        NONE
                    }
                })
                .collect()
        };
        let (xs, ys) = if shrink {
            (map(side), map(rows))
        } else {
            (Vec::new(), Vec::new())
        };
        Self {
            xs,
            ys,
            shade: 256 - (covered * 128 / side) as u32,
        }
    }

    /// Writes columns from `x0` of row `y` into `dst`.
    fn row(&self, dst: &mut [Pixel], x0: usize, page: Rows, y: usize, background: Pixel) {
        let k = self.shade;
        if self.xs.is_empty() {
            for (d, s) in dst.iter_mut().zip(&page(y)[x0..]) {
                *d = dim(*s, k);
            }
            return;
        }
        // The margin darkens with the page, so only its content shrinks.
        let background = dim(background, k);
        let sy = self.ys[y];
        if sy == NONE {
            dst.fill(background);
            return;
        }
        let src = page(usize::from(sy));
        for (d, &sx) in dst.iter_mut().zip(&self.xs[x0..]) {
            *d = if sx == NONE {
                background
            } else {
                dim(src[usize::from(sx)], k)
            };
        }
    }
}

/// Scales the colour channels by `k / 256`, keeping alpha. Blue and red
/// share one multiplication in separate 16-bit lanes.
#[inline]
pub(super) fn dim(p: Pixel, k: u32) -> Pixel {
    let v = u32::from_le_bytes(p);
    let rb = (((v & 0x00ff_00ff) * k) >> 8) & 0x00ff_00ff;
    let g = ((((v >> 8) & 0xff) * k) >> 8) << 8;
    (rb | g | (v & 0xff00_0000)).to_le_bytes()
}

/// Cover and parallax: `top` moved `shift` pixels past its place, to the
/// left when positive, over `under` that stays put, fully covered.
/// Without `under` the uncovered strip is `background`.
pub(super) fn bounce(
    effect: Effect,
    dst: &mut [Pixel],
    top: Rows,
    under: Option<Rows>,
    shift: isize,
    background: Pixel,
) {
    let side = top(0).len();
    let rows = dst.len() / side;
    let d = shift.unsigned_abs().min(side);
    let scale = (effect == Effect::Cover).then(|| Under::new(side, side, rows, true));
    for (y, dst) in dst.chunks_exact_mut(side).enumerate() {
        let strip = if shift >= 0 {
            dst[..side - d].copy_from_slice(&top(y)[d..]);
            side - d..side
        } else {
            dst[d..].copy_from_slice(&top(y)[..side - d]);
            0..d
        };
        match (under, &scale) {
            (Some(under), Some(scale)) => {
                scale.row(&mut dst[strip.clone()], strip.start, under, y, background)
            }
            (Some(under), None) => dst[strip.clone()].copy_from_slice(&under(y)[strip]),
            (None, _) => dst[strip].fill(background),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::EFFECTS;

    fn page(base: u8, side: usize) -> Vec<Pixel> {
        (0..side * side)
            .map(|i| [base + (i % side) as u8; 4])
            .collect()
    }

    fn compose(
        effect: Effect,
        left: &[Pixel],
        right: &[Pixel],
        side: usize,
        o: usize,
    ) -> Vec<Pixel> {
        let mut dst = vec![[0; 4]; side * side];
        let l = |y: usize| &left[y * side..(y + 1) * side];
        let r = |y: usize| &right[y * side..(y + 1) * side];
        frame(effect, &mut dst, &l, &r, o, [9; 4]);
        dst
    }

    #[test]
    fn every_effect_starts_on_the_left_page_and_ends_on_the_right_one() {
        let (left, right) = (page(0, 8), page(100, 8));
        for effect in EFFECTS {
            assert_eq!(compose(effect, &left, &right, 8, 0), left, "{effect:?}");
            assert_eq!(compose(effect, &left, &right, 8, 8), right, "{effect:?}");
        }
    }

    #[test]
    fn effects_differ_halfway() {
        let (left, right) = (page(0, 6), page(100, 6));
        let first = |effect| {
            compose(effect, &left, &right, 6, 3)[..6]
                .iter()
                .map(|p| p[0])
                .collect::<Vec<_>>()
        };
        assert_eq!(first(Effect::Slide), [3, 4, 5, 100, 101, 102]);
        assert_eq!(first(Effect::Cover)[3..], [100, 101, 102]);
        assert_eq!(first(Effect::Parallax)[3..], [100, 101, 102]);
    }

    #[test]
    fn cover_shrinks_the_page_underneath_towards_its_centre() {
        let side = 200;
        let left = vec![[50; 4]; side * side];
        let right = vec![[200; 4]; side * side];
        let dst = compose(Effect::Cover, &left, &right, side, side / 2);
        // At half the turn the page is 95% of its size: a 5 px margin.
        let at = |x: usize, y: usize| dst[y * side + x][0];
        assert_eq!(at(0, 100), 6);
        assert_eq!(at(4, 100), 6);
        // It is also a quarter darker.
        assert_eq!(at(6, 100), 37);
        assert_eq!(at(50, 2), 6);
        assert_eq!(at(50, 100), 37);
        assert_eq!(at(150, 100), 200);
    }

    #[test]
    fn packed_dimming_matches_each_channel() {
        for k in [0, 1, 128, 192, 255, 256] {
            for v in [0u8, 1, 37, 128, 254, 255] {
                let p = [v, v.wrapping_add(17), v / 3, 200];
                let c = |x: u8| ((u32::from(x) * k) >> 8) as u8;
                assert_eq!(dim(p, k), [c(p[0]), c(p[1]), c(p[2]), 200]);
            }
        }
    }

    #[test]
    fn parallax_shades_the_page_underneath() {
        let (left, right) = (vec![[200; 4]; 36], vec![[0; 4]; 36]);
        assert_eq!(
            compose(Effect::Parallax, &left, &right, 6, 3)[0],
            [150, 150, 150, 200]
        );
    }

    #[test]
    fn a_bounce_moves_the_top_page_over_the_still_one() {
        let (top, under) = (page(100, 6), page(0, 6));
        let first = |effect, with_under: bool, shift| {
            let mut dst = vec![[0; 4]; 36];
            let t = |y: usize| &top[y * 6..(y + 1) * 6];
            let u = |y: usize| &under[y * 6..(y + 1) * 6];
            bounce(
                effect,
                &mut dst,
                &t,
                with_under.then_some(&u as Rows<'_, '_>),
                shift,
                [9; 4],
            );
            dst[6 * 3..6 * 4].iter().map(|p| p[0]).collect::<Vec<_>>()
        };
        assert_eq!(
            first(Effect::Parallax, false, 2),
            [102, 103, 104, 105, 9, 9]
        );
        assert_eq!(first(Effect::Cover, true, -2)[2..], [100, 101, 102, 103]);
    }
}
