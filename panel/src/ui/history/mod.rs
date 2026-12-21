mod advice;
mod chart;
mod comfort;
mod indices;
pub(crate) mod legend;
mod plot;
mod shares;
use crate::Result;
pub use air_offsets::bands::BandCounts;
pub use indices::Index;
pub(crate) use indices::Indices;
use serde::Deserialize;
use serde_json::Value;
use time::OffsetDateTime;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Window {
    #[default]
    Day,
    Month,
}
impl Window {
    pub fn name(self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Month => "30d",
        }
    }
    pub fn count(self) -> usize {
        match self {
            Self::Day => 96,
            Self::Month => 30,
        }
    }
    pub fn step(self) -> i64 {
        match self {
            Self::Day => 900_000,
            Self::Month => 86_400_000,
        }
    }
    pub fn width(self) -> f32 {
        match self {
            Self::Day => 26.,
            Self::Month => 92.,
        }
    }
    pub fn margin(self) -> f32 {
        match self {
            Self::Day => 60.,
            Self::Month => 38.,
        }
    }
    pub fn max_scroll(self) -> f32 {
        self.layout(self.width()).max_scroll()
    }
    pub fn center(self, index: usize, scroll: f32) -> f32 {
        self.layout(self.width()).center(index, scroll)
    }
    pub fn index(self, x: f32, scroll: f32) -> usize {
        self.layout(self.width()).index(x, scroll)
    }
    pub(crate) fn layout(self, width: f32) -> Layout {
        let fit = (720. - 2. * self.margin()) / self.count() as f32;
        let widest = match self {
            Self::Day => 80.,
            Self::Month => 120.,
        };
        Layout {
            window: self,
            width: width.clamp(fit, widest),
        }
    }
}

/// Shared horizontal geometry for drawing, hit-testing and scroll limits.
#[derive(Clone, Copy)]
pub(crate) struct Layout {
    window: Window,
    pub width: f32,
}
impl Layout {
    pub fn max_scroll(self) -> f32 {
        (self.window.count() as f32 * self.width + 2. * self.window.margin() - 720.).max(0.)
    }
    pub fn center(self, index: usize, scroll: f32) -> f32 {
        self.window.margin() + self.width * (index as f32 + 0.5) - scroll
    }
    pub fn index(self, x: f32, scroll: f32) -> usize {
        (((x + scroll - self.window.margin()) / self.width).floor() as usize)
            .min(self.window.count() - 1)
    }
    pub fn inset(self) -> f32 {
        self.window.margin() + self.width / 2.
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    Sensor(crate::Sensor),
    Index(Index),
}

impl Metric {
    fn uses_shares(self) -> bool {
        matches!(
            self,
            Self::Sensor(crate::Sensor::Pm25 | crate::Sensor::Tvoc | crate::Sensor::Co2)
        )
    }

    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Sensor(sensor) => Some(sensor.key()),
            Self::Index(index) => Some(index.key()),
        }
    }
}

pub struct Series {
    pub window: Window,
    pub metric: Metric,
    pub slots: Vec<Option<Range>>,
    pub bounds: Option<Range>,
    counts: shares::Month,
    pub(crate) averages: Option<Box<[Option<f64>; 30]>>,
    pub end: i64,
    pub loaded_ms: i64,
    pub(crate) day_offset_s: Option<i64>,
    pub(crate) day_starts_s: Option<[i64; 31]>,
    pub(crate) calendar: Option<(u8, i64)>,
    pub(crate) legacy_offsets: Option<air_offsets::Offsets>,
    pub(crate) offset: i64,
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && n.abs() < 99999.)
}
impl Series {
    pub fn parse(data: &Value, window: Window, sensor: usize, simulated: bool) -> Result<Self> {
        Self::for_metric(
            data,
            window,
            Metric::Sensor(crate::SENSORS[sensor]),
            simulated,
        )
    }
    pub fn for_metric(
        data: &Value,
        window: Window,
        metric: Metric,
        simulated: bool,
    ) -> Result<Self> {
        let key = metric.key().ok_or("unknown metric")?;
        let source = match metric {
            Metric::Sensor(_) => &data["sensors"],
            Metric::Index(_) => &data["indices"],
        };
        let number = |v: &Value| match metric {
            Metric::Sensor(_) => number(v),
            Metric::Index(index) => index.number(v),
        };
        let end = data["end_ms"].as_i64().ok_or("missing history end")?;
        let day_offset_s = match data.get("day_offset_s") {
            Some(value) => Some(
                value
                    .as_i64()
                    .filter(|s| !simulated && window == Window::Month && s.unsigned_abs() < 86400)
                    .ok_or("invalid history offset")?,
            ),
            None => None,
        };
        let offset = day_offset_s.unwrap_or(if simulated { 0 } else { 10800 }) * 1000;
        let now = data["now_ms"].as_i64().ok_or("missing history time")?;
        if !(0..=253402214400000).contains(&now)
            || data["simulated"] != simulated
            || data["window"] != window.name()
            || !data["sensors"].is_object()
        {
            return Err("invalid archive window".into());
        }
        let day_starts_s = if let Some(raw) = data.get("day_starts_s") {
            let starts: [i64; 31] = serde_json::from_value(raw.clone())?;
            if simulated
                || window != Window::Month
                || day_offset_s.is_some()
                || data.get("step_ms") != Some(&Value::Null)
                || starts[0] < 0
                || starts[30] > 253402300799
                || !starts
                    .windows(2)
                    .all(|p| (72000..=100800).contains(&p[1].saturating_sub(p[0])))
                || starts[30] - starts[0] > 31 * 86400
                || !(starts[29]..starts[30]).contains(&(now / 1000))
                || data["start_ms"] != starts[0] * 1000
                || end != starts[29] * 1000
            {
                return Err("invalid calendar days".into());
            }
            Some(starts)
        } else {
            if data["step_ms"] != window.step()
                || end != (now + offset).div_euclid(window.step()) * window.step() - offset
            {
                return Err("invalid history boundaries".into());
            }
            None
        };
        let mut slots = vec![None; window.count()];
        // Early physical archives may lack the PM2.5 column.
        if let Some(column) = source.get(key) {
            let a = column
                .as_array()
                .filter(|v| v.len() == window.count())
                .ok_or("invalid history length")?;
            for (slot, v) in slots.iter_mut().zip(a) {
                *slot = match window {
                    Window::Day => number(v).map(|x| Range { min: x, max: x }),
                    Window::Month => number(&v["min"])
                        .zip(number(&v["max"]))
                        .filter(|(lo, hi)| lo <= hi)
                        .map(|(min, max)| Range { min, max }),
                };
            }
        } else if key != "pm25" || simulated {
            return Err("missing history channel".into());
        }
        let bounds = slots.iter().flatten().copied().reduce(|a, b| Range {
            min: a.min.min(b.min),
            max: a.max.max(b.max),
        });
        Ok(Self {
            window,
            metric,
            slots,
            bounds,
            averages: if window == Window::Month && !metric.uses_shares() {
                Box::<[Option<f64>; 30]>::deserialize(&data["daily_averages"][key]).ok()
            } else {
                None
            },
            counts: if window == Window::Month {
                shares::Month::read(data, key)
            } else {
                shares::Month::default()
            },
            end,
            day_offset_s,
            day_starts_s,
            calendar: None,
            legacy_offsets: None,
            offset,
            loaded_ms: now,
        })
    }
    fn average(&self, day: usize) -> Option<f64> {
        let r = self.slots[day]?;
        if r.min == r.max {
            return Some(r.min);
        }
        self.averages.as_ref()?[day].filter(|v| (r.min..=r.max).contains(v))
    }

