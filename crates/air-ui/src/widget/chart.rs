//! Parts of charts: the rounded columns of the history and forecast, painted
//! either by egui or straight into a pixel surface when a chart scrolls.
use egui::{pos2, Color32, Painter, Rect};

/// A BGRA pixel of an opaque surface, as the panel's frame stores it.
pub type Pixel = [u8; 4];

/// A vertical column with rounded ends. `x` is its center, `radius` half its
/// width and `corner` the radius of its ends, at most `radius`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
    pub radius: f32,
    pub corner: f32,
}

impl Capsule {
    pub fn paint(&self, p: &Painter, color: Color32) {
        p.rect_filled(
            Rect::from_min_max(
                pos2(self.x - self.radius, self.top),
                pos2(self.x + self.radius, self.bottom),
            ),
            self.corner,
            color,
        );
    }

    /// Paints the capsule into a surface `SIDE` pixels wide with whole-pixel
    /// edges and antialiased ends. Rasterizing dozens of tall rounded
    /// rectangles as triangles every frame would cost more.
    pub fn raster<const SIDE: usize>(&self, pixels: &mut [Pixel], color: Pixel) {
        let (x, top, bottom) = (self.x as i32, self.top as usize, self.bottom as usize);
        let (radius, corner) = (self.radius as usize, self.corner as usize);
        let left = (x - radius as i32).max(0) as usize;
        let right = (x + radius as i32).min(SIDE as i32).max(0) as usize;
        if left >= right {
            return;
        }
        debug_assert!(corner <= radius && 2 * corner <= bottom - top);
        let flat = (radius - corner) as f32;
        let middle = (top + corner) * SIDE;
        for row in pixels[middle..(bottom - corner) * SIDE]
            .as_chunks_mut::<SIDE>()
            .0
        {
            row[left..right].fill(color);
        }
        for y in 0..corner {
            let dy = (corner - y) as f32 - 0.5;
            let a = (top + y) * SIDE;
            let b = (bottom - y - 1) * SIDE;
            for col in left..right {
                let dx = (((col as i32 - x) as f32 + 0.5).abs() - flat).max(0.);
                let alpha = ((corner as f32 + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.)
                    * 255.)
                    .round() as u32;
                pixels[a + col] = blend(pixels[a + col], color, alpha);
                pixels[b + col] = blend(pixels[b + col], color, alpha);
            }
        }
    }
}

/// `src` over an opaque `dst` with `coverage` out of 255.
pub fn blend(dst: Pixel, src: Pixel, coverage: u32) -> Pixel {
    let channel = |i: usize| {
        ((u32::from(dst[i]) * (255 - coverage) + u32::from(src[i]) * coverage + 127) / 255) as u8
    };
    [channel(0), channel(1), channel(2), 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_raster_capsule_fills_whole_rows_and_softens_its_ends() {
        const SIDE: usize = 16;
        let mut pixels = vec![[0, 0, 0, 255]; SIDE * SIDE];
        let capsule = Capsule {
            x: 8.,
            top: 2.,
            bottom: 14.,
            radius: 3.,
            corner: 3.,
        };
        capsule.raster::<SIDE>(&mut pixels, [255; 4]);
        let at = |x: usize, y: usize| pixels[y * SIDE + x][0];
        assert_eq!((at(5, 8), at(10, 8), at(4, 8), at(11, 8)), (255, 255, 0, 0));
        assert!(at(5, 2) < at(7, 2) && at(7, 2) < 255);
        assert_eq!(at(8, 1), 0);
        assert_eq!(at(8, 14), 0);
    }
}
