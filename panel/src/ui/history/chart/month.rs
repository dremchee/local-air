use super::*;
use crate::{history::Index, units::Units};

const MUTED: Color32 = color::variant::MUTED_CHART;
const PMV: Metric = Metric::Index(Index::Pmv);
const POA: Metric = Metric::Index(Index::Poa);

fn pmv_color(v: f64) -> Color32 {
    quality::color(if v.abs() < 0.05 {
        0x00e400
    } else if v > 0. {
        0xff7e00
    } else {
        0x00e5ff
    })
}

fn signed(v: f64, places: usize) -> String {
    if v.abs() < 0.005 {
        format!("{:.places$}", 0.)
    } else {
        format!("{v:+.places$}")
    }
}

fn readout(p: &Painter, n: usize, j: usize, value: &str, label: &str, tint: Color32) {
    let pitch = match n {
        2 => 246.,
        3 => 206.,
        4 => 163.,
        _ => 660. / n as f32,
    };
    let x = 360. + (j as f32 - (n - 1) as f32 * 0.5) * pitch;
    if j > 0 {
        pill(
            p,
            x - pitch / 2.,
            177.,
            240.,
            2.,
            1.,
            quality::color(0x373a3d),
        );
    }
    let mut font = FontId::new(
        match n {
            1 => 66.,
            2 | 3 => 56.,
            _ => 51.,
        },
        din(),
    );
    let width = p
        .layout_no_wrap(value.to_owned(), font.clone(), tint)
        .size()
        .x;
    if width > pitch - 20. {
        font.size *= (pitch - 20.) / width;
    }
    p.text(pos2(x, 194.), Align2::CENTER_CENTER, value, font, tint);
    p.text(
        pos2(x, 248.),
        Align2::CENTER_CENTER,
        label,
        widgets::fit_font(p, label, 23., pitch - 12.),
        MUTED,
    );
}

fn band_label(sensor: Sensor, units: Units, tint: Color32) -> String {
    let bands = quality::bands(sensor.key(), units.china);
    let same = |b: &(f64, u32, Key)| quality::color(b.1) == tint;
    let first = bands.iter().position(same).unwrap();
    let upper = bands[bands.iter().rposition(same).unwrap()].0;
    let limit = |v| units.limit(sensor, v);
    if first == 0 {
        return format!("≤ {}", limit(upper));
    }
    let lower = limit(bands[first - 1].0);
    if upper.is_infinite() {
        format!("> {lower}")
    } else {
        format!("{lower}–{}", limit(upper))
    }
}

impl Egui {
    pub(super) fn month_chart(&self, app: &App, p: &Painter, s: &Series, date: &str) {
        let prefs = &app.screen.prefs;
        let (units, locale) = (prefs.units, prefs.locale);
        let day = app.history.cursor;
        center(p, 360., 128., 26., date, MUTED);
        if s.metric.uses_shares() {
            if let Metric::Sensor(sensor) = s.metric {
                // Keep units out of the header cache shared with the 24-hour chart.
                let name = crate::sensor::name(sensor);
                let title = format!("{} · {}", locale.text(Key::History), locale.text(name));
                let font = widgets::fit_font(p, &title, 31., 470.);
                let x = 130.
                    + p.layout_no_wrap(title, font, WHITE).size().x
                    + if sensor.formula().is_some() { 28. } else { 16. };
                let unit = units.localized_label(sensor, locale);
                p.text(
                    pos2(x, 62.),
                    Align2::LEFT_CENTER,
                    unit,
                    widgets::fit_font(p, unit, 25., 630. - x),
                    MUTED,
                );
            }
        } else {
            self.climate_chart(app, p, s, units);
        }
        let Some(range) = s.slots[day] else {
            center(p, 360., 205., 32., locale.text(Key::NoMeasurements), MUTED);
            return;
        };
        let key = s.metric.key().unwrap();
        let tint = |v| {
            if s.metric == PMV {
                pmv_color(v)
            } else {
                quality::grade(key, v, units.china).0
            }
        };
        if let Metric::Sensor(sensor @ (Sensor::Pm25 | Sensor::Tvoc | Sensor::Co2)) = s.metric {
            let shares = s.shares(day, units.china);
            if shares.total > 0 {
                // Keep both sides of the CO₂ threshold visible on single-color days.
                let threshold = air_offsets::bands::CO2[0];
                if sensor == Sensor::Co2 && range.max <= air_offsets::bands::CO2[1] {
                    for (j, c) in [tint(threshold + 1.), tint(threshold)]
                        .into_iter()
                        .enumerate()
                    {
                        let percent = shares
                            .percentages()
                            .find(|&(color, _)| color == c)
                            .map_or(0, |(_, n)| n);
                        let op = if j == 0 { ">" } else { "≤" };
                        readout(
                            p,
                            2,
                            j,
                            &format!("{percent}%"),
                            &format!("{op} {threshold}"),
                            c,
                        );
                    }
                } else {
                    for (j, (c, percent)) in shares.percentages().enumerate() {
                        readout(
                            p,
                            shares.parts().len(),
                            j,
                            &format!("{percent}%"),
                            &band_label(sensor, units, c),
                            history::shares::chart_color(c),
                        );
                    }
                }
                return;
            }
        }
        // Older stations may supply only min/max. Never estimate an average
        // or a time share from the distance between two readings.
        let average = s.average(day);
        let mut columns = vec![(Some(range.min), Key::WebMin)];
        if !s.metric.uses_shares() {
            columns.push((average, Key::HistoryAvg));
        }
        columns.push((Some(range.max), Key::WebMax));
        for (j, &(value, label)) in columns.iter().enumerate() {
            let mean = label == Key::HistoryAvg;
            let text = match (value, s.metric) {
                (Some(v), PMV) => signed(v, if mean { 2 } else { 0 }),
                (Some(v), POA) if mean => format!("{v:.1}%"),
                (Some(v), POA) => format!("{v:.0}%"),
                (Some(v), Metric::Sensor(sensor @ (Sensor::Humidity | Sensor::Temperature))) => {
                    format!("{}{}", units.format(sensor, v), units.label(sensor))
                }
                (Some(v), Metric::Sensor(sensor)) => units.format(sensor, v),
                _ => "--".to_owned(),
            };
            readout(
                p,
                columns.len(),
                j,
                &text,
                locale.text(label),
                value.map_or(MUTED, |v| if mean { WHITE } else { tint(v) }),
            );
        }
    }
}

