//! The current reading and its scale on sensor and outdoor AQI help pages.
use super::*;
use crate::{locale::Locale, sensor::Grade};
use air_ui::text::{aligned, baseline, fitting};

pub(super) const LEFT: f32 = 36.;
pub(super) const RIGHT: f32 = 684.;
const BAR_Y: f32 = 388.;

/// Where a value sits on the scale, as a fraction of the whole width. Every band
/// gets an equal share; the open ends are as wide as their neighbours.
fn marker(bands: &[Grade], value: f64) -> f32 {
    let n = bands.len();
    let Some(i) = bands.iter().position(|b| value <= b.0) else {
        return 1.;
    };
    if n < 2 {
        return 0.5;
    }
    let low = |i: usize| match i {
        0 if bands[0].0 > 0. => 0.,
        0 => 2. * bands[0].0 - bands[1].0,
        _ => bands[i - 1].0,
    };
    let high = if i + 1 < n {
        bands[i].0
    } else {
        2. * low(i) - low(i - 1)
    };
    let fraction = ((value - low(i)) / (high - low(i))).clamp(0., 1.);
    (i as f32 + fraction as f32) / n as f32
}

pub(super) struct ReadingScale<'a> {
    pub number: String,
    pub unit: &'a str,
    pub value: Option<f64>,
    pub color: Color32,
    pub level: Key,
    pub bands: &'a [Grade],
}

impl ReadingScale<'_> {
    pub fn paint(self, p: &Painter, locale: Locale, scroll: f32, limit: impl Fn(f64) -> String) {
        let Self {
            number,
            unit,
            value,
            color,
            level,
            bands,
        } = self;
        // Reading: large value with its unit on the same baseline, level on the right.
        let base = 252. - scroll;
        let bar_y = BAR_Y - scroll;
        let digits = p.layout_no_wrap(number, FontId::new(160., din()), color);
        let mut right = LEFT + digits.size().x;
        p.galley(pos2(LEFT, base - baseline(&digits)), digits, color);
        if !unit.is_empty() {
            let g = p.layout_no_wrap(unit.into(), FontId::proportional(36.), color);
            let x = right + 12.;
            right = x + g.size().x;
            p.galley(pos2(x, base - baseline(&g)), g, color);
        }
        if value.is_some() {
            let width = (RIGHT - right - 24.).max(160.);
            let text = locale.text(level);
            let size = fitting(p, text, 36., width, 100.);
            let font = FontId::proportional(size);
            let g = aligned(p, text, font, color, width, egui::Align::RIGHT);
            #[cfg(test)]
            assert!(g.size().y <= 100., "{locale:?}: {level:?}");
            p.galley(
                pos2(RIGHT - g.rect.max.x, 136. - scroll - g.rect.min.y),
                g,
                color,
            );
        }

        // Scale: labels over thin rounded segments, thresholds at their joints.
        let labels: Vec<_> = bands
            .iter()
            .map(|&(upper, rgb, name)| air_ui::widget::Band {
                color: quality::color(rgb),
                name: locale.text(name),
                limit: upper.is_finite().then(|| limit(upper)),
            })
            .collect();
        air_ui::widget::Scale {
            left: LEFT,
            right: RIGHT,
            y: bar_y,
            bands: &labels,
            marker: value.map(|v| marker(bands, v)),
        }
        .paint(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn marker_sits_within_its_band() {
        let at = |key, v| marker(quality::bands(key, false), v);
        assert_eq!(at("co2", 500.), 0.125);
        assert_eq!(at("co2", 1000.), 0.25);
        assert_eq!(at("co2", 3500.), 0.875);
        assert_eq!(at("co2", 99999.), 1.);
        assert_eq!(at("pmv", -1.), 2.5 / 7.);
        assert_eq!(at("pmv", -9.), 0.);
        assert_eq!(at("poa", 40.), 0.25);
    }
}
