//! Render chart columns into the same opaque BGRA surface as the scrollable menu.
//! A capsule is a span of solid rows with two antialiased semicircles. Avoid
//! rasterizing the same tall rounded rectangle as dozens of triangles per frame.
use super::{Metric, Series, Window};
use crate::{ui::quality, Pixel, SIDE};

const BACKGROUND: Pixel = crate::ui::PANEL_BACKGROUND;
const DIM: Pixel = [102, 88, 86, 255];
const INNER: Pixel = [63, 45, 43, 255];
const WHITE: Pixel = [255; 4];

fn blend(dst: Pixel, src: Pixel, coverage: u32) -> Pixel {
    let channel = |i: usize| {
        ((u32::from(dst[i]) * (255 - coverage) + u32::from(src[i]) * coverage + 127) / 255) as u8
    };
    [channel(0), channel(1), channel(2), 255]
}

fn capsule(pixels: &mut [Pixel], x: i32, top: usize, bottom: usize, radius: usize, color: Pixel) {
    let left = (x - radius as i32).max(0) as usize;
    let right = (x + radius as i32).min(SIDE as i32).max(0) as usize;
    if left >= right {
        return;
    }
    let middle = (top + radius) * SIDE;
    for row in pixels[middle..(bottom - radius) * SIDE]
        .as_chunks_mut::<SIDE>()
        .0
    {
        row[left..right].fill(color);
    }
    for y in 0..radius {
        let dy = (radius - y) as f32 - 0.5;
        let a = (top + y) * SIDE;
        let b = (bottom - y - 1) * SIDE;
        for col in left..right {
            let dx = (col as i32 - x) as f32 + 0.5;
            let alpha = ((radius as f32 + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.) * 255.)
                .round() as u32;
            pixels[a + col] = blend(pixels[a + col], color, alpha);
            pixels[b + col] = blend(pixels[b + col], color, alpha);
        }
    }
}

impl Series {
    pub(in crate::ui) fn draw_columns(
        &self,
        pixels: &mut [Pixel],
        scroll: f32,
        cursor: usize,
        units: crate::units::Units,
    ) {
        self.column_parts(scroll, cursor, units, |x, top, bottom, radius, color| {
            capsule(pixels, x, top, bottom, radius, color)
        });
    }

    // Both renderers use identical scale, thresholds and selection geometry.
    pub(super) fn column_parts(
        &self,
        scroll: f32,
        cursor: usize,
        units: crate::units::Units,
        mut emit: impl FnMut(i32, usize, usize, usize, Pixel),
    ) {
        let Some(bounds) = self.bounds else {
            return;
        };
        let key = self.metric.key().expect("verified history metric");
        // The mg/m³ scale has a non-linear floor and a special upper endpoint.
        // The color thresholds below still use the native value.
        let convert = |v| match self.metric {
            Metric::Sensor(i) => units.convert(i, v),
            Metric::Index(_) => v,
        };
        let (min, max) = (convert(bounds.min), convert(bounds.max));
        let ratio = |v: f64| {
            if min == max {
                1.
            } else {
                ((convert(v) - min) / (max - min)).clamp(0., 1.) as f32
            }
        };
        for (i, slot) in self.slots.iter().enumerate() {
            let x = self.window.center(i, scroll.round()) as i32;
            if !(-13..SIDE as i32 + 13).contains(&x) {
                continue;
            }
            let selected = i == cursor;
            let outline = if selected { WHITE } else { DIM };
            let Some(r) = slot else {
                let radius = if selected { 6 } else { 3 };
                emit(x, 511 - radius, 511 + radius, radius, outline);
                continue;
            };
            let tint = |v, base| {
                let grade = quality::grade(key, v, units.china).0;
                let [r, g, b, a] = if selected {
                    grade
                } else {
                    grade.gamma_multiply(0.55)
                }
                .to_array();
                let mut color = blend(base, [0; 4], u32::from(a));
                color[0] += b;
                color[1] += g;
                color[2] += r;
                color
            };
            if self.window == Window::Month {
                let top = 302 + ((1. - ratio(r.max)) * 164.).round() as usize;
                let bottom = 520 - (ratio(r.min) * 164.).round() as usize;
                emit(x, top, bottom, 13, outline);
                emit(x, top + 2, bottom - 2, 11, INNER);
                emit(x, top + 4, top + 22, 9, tint(r.max, INNER));
                emit(x, bottom - 22, bottom - 4, 9, tint(r.min, INNER));
            } else {
                let top = 506 - (ratio(r.max) * 204.).round() as usize;
                if selected {
                    emit(x, top - 2, 522, 9, WHITE);
                }
                emit(x, top, 520, 7, tint(r.max, BACKGROUND));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::{Units, VocUnit};
    use serde_json::json;
    #[test]
    fn equal_tvoc_floor_values_have_equal_height_only_in_mg() {
        for window in [Window::Day, Window::Month] {
            let mut column = vec![serde_json::Value::Null; window.count()];
            for (i, v) in [0, 1, 3].into_iter().enumerate() {
                column[i] = if window == Window::Day {
                    json!(v)
                } else {
                    json!({"min":v,"max":v})
                };
            }
            let data = json!({"window":window.name(),"now_ms":86400000,"end_ms":86400000,"step_ms":window.step(),"simulated":true,"sensors":{"tvoc":column}});
            let series = Series::parse(&data, window, 1, true).unwrap();
            for tvoc in [VocUnit::MgM3, VocUnit::Ppb, VocUnit::Ppm] {
                let mut pixels = vec![BACKGROUND; SIDE * SIDE];
                series.draw_columns(
                    &mut pixels,
                    0.,
                    2,
                    Units {
                        tvoc,
                        ..Units::default()
                    },
                );
                let top = |i| {
                    (280..520)
                        .find(|y| pixels[y * SIDE + window.center(i, 0.) as usize] != BACKGROUND)
                        .unwrap()
                };
                assert_eq!(top(0) == top(1), tvoc == VocUnit::MgM3);
                assert!(top(2) < top(1));
            }
        }
    }
}