struct Scale {
    low: f64,
    high: f64,
    step: f64,
    origin: f64,
}

impl Scale {
    fn new(s: &Series, units: Units) -> Self {
        let bounds = s.bounds.unwrap();
        let (low, high, step, origin) = match s.metric {
            PMV => {
                // Only legacy days without a mean need space for both extrema.
                let peak = s
                    .slots
                    .iter()
                    .enumerate()
                    .filter_map(|(i, slot)| {
                        let r = (*slot)?;
                        Some(
                            s.average(i)
                                .map_or_else(|| r.min.abs().max(r.max.abs()), f64::abs),
                        )
                    })
                    .fold(1., f64::max)
                    .ceil();
                (-peak, peak, peak, 0.)
            }
            POA => (65_f64.min(bounds.min), 95_f64.max(bounds.max), 15., 80.),
            Metric::Sensor(Sensor::Humidity) => {
                (28_f64.min(bounds.min), 46_f64.max(bounds.max), 5., 40.)
            }
            _ => (
                units.convert(Sensor::Temperature, 2_f64.min(bounds.min)),
                units.convert(Sensor::Temperature, 27_f64.max(bounds.max)),
                if units.fahrenheit { 20. } else { 10. },
                5.,
            ),
        };
        let mut step = step;
        while high - low > step * 4. {
            step *= 2.;
        }
        Self {
            low,
            high,
            step,
            origin,
        }
    }
    fn y(&self, v: f64) -> f32 {
        516. - 202. * ((v - self.low) / (self.high - self.low)).clamp(0., 1.) as f32
    }
    fn grid(&self, p: &Painter, metric: Metric, left: f32) {
        let mut v = self.origin + ((self.low - self.origin) / self.step).ceil() * self.step;
        while v <= self.high {
            let y = self.y(v);
            let strong = v == self.origin && metric != Metric::Sensor(Sensor::Temperature);
            let label = match metric {
                PMV => signed(v, 0),
                Metric::Sensor(Sensor::Humidity) => format!("{v:.0}%"),
                Metric::Sensor(Sensor::Temperature) => crate::ui::degrees(v),
                _ => format!("{v:.0}"),
            };
            p.text(
                pos2(left - 6., y),
                Align2::RIGHT_CENTER,
                &label,
                widgets::fit_font(p, &label, 21., left - 9.),
                if strong { WHITE } else { MUTED },
            );
            let mut x = left + 7.;
            if strong {
                p.line_segment([pos2(x, y), pos2(684., y)], (2., quality::color(0x858a91)));
            } else {
                while x < 680. {
                    p.line_segment(
                        [pos2(x, y), pos2(x + 5., y)],
                        (1.5, quality::color(0x373d40)),
                    );
                    x += 11.;
                }
            }
            v += self.step;
        }
    }
}

