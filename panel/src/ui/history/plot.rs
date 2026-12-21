//! Render chart columns into the same opaque BGRA surface as the scrollable menu.
//! Both vertical and short horizontal capsules have antialiased ends. Avoid
//! rasterizing the same tall rounded rectangle as dozens of triangles per frame.
use super::{Layout, Metric, Series, Window};
use crate::{ui::quality, Pixel, SIDE};

const BACKGROUND: Pixel = crate::ui::PANEL_BACKGROUND;
const DIM: Pixel = [102, 88, 86, 255];
const WHITE: Pixel = [255; 4];

fn blend(dst: Pixel, src: Pixel, coverage: u32) -> Pixel {
    let channel = |i: usize| {
        ((u32::from(dst[i]) * (255 - coverage) + u32::from(src[i]) * coverage + 127) / 255) as u8
    };
    [channel(0), channel(1), channel(2), 255]
}

fn capsule(
    pixels: &mut [Pixel],
    x: i32,
    top: usize,
    bottom: usize,
    radius: usize,
    corner: usize,
    color: Pixel,
) {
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
            let alpha = ((corner as f32 + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.) * 255.)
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
        layout: Layout,
        scroll: f32,
        cursor: usize,
        units: crate::units::Units,
    ) {
        self.column_parts(
            layout,
            scroll,
            cursor,
            units,
            |x, top, bottom, radius, corner, color| {
                capsule(pixels, x, top, bottom, radius, corner, color)
            },
        );
    }

    // Both renderers use identical scale, thresholds and selection geometry.
    pub(super) fn column_parts(
        &self,
        layout: Layout,
        scroll: f32,
        cursor: usize,
        units: crate::units::Units,
        mut emit: impl FnMut(i32, usize, usize, usize, usize, Pixel),
    ) {
        // The climate charts draw a grid behind their ranges or signed bars.
        if self.window == Window::Month && !self.metric.uses_shares() {
            return;
        }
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
        // At full-period zoom leave a gap even beside the selection outline.
        let radius = if self.window == Window::Month {
            (layout.width * 0.16).round().clamp(6., 15.)
        } else if layout.width > self.window.width() {
            (7. * (layout.width / self.window.width()).sqrt())
                .round()
                .min(11.)
        } else {
            (layout.width * 0.30).floor().clamp(2., 7.)
        } as usize;
        let diameter = radius * 2;
        for (i, slot) in self.slots.iter().enumerate() {
            let x = layout.center(i, scroll).round() as i32;
            if !(-19..SIDE as i32 + 19).contains(&x) {
                continue;
            }
            let selected = i == cursor;
            let outline = if selected { WHITE } else { DIM };
            let Some(r) = slot else {
                let radius = if selected {
                    6.min(radius + 1)
                } else {
                    3.min(radius)
                };
                emit(x, 511 - radius, 511 + radius, radius, radius, outline);
                continue;
            };
            let grade = |v| quality::grade(key, v, units.china).0;
            if self.window == Window::Day {
                let top =
                    520 - diameter - (ratio(r.max) * (218 - diameter) as f32).round() as usize;
                if selected {
                    let border = if layout.width < 10. { 1 } else { 2 };
                    emit(
                        x,
                        top - border,
                        520 + border,
                        radius + border,
                        radius + border,
                        WHITE,
                    );
                }
                let color = grade(r.max);
                let [r, g, b, a] = if selected {
                    color
                } else {
                    color.gamma_multiply(0.55)
                }
                .to_array();
                let mut fill = blend(BACKGROUND, [0; 4], u32::from(a));
                fill[0] += b;
                fill[1] += g;
                fill[2] += r;
                emit(x, top, 520, radius, radius, fill);
                continue;
            }

            let shares = self.shares(i, units.china);
            let parts = shares.parts();
            // Height represents all valid readings for this day.
            let (top, bottom) = (326, 520);
            let gap = 6;
            let lengths = shares.lengths(bottom - top - parts.len().saturating_sub(1) * gap);
            if selected {
                // A short end segment is a horizontal capsule. Leave clearance
                // for both of its corners inside the selection ring.
                let corner = if parts.is_empty() {
                    radius
                } else {
                    radius.min(lengths[0].min(lengths[parts.len() - 1]) / 2)
                };
                emit(x, top - 4, bottom + 4, radius + 4, corner + 4, WHITE);
                emit(x, top - 2, bottom + 2, radius + 2, corner + 2, BACKGROUND);
            }
            let pixel = |c: egui::Color32| [c.b(), c.g(), c.r(), 255];
            if parts.is_empty() {
                // Older collectors provide only extrema. Do not infer proportions.
                let (upper, lower) = (pixel(grade(r.max)), pixel(grade(r.min)));
                if upper == lower {
                    emit(x, top, bottom, radius, radius, upper);
                } else {
                    emit(x, top, bottom, radius, radius, DIM);
                    emit(x, top, top + diameter, radius, radius, upper);
                    emit(x, bottom - diameter, bottom, radius, radius, lower);
                }
                continue;
            }
            let mut start = top;
            for (part, length) in parts.iter().zip(lengths) {
                emit(
                    x,
                    start,
                    start + length,
                    radius,
                    radius.min(length / 2),
                    pixel(super::shares::chart_color(part.color)),
                );
                start += length + gap;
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
    fn tvoc_floor_changes_daily_scale_but_monthly_columns_remain_equal() {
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
                    window.layout(window.width()),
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
                if window == Window::Month {
                    assert_eq!((top(0), top(1), top(2)), (326, 326, 322));
                } else {
                    assert_eq!(top(0) == top(1), tvoc == VocUnit::MgM3);
                    assert!(top(2) < top(1));
                }
            }
        }
    }

    #[test]
    fn pm25_capsules_fill_the_same_height_across_all_six_grades() {
        let mut data = json!({
            "window":"30d","now_ms":86400000,"end_ms":86400000,"step_ms":86400000,
            "simulated":true,"sensors":{"pm25":vec![serde_json::Value::Null;30]},
            "band_counts":{"pm25":vec![[0;7];30]}
        });
        for (i, min, max, counts) in [
            (0, 5, 130, [6, 4, 2, 71, 13, 0, 0]),
            (1, 0, 15, [32, 10, 0, 0, 0, 0, 0]),
            (2, 0, 15, [94, 1, 0, 0, 0, 0, 0]),
            (3, 0, 0, [3, 0, 0, 0, 0, 0, 0]),
            (4, 5, 300, [1, 1, 1, 91, 1, 1, 0]),
        ] {
            data["sensors"]["pm25"][i] = json!({"min":min,"max":max});
            data["band_counts"]["pm25"][i] = json!(counts);
        }
        let w = Window::Month;
        let series = Series::for_metric(&data, w, Metric::Sensor(0), true).unwrap();
        for width in [0., w.width(), 120.] {
            let layout = w.layout(width);
            let mut pixels = vec![BACKGROUND; SIDE * SIDE];
            series.draw_columns(&mut pixels, layout, 0., 29, Units::default());
            for (i, expected) in [5, 2, 2, 1, 6].into_iter().enumerate() {
                let x = layout.center(i, 0.).round() as usize;
                let visible = |y: usize| pixels[y * SIDE + x] != BACKGROUND;
                assert!(!visible(325) && visible(326) && visible(519) && !visible(520));
                assert_eq!(
                    (326..520)
                        .filter(|&y| visible(y) && !visible(y - 1))
                        .count(),
                    expected
                );
                if i == 1 || i == 2 {
                    let end = if i == 1 { 371 } else { 332 };
                    assert!((326..end).all(visible));
                    assert!((end..end + 6).all(|y| !visible(y)));
                    assert!((end + 6..520).all(visible));
                }
            }
            // The one-percent capsule must not intersect the white border.
            pixels.fill(BACKGROUND);
            series.draw_columns(&mut pixels, layout, 0., 2, Units::default());
            let x = layout.center(2, 0.).round() as usize;
            assert_eq!(pixels[323 * SIDE + x], WHITE);
            assert_eq!(pixels[325 * SIDE + x], BACKGROUND);
            assert_eq!(pixels[328 * SIDE + x], [0, 214, 255, 255]);
            assert_eq!(pixels[334 * SIDE + x], BACKGROUND);
        }
    }
}