    pub fn label_time(
        &self,
        i: usize,
        p: &crate::screen::Preferences,
        simulated: bool,
    ) -> OffsetDateTime {
        if let Some(starts) = &self.day_starts_s {
            return p.clock.local(starts[i] + p.correction);
        }
        // Old collectors aggregate Moscow days only. Never relabel those extrema.
        if simulated || (self.window == Window::Month && self.day_offset_s.is_none()) {
            return self.time(i);
        }
        if let Some(offset) = self.day_offset_s {
            // Fixed-offset collectors use one zone for the entire month.
            let shift = i64::from(p.clock.offset_seconds(self.loaded_ms / 1000 + p.correction))
                + p.correction;
            return self.time(i) + time::Duration::seconds(shift - offset);
        }
        p.clock
            .local(self.time(i).unix_timestamp() - self.offset / 1000 + p.correction)
    }
    pub fn time(&self, i: usize) -> OffsetDateTime {
        if let Some(starts) = &self.day_starts_s {
            return OffsetDateTime::from_unix_timestamp(starts[i]).expect("validated archive time");
        }
        let ms = self.end + self.offset - (self.slots.len() - 1 - i) as i64 * self.window.step();
        OffsetDateTime::from_unix_timestamp(ms / 1000).expect("validated archive time")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn holes_bounds_and_moscow_rollover() {
        let mut d = json!({"simulated":false,"window":"24h","now_ms":75600000,"end_ms":75600000,"step_ms":900000,"sensors":{"co2":vec![Value::Null;96]}});
        d["sensors"]["co2"][1] = json!(99999);
        d["sensors"]["co2"][95] = json!(820);
        let s = Series::parse(&d, Window::Day, 2, false).unwrap();
        assert_eq!(
            s.bounds,
            Some(Range {
                min: 820.,
                max: 820.
            })
        );
        assert!(s.slots[1].is_none());
        assert_eq!(s.time(95).hour(), 0);
        assert_eq!(s.time(94).hour(), 23);
        assert!(Series::parse(&d, Window::Day, 0, false)
            .unwrap()
            .bounds
            .is_none());
        assert!(Series::parse(&d, Window::Day, 2, true).is_err());
        d["sensors"]["co2"] = json!([5]);
        assert!(Series::parse(&d, Window::Day, 2, false).is_err());
    }
    #[test]
    fn daily_ranges_require_both_extremes() {
        let mut d = json!({"simulated":false,"window":"30d","now_ms":80000000,"end_ms":75600000,"step_ms":86400000,"sensors":{"temperature":vec![Value::Null;30]}});
        d["sensors"]["temperature"][28] = json!({"min":15.,"max":-1.});
        d["sensors"]["temperature"][29] = json!({"min":-2.5,"max":12.3});
        let s = Series::parse(&d, Window::Month, 4, false).unwrap();
        assert!(s.slots[28].is_none());
        assert_eq!(
            s.bounds,
            Some(Range {
                min: -2.5,
                max: 12.3
            })
        );
        assert_eq!(s.time(29).day(), 2);
    }
}
