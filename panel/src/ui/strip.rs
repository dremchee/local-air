//! Cache horizontally scrolled content as screen-wide tiles. While the user
//! drags, each frame only copies the visible slice instead of rasterizing
//! every label and icon again.
use super::*;

/// Width of the shadow at the left edge that scrolled content sinks into.
pub(super) const SHADE: usize = 150;

pub(super) fn shade_opacity(x: f32, strength: f32) -> f32 {
    let t = 1. - x / SHADE as f32;
    strength * t.powf(1.5)
}

/// Blend the horizontal scroll shadow over the plotted primitives.
pub(super) fn paint_left_shade(p: &Painter, scroll: f32, top: usize, bottom: usize) {
    paint_edge_shade(p, scroll, top, bottom, 0., SHADE as f32);
}

/// Fade one edge towards the plot. A negative width shades the right edge.
pub(super) fn paint_edge_shade(
    p: &Painter,
    scroll: f32,
    top: usize,
    bottom: usize,
    edge: f32,
    width: f32,
) {
    let strength = (scroll / width.abs()).clamp(0., 1.);
    if strength <= 0. {
        return;
    }
    let [b, g, r, _] = layers::PANEL_BACKGROUND;
    let mut mesh = egui::Mesh::default();
    const STEPS: u32 = 30;
    for i in 0..=STEPS {
        let fraction = i as f32 / STEPS as f32;
        let x = edge + width * fraction;
        let alpha = (shade_opacity(SHADE as f32 * fraction, strength) * 255.).round() as u8;
        let color = Color32::from_rgba_unmultiplied(r, g, b, alpha);
        mesh.colored_vertex(pos2(x, top as f32), color);
        mesh.colored_vertex(pos2(x, bottom as f32), color);
        if i > 0 {
            let j = 2 * i;
            mesh.add_triangle(j - 2, j - 1, j);
            mesh.add_triangle(j, j - 1, j + 1);
        }
    }
    p.add(mesh);
}

/// Darken the left edge of rows `top..top + height` towards `background`.
/// `strength` grows from 0 at the start of the content to 1 once it has
/// scrolled by the shadow width, so the first column is never shaded.
pub(super) fn shade_left_edge(
    frame: &mut [Pixel],
    top: usize,
    height: usize,
    strength: f32,
    background: Pixel,
) {
    let strength = strength.clamp(0., 1.);
    if strength <= 0. {
        return;
    }
    // Per column: the kept share of the pixel and the added background,
    // for blue with red and for green, two lanes per 32-bit multiply.
    let bg = u32::from_le_bytes(background);
    let mut columns = [(0_u32, 0_u32, 0_u32); SHADE];
    for (x, column) in columns.iter_mut().enumerate() {
        let k = (shade_opacity(x as f32 + 0.5, strength) * 256.).round() as u32;
        *column = (256 - k, (bg & 0x00FF_00FF) * k, (bg & 0x0000_FF00) * k);
    }
    for row in frame[top * SIDE..(top + height) * SIDE]
        .as_chunks_mut::<SIDE>()
        .0
    {
        for (p, &(keep, rb, g)) in row[..SHADE].iter_mut().zip(&columns) {
            let v = u32::from_le_bytes(*p);
            // Most of the band is plain background, which stays as it is.
            if v == bg {
                continue;
            }
            let rb = (((v & 0x00FF_00FF) * keep + rb) >> 8) & 0x00FF_00FF;
            let g = (((v & 0x0000_FF00) * keep + g) >> 8) & 0x0000_FF00;
            *p = (rb | g | (v & 0xFF00_0000)).to_le_bytes();
        }
    }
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
    tiles: Vec<(isize, Vec<Pixel>)>,
    /// Labels in content coordinates. Each frame hides those cut by the right
    /// screen edge, as the direct renderer does, so -10° never reads as 0°.
    /// At the left edge they sink into the shadow instead.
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
        offset: isize,
        paint: impl Fn(&Self, &Painter, f32) -> Vec<Rect>,
    ) {
        let (top, height) = (strip.top, strip.height);
        let band = top * SIDE..(top + height) * SIDE;
        // Elastic over-scroll can put the viewport before column zero.
        // Use the same strip at either edge to avoid invalidating cached tiles.
        let first = offset.div_euclid(SIDE as isize);
        let skip = offset.rem_euclid(SIDE as isize) as usize;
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
            let shift = (index * SIDE as isize) as f32;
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
        // Hide labels that the right screen edge cuts, filling with the
        // background the tile was rendered on.
        let background = frame[top * SIDE];
        for label in &strip.labels {
            let x0 = label.min.x - offset as f32;
            let x1 = label.max.x - offset as f32;
            if x1 <= SIDE as f32 || x0 >= SIDE as f32 {
                continue;
            }
            let columns = x0.floor().max(0.) as usize..SIDE;
            let rows = (label.min.y.floor().max(top as f32) as usize)
                ..(label.max.y.ceil() as usize).min(top + height);
            for y in rows {
                frame[y * SIDE + columns.start..y * SIDE + columns.end].fill(background);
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
        self.keep_textures(out.textures_delta);
    }
}

#[cfg(test)]
mod tests;