impl Egui {
    fn climate_chart(&self, app: &App, p: &Painter, s: &Series, units: Units) {
        let layout = app.history.layout();
        let scroll = app.visual_scroll();
        let scale = Scale::new(s, units);
        // Keep the same centers for touch, ticks and bars at every zoom.
        let left = (layout.inset() - 0.24 * layout.width - 6.).min(60.);
        scale.grid(p, s.metric, left);
        let plot = p.with_clip_rect(Rect::from_min_max(pos2(left, 288.), pos2(720., 542.)));
        let p = &plot;
        let key = s.metric.key().unwrap();
        let y = |v| {
            scale.y(if s.metric == Metric::Sensor(Sensor::Temperature) {
                units.convert(Sensor::Temperature, v)
            } else {
                v
            })
        };
        for (i, slot) in s.slots.iter().enumerate() {
            let x = layout.center(i, scroll);
            if x < left - 22. || x > 742. {
                continue;
            }
            let selected = i == app.history.cursor;
            let average = s.average(i);
            let missing = || {
                p.circle_filled(
                    pos2(x, 511.),
                    if selected { 6. } else { 4. },
                    if selected {
                        WHITE
                    } else {
                        quality::color(0x59606b)
                    },
                );
            };
            let Some(r) = slot else {
                missing();
                continue;
            };
            let outline = |top: f32, bottom: f32, radius: f32, corner: f32| {
                if selected {
                    for (pad, c) in [(4., WHITE), (2., BACKGROUND)] {
                        pill(
                            p,
                            x,
                            top - pad,
                            bottom + pad,
                            2. * (radius + pad),
                            corner + pad,
                            c,
                        );
                    }
                }
            };
            if let (PMV, Some(v)) = (s.metric, average) {
                let radius = (layout.width * 0.23).min(16.);
                let zero = y(0.);
                let height = (y(v) - zero).abs().max(5.);
                let top = if v >= 0. { zero - height } else { zero };
                let corner = (height / 2.).min(radius).min(13.);
                outline(top, top + height, radius, corner);
                pill(p, x, top, top + height, 2. * radius, corner, pmv_color(v));
            } else {
                let radius = (layout.width * 0.23).min(13.);
                let (top, bottom) = (y(r.max) - radius, y(r.min) + radius);
                outline(top, bottom, radius, radius);
                pill(
                    p,
                    x,
                    top,
                    bottom,
                    2. * radius,
                    radius,
                    quality::color(0x40464b),
                );
                for v in [r.max, r.min] {
                    p.circle_filled(
                        pos2(x, y(v)),
                        radius - 1.5,
                        if s.metric == PMV {
                            pmv_color(v)
                        } else {
                            quality::grade(key, v, units.china).0
                        },
                    );
                }
                if let Some(v) = average {
                    let marker = (radius * 0.48).min(5.);
                    p.circle_filled(pos2(x, y(v)), marker + 1.5, BACKGROUND);
                    p.circle_filled(pos2(x, y(v)), marker, WHITE);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn signed_means_drive_the_axis_even_when_daily_extrema_are_far_apart() {
        let mut data = json!({
            "window":"30d","now_ms":86400000,"end_ms":86400000,"step_ms":86400000,
            "simulated":true,"sensors":{},"indices":{"pmv":vec![json!({"min":-5,"max":1});30]},
            "daily_averages":{"pmv":vec![0.01;30]}
        });
        let parse = |d: &Value| Series::for_metric(d, Window::Month, PMV, true).unwrap();
        data["daily_averages"]["pmv"][0] = json!(-0.2);
        let s = parse(&data);
        let scale = Scale::new(&s, Units::default());
        assert_eq!((scale.low, scale.high), (-1., 1.));
        assert!(scale.y(s.average(0).unwrap()) > scale.y(0.));
        assert_eq!(signed(s.average(1).unwrap(), 2), "+0.01");
        assert_eq!(pmv_color(s.average(1).unwrap()), quality::color(0x00e400));
        data["daily_averages"]["pmv"][1] = json!(2.);
        let s = parse(&data);
        assert!(s.average(1).is_none());
        assert_eq!(Scale::new(&s, Units::default()).high, 5.);
        data["daily_averages"] = Value::Null;
        assert!(parse(&data).average(0).is_none());
    }

    #[test]
    fn thresholds_follow_the_display_scale_and_merge_identical_colors() {
        let mut units = Units::default();
        let green = quality::color(0x00e400);
        assert_eq!(band_label(Sensor::Pm25, units, green), "≤ 9");
        assert_eq!(band_label(Sensor::Tvoc, units, green), "≤ 220");
        units.china = true;
        assert_eq!(band_label(Sensor::Pm25, units, green), "≤ 35");
    }
}
