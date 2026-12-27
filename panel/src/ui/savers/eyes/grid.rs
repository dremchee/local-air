//! A fixed matrix. Only cell luminance changes, including during blinks.
use super::*;
use egui::{ColorImage, Mesh, TextureOptions, Vec2};

const PITCH: usize = 15;
const STEP: f32 = PITCH as f32;
const N: usize = SIDE / PITCH;
const DECAY_SECONDS: f32 = 0.075;
const TRAIL_STRENGTH: f32 = 0.22;

#[derive(Default, Clone, Copy)]
struct Cell {
    light: f32,
    peak: f32,
}

#[derive(Default)]
pub(super) struct Grid {
    cells: Vec<Cell>,
    last: Option<(Duration, f32)>,
    tile: Option<TextureHandle>,
}

impl Grid {
    pub(super) fn clear(&mut self) {
        self.cells.resize(N * N, Cell::default());
        for cell in &mut self.cells {
            cell.light = 0.;
        }
    }

    pub(super) fn stamp(&mut self, center: Pos2, extent: Vec2, distance: impl Fn(Vec2) -> f32) {
        let span = |c: f32, radius: f32| {
            let index = |v: f32| ((v / STEP) as usize).min(N);
            index(c - radius - STEP)..index(c + radius + STEP)
        };
        for j in span(center.y, extent.y) {
            for i in span(center.x, extent.x) {
                let point = pos2(i as f32 + 0.5, j as f32 + 0.5) * STEP;
                let coverage = ramp(0.5 - distance(point - center) / (STEP * 0.8));
                let cell = &mut self.cells[j * N + i];
                cell.light = cell.light.max(coverage);
            }
        }
    }

    pub(super) fn sleep_mark(&mut self, origin: Pos2, width: usize, level: f32) {
        let x = (origin.x / STEP) as usize;
        let y = (origin.y / STEP) as usize;
        for j in 0..width {
            for i in 0..width {
                if (j == 0 || j == width - 1 || i + j == width - 1) && x + i < N && y + j < N {
                    self.cells[(y + j) * N + x + i].light = level;
                }
            }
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
        let texture = self.tile.get_or_insert_with(|| tile(p.ctx()));
        let mut mesh = Mesh::with_texture(texture.id());
        mesh.reserve_vertices(N * N * 4);
        mesh.reserve_triangles(N * N * 2);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
        for j in 0..N {
            let y = j as f32 * STEP;
            let background = 15. * (1. - header * ramp((230. - y) / 140.));
            for i in 0..N {
                let k = j * N + i;
                // The outermost row and column never contain an eye.
                let spill = if i > 0 && j > 0 && i + 1 < N && j + 1 < N {
                    21. * (self.cells[k - 1].light
                        + self.cells[k + 1].light
                        + self.cells[k - N].light
                        + self.cells[k + N].light)
                } else {
                    0.
                };
                let value = self.cells[k].light;
                let gray = (level * (background + spill + value * (255. - background - spill)))
                    .round() as u8;
                if gray != 0 {
                    let rect = Rect::from_min_size(pos2(i as f32 * STEP, y), Vec2::splat(STEP));
                    mesh.add_rect_with_uv(rect, uv, Color32::from_gray(gray));
                }
            }
        }
        p.add(mesh);
    }
}

// Bake the soft edge and halo once, then tint a single shared sprite per cell.
fn tile(ctx: &Context) -> TextureHandle {
    let mut image = ColorImage::filled([PITCH; 2], Color32::BLACK);
    for (i, pixel) in image.pixels.iter_mut().enumerate() {
        let point = vec2((i % PITCH) as f32, (i / PITCH) as f32);
        let delta = (point - Vec2::splat(7.)).abs() - Vec2::splat(3.8);
        let d = delta.max(Vec2::ZERO).length() - 2.2;
        *pixel = Color32::from_gray((64. + 191. * ramp(0.5 - d / 2.5)).round() as u8);
    }
    ctx.load_texture("eyes-grid", image, TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trail_is_independent_of_frame_rate_and_expires_after_a_pause() {
        let mut grid = Grid::default();
        for frames in [1, 3, 6] {
            grid.clear();
            grid.cells[0].light = 1.;
            grid.persist(Duration::ZERO, 1.);
            assert_eq!(grid.cells[0].light, 1.);
            for i in 1..=frames {
                grid.clear();
                grid.persist(Duration::from_millis(i * 150 / frames), 1.);
            }
            let residual = grid.cells[0].light;
            // After 150 ms, a fully lit cell adds under 3% to the unlit grid.
            assert!((0.029..0.03).contains(&residual));
            assert_eq!(grid.cells[1].light, 0.);
            grid.clear();
            grid.persist(Duration::from_millis(150), 1.);
            assert_eq!(grid.cells[0].light, residual);
            grid.clear();
            grid.persist(Duration::from_secs(2), 1.);
            assert!(grid.cells[0].light * 255. < 0.5);
        }
    }
}
