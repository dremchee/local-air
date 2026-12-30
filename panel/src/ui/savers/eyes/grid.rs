//! A fixed matrix. Only cell luminance changes, including during blinks.
use super::*;
use egui::{ColorImage, Mesh, TextureOptions, Vec2};

use screen::options::{GridSize, CLOCK_GLYPHS};

const UNLIT: f32 = 15.;
const HEADER_END: f32 = 230.;
const DECAY_SECONDS: f32 = 0.075;
const TRAIL_STRENGTH: f32 = 0.22;
const HEIGHT: usize = 16;
const GAP: usize = 2;

#[derive(Default, Clone, Copy)]
struct Cell {
    light: f32,
    peak: f32,
}

#[derive(Default)]
pub(super) struct Grid {
    size: GridSize,
    cells: Vec<Cell>,
    last: Option<(Duration, f32)>,
    tile: Option<TextureHandle>,
}

impl Grid {
    pub(super) fn clear(&mut self, size: GridSize) {
        if self.size != size {
            // A new spacing invalidates both the sprite and the previous frame's trail.
            self.size = size;
            self.cells.clear();
            self.tile = None;
            self.last = None;
        }
        let n = size.cells();
        self.cells.resize(n * n, Cell::default());
        for cell in &mut self.cells {
            cell.light = 0.;
        }
    }

    pub(super) fn stamp(&mut self, center: Pos2, extent: Vec2, distance: impl Fn(Vec2) -> f32) {
        let n = self.size.cells();
        let step = (SIDE / n) as f32;
        let span = |c: f32, radius: f32| {
            let index = |v: f32| ((v / step) as usize).min(n);
            index(c - radius - step)..index(c + radius + step)
        };
        for j in span(center.y, extent.y) {
            for i in span(center.x, extent.x) {
                let point = pos2(i as f32 + 0.5, j as f32 + 0.5) * step;
                let coverage = ramp(0.5 - distance(point - center) / (step * 0.8));
                let cell = &mut self.cells[j * n + i];
                cell.light = cell.light.max(coverage);
            }
        }
    }

    pub(super) fn sleep_mark(&mut self, origin: Pos2, width: usize, level: f32) {
        let n = self.size.cells();
        let step = (SIDE / n) as f32;
        let x = (origin.x / step) as usize;
        let y = (origin.y / step) as usize;
        for j in 0..width {
            for i in 0..width {
                if (j == 0 || j == width - 1 || i + j == width - 1) && x + i < n && y + j < n {
                    self.cells[(y + j) * n + x + i].light = level;
                }
            }
        }
    }

    pub(super) fn clock(
        &mut self,
        time: [u16; 2],
        eyes: f32,
        digits: f32,
        caption: bool,
        dots: f32,
    ) {
        if eyes > 0. {
            for cell in &mut self.cells {
                cell.light *= eyes;
            }
        }
        let n = self.size.cells();
        let top = (n - HEIGHT) / 2 - if caption { 2 } else { 0 };
        let [h, m] = time;
        let glyphs = [h / 10, h % 10, 10, m / 10, m % 10].map(|i| CLOCK_GLYPHS[i as usize]);
        let total =
            glyphs.iter().map(|g| g.len() / HEIGHT).sum::<usize>() + GAP * (glyphs.len() - 1);
        let mut left = (n - total) / 2;
        for (index, glyph) in glyphs.iter().enumerate() {
            let width = glyph.len() / HEIGHT;
            let intensity = if index == 2 { digits * dots } else { digits };
            for (row, line) in glyph.chunks_exact(width).enumerate() {
                let start = (top + row) * n + left;
                for (cell, &coverage) in self.cells[start..start + width].iter_mut().zip(line) {
                    cell.light = cell.light.max(intensity * (f32::from(coverage) / 255.));
                }
            }
            left += width + GAP;
        }
    }

    // Decay in monotonic time, so slower frames do not lengthen the trail.
    fn persist(&mut self, now: Duration, header: f32) {
        let decay = match self.last.replace((now, header)) {
            // A new layout at the same timestamp is a fresh preview.
            Some((at, previous)) if now > at || (now == at && header == previous) => {
                (-(now - at).as_secs_f32() / DECAY_SECONDS).exp()
            }
            _ => 0.,
        };
        for cell in &mut self.cells {
            cell.peak = cell.light.max(cell.peak * decay);
            cell.light += TRAIL_STRENGTH * (cell.peak - cell.light);
        }
    }

