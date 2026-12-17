//! Cache horizontally scrolled content as screen-wide tiles. While the user
//! drags, each frame only copies the visible slice instead of rasterizing
//! every label and icon again.
use super::*;

/// Width of the band at each screen edge where scrolled labels fade out.
pub(super) const FADE: f32 = 60.;

/// Opacity of a label spanning `x0..x1` on screen: full inside, fading
/// to nothing as it reaches an edge, and none once the edge cuts it.
pub(super) fn edge_alpha(x0: f32, x1: f32) -> f32 {
    (x0.min(SIDE as f32 - x1) / FADE).clamp(0., 1.)
}

// Two tiles cover any offset. A third keeps the neighbour of a reversed drag.
const TILES: usize = 3;

#[cfg(test)]
thread_local! {
    // Tests render the same frame directly to compare it with the tiles.
    pub(super) static DISABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// True when a test asked for the direct renderer.
pub(super) fn disabled() -> bool {
    #[cfg(test)]
    return DISABLED.get();
    #[cfg(not(test))]
    false
}

/// Content rows `top..top + height`, rendered at a fixed key.
pub(super) struct Strip<K> {
    key: K,
    top: usize,
    height: usize,
    tiles: Vec<(usize, Vec<Pixel>)>,
    /// Labels in content coordinates. Each frame hides those cut by a screen
    /// edge, as the direct renderer does, so -10° never reads as 0°.
    labels: Vec<Rect>,
}

impl<K: PartialEq> Strip<K> {
    pub(super) fn new(key: K, top: usize, height: usize) -> Self {
        Self {
            key,
            top,
            height,
            tiles: Vec::new(),
            labels: Vec::new(),
        }
    }

    /// Keep the cache only while the key and the band stay the same.
    pub(super) fn reuse(self, key: &K, top: usize, height: usize) -> Option<Self> {
        (self.key == *key && self.top == top && self.height == height).then_some(self)
    }
}

impl Egui {
    /// Copy content columns `offset..offset + SIDE` into the band. `paint`
    /// draws at screen coordinates for a content origin moved left by its
    /// third argument and returns the label rectangles it drew.
    pub(super) fn draw_strip<K: PartialEq>(
        &mut self,
        frame: &mut [Pixel],
        strip: &mut Strip<K>,
        offset: usize,
        paint: impl Fn(&Self, &Painter, f32) -> Vec<Rect>,
    ) {
        let (top, height) = (strip.top, strip.height);
        let band = top * SIDE..(top + height) * SIDE;
        let first = offset / SIDE;
        let skip = offset % SIDE;
        for index in [first, first + 1] {
            if index > first && skip == 0 {
                break;
            }
            if strip.tiles.iter().any(|(i, _)| *i == index) {
                continue;
            }
            if strip.tiles.len() >= TILES {
                // Drop the tile farthest from the visible slice.
                let far = (0..strip.tiles.len())
                    .max_by_key(|&k| strip.tiles[k].0.abs_diff(first))
                    .unwrap();
                strip.tiles.swap_remove(far);
            }
            // The band behind the content is the plain page background.
            let mut pixels = frame[band.clone()].to_vec();
            let shift = (index * SIDE) as f32;
            let mut labels = Vec::new();
            self.raster_band(&mut pixels, top, |ui, p| {
                labels = paint(ui, p, shift);
            });
            for label in labels {
                let label = label.translate(vec2(shift, 0.));
                if !strip.labels.contains(&label) {
                    strip.labels.push(label);
                }
            }
            strip.tiles.push((index, pixels));
        }
        let tile = |index| {
            strip
                .tiles
                .iter()
                .find(|(i, _)| *i == index)
                .map(|(_, p)| p.as_slice())
        };
        let left = tile(first).unwrap();
        let right = tile(first + 1);
        for (row, dst) in frame[band].as_chunks_mut::<SIDE>().0.iter_mut().enumerate() {
            let src = &left[row * SIDE..(row + 1) * SIDE];
            dst[..SIDE - skip].copy_from_slice(&src[skip..]);
            if let Some(right) = right.filter(|_| skip > 0) {
                dst[SIDE - skip..].copy_from_slice(&right[row * SIDE..row * SIDE + skip]);
            }
        }
        // Fade labels out as they near a screen edge, and hide the ones it
        // cuts, blending into the background the tile was rendered on.
        let background = frame[top * SIDE];
        for label in &strip.labels {
            let x0 = label.min.x - offset as f32;
            let x1 = label.max.x - offset as f32;
            let alpha = edge_alpha(x0, x1);
            if alpha >= 1. || x1 <= 0. || x0 >= SIDE as f32 {
                continue;
            }
            let k = (alpha * 256.) as u32;
            let columns = x0.floor().max(0.) as usize..(x1.ceil() as usize).min(SIDE);
            let rows = (label.min.y.floor().max(top as f32) as usize)
                ..(label.max.y.ceil() as usize).min(top + height);
            for y in rows {
                for p in &mut frame[y * SIDE + columns.start..y * SIDE + columns.end] {
                    for c in 0..3 {
                        let (v, b) = (u32::from(p[c]), u32::from(background[c]));
                        p[c] = ((b * (256 - k) + v * k) >> 8) as u8;
                    }
                }
            }
        }
    }

    /// Rasterize the screen rows `top..top + height` into `pixels`, drawing
    /// at full-screen coordinates.
    pub(super) fn raster_band(
        &mut self,
        pixels: &mut [Pixel],
        top: usize,
        paint: impl FnOnce(&Self, &Painter),
    ) {
        let height = pixels.len() / SIDE;
        let mut paint = Some(paint);
        let out = self.ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    vec2(SIDE as f32, SIDE as f32),
                )),
                ..Default::default()
            },
            |ui| {
                if let Some(paint) = paint.take() {
                    paint(self, ui.painter());
                }
            },
        );
        // Whole-pixel moves keep glyph and edge rasterization identical.
        let delta = vec2(0., -(top as f32));
        let shapes = out
            .shapes
            .into_iter()
            .map(|mut c| {
                c.clip_rect = c.clip_rect.translate(delta);
                c.shape.translate(delta);
                c
            })
            .collect();
        let prims = self.ctx.tessellate(shapes, out.pixels_per_point);
        self.engine.render(
            &mut BufferMutRef::new(pixels, SIDE, height),
            &prims,
            &out.textures_delta,
            out.pixels_per_point,
        );
    }
}

#[cfg(test)]
mod tests;