    pub(super) fn paint(&mut self, p: &Painter, now: Duration, level: f32, header: f32) {
        self.persist(now, header);
        // Fade the gaps into the unlit tile color behind the readings.
        if header > 0. {
            p.rect_filled(
                Rect::from_min_size(Pos2::ZERO, vec2(SIDE as f32, HEADER_END)),
                0.,
                Color32::from_gray((level * UNLIT).round() as u8),
            );
        }
        let n = self.size.cells();
        let pitch = SIDE / n;
        let step = pitch as f32;
        let texture = self.tile.get_or_insert_with(|| tile(p.ctx(), pitch));
        let mut mesh = Mesh::with_texture(texture.id());
        mesh.reserve_vertices(n * n * 4);
        mesh.reserve_triangles(n * n * 2);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        for j in 0..n {
            let y = j as f32 * step;
            let contrast = 1. - header * ramp((HEADER_END - y) / 140.);
            let background = UNLIT * contrast;
            let alpha = (255. * contrast).round() as u8;
            for i in 0..n {
                let k = j * n + i;
                // The outermost row and column never contain an eye.
                let spill = if i > 0 && j > 0 && i + 1 < n && j + 1 < n {
                    21. * (self.cells[k - 1].light
                        + self.cells[k + 1].light
                        + self.cells[k - n].light
                        + self.cells[k + n].light)
                } else {
                    0.
                };
                let value = self.cells[k].light;
                let gray = (level * (background + spill + value * (255. - background - spill)))
                    .round() as u8;
                if gray != 0 {
                    let rect = Rect::from_min_size(pos2(i as f32 * step, y), Vec2::splat(step));
                    // Keep lit cells visible even when the grid fades away.
                    let tint = Color32::from_rgba_premultiplied(gray, gray, gray, alpha.max(gray));
                    mesh.add_rect_with_uv(rect, uv, tint);
                }
            }
        }
        p.add(mesh);
    }
}

// Bake the soft edge and halo once, then tint a single shared sprite per cell.
fn tile(ctx: &Context, pitch: usize) -> TextureHandle {
    let center = Vec2::splat((pitch as f32 - 1.) * 0.5);
    let scale = pitch as f32 / 15.;
    let mut image = ColorImage::filled([pitch; 2], Color32::BLACK);
    for (i, pixel) in image.pixels.iter_mut().enumerate() {
        let point = vec2((i % pitch) as f32, (i / pitch) as f32);
        let delta = (point - center).abs() - Vec2::splat(3.8 * scale);
        let d = delta.max(Vec2::ZERO).length() - 2.2 * scale;
        *pixel = Color32::from_gray((64. + 191. * ramp(0.5 - d / 2.5)).round() as u8);
    }
    ctx.load_texture("eyes-grid", image, TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roboto_masks_retain_partial_cell_coverage() {
        for (index, glyph) in CLOCK_GLYPHS.iter().enumerate() {
            let width = match index {
                1 => 5,
                10 => 2,
                _ => 9,
            };
            assert_eq!(glyph.len(), HEIGHT * width);
            assert!(glyph.iter().any(|&v| (1..255).contains(&v)));
            assert!(glyph.iter().any(|&v| v > 200));
        }
    }

    #[test]
    fn only_the_two_dots_dim_between_seconds() {
        let mut grid = Grid::default();
        for size in GridSize::ALL {
            grid.clear(size);
            grid.clock([14, 6], 0., 1., false, 1.);
            let bright: Vec<_> = grid.cells.iter().map(|c| c.light).collect();
            grid.clear(size);
            grid.clock([14, 6], 0., 1., false, 0.22);
            let changed: Vec<_> = grid
                .cells
                .iter()
                .zip(bright)
                .filter_map(|(c, old)| (c.light != old).then_some((old, c.light)))
                .collect();
            let colon = CLOCK_GLYPHS[10];
            assert_eq!(changed.len(), colon.iter().filter(|&&a| a > 0).count());
            assert!(changed.iter().all(|&(old, dim)| dim == old * 0.22));
        }
    }

    #[test]
    fn clock_centers_the_whole_time_with_two_clear_columns_between_glyphs() {
        let mut grid = Grid::default();
        for size in GridSize::ALL {
            let n = size.cells();
            assert_eq!(SIDE % n, 0);
            for caption in [false, true] {
                for minute in 0..1440 {
                    let time = [minute / 60, minute % 60];
                    grid.clear(size);
                    grid.clock(time, 0., 1., caption, 1.);
                    let mut lit = vec![false; n];
                    for (i, cell) in grid.cells.iter().enumerate() {
                        lit[i % n] |= cell.light > 0.;
                    }
                    let spans: Vec<_> = lit.chunk_by(|a, b| a == b).map(<[_]>::len).collect();
                    assert!(!lit[0] && !lit[n - 1]);
                    assert_eq!(spans.len(), 11, "{time:?}");
                    assert_eq!(spans.first(), spans.last(), "{time:?} {spans:?}");
                    for i in [2, 4, 5, 6, 8] {
                        assert_eq!(spans[i], 2, "{time:?} {spans:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn trail_is_independent_of_frame_rate_and_expires_after_a_pause() {
        let mut grid = Grid::default();
        for frames in [1, 3, 6] {
            grid.clear(GridSize::default());
            grid.cells[0].light = 1.;
            grid.persist(Duration::ZERO, 1.);
            assert_eq!(grid.cells[0].light, 1.);
            for i in 1..=frames {
                grid.clear(GridSize::default());
                grid.persist(Duration::from_millis(i * 150 / frames), 1.);
            }
            let residual = grid.cells[0].light;
            // After 150 ms, a fully lit cell adds under 3% to the unlit grid.
            assert!((0.029..0.03).contains(&residual));
            assert_eq!(grid.cells[1].light, 0.);
            grid.clear(GridSize::default());
            grid.persist(Duration::from_millis(150), 1.);
            assert_eq!(grid.cells[0].light, residual);
            grid.clear(GridSize::default());
            grid.persist(Duration::from_secs(2), 1.);
            assert!(grid.cells[0].light * 255. < 0.5);
        }
    }
}
