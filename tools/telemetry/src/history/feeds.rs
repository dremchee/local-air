use super::*;
use air_service::sensors::indices::{pmv, poa};

pub fn derive(v: &[Option<f64>]) -> [Option<i64>; 2] {
    [
        v[0].and_then(|n| poa(n as f32)).map(i64::from),
        v[1].zip(v[2])
            .and_then(|(t, h)| pmv(t as f32, h as f32))
            .map(i64::from),
    ]
}

pub fn current(state: &Value) -> [Option<f64>; 3] {
    let s = &state["sensors"];
    let mut values = ["co2", "temperature", "humidity"].map(|k| {
        let r = &s[k];
        let (age, stale, value) = (
            r["age_ms"].as_u64()?,
            r["stale_after_ms"].as_u64()?,
            r["value"].as_f64()?,
        );
        (age < stale && r["powered"] == true && r["status"] == "collecting" && value != 99999.)
            .then_some(value)
    });
    if ["age_ms", "sampled_ms"]
        .iter()
        .any(|k| s["temperature"].get(*k).is_none() || s["temperature"][*k] != s["humidity"][*k])
    {
        values[1] = None
    }
    values
}

pub fn calendar(now: i64) -> Result<Vec<i64>> {
    let zone = jiff::tz::get!("America/New_York");
    let today = jiff::Timestamp::from_millisecond(now)?
        .to_zoned(zone.clone())
        .date();
    (-29..=1)
        .map(|delta| {
            Ok(today
                .checked_add(jiff::Span::new().days(delta))?
                .at(0, 0, 0, 0)
                .to_zoned(zone.clone())?
                .timestamp()
                .as_second())
        })
        .collect()
}
#[derive(Clone, Debug)]
pub enum Window {
    Hours,
    Days,
    Shift(i64),
    Calendar(Vec<i64>),
}
impl Window {
    pub fn name(&self) -> &'static str {
        if matches!(self, Self::Hours) {
            "24h"
        } else {
            "30d"
        }
    }
    pub fn query(&self) -> String {
        let suffix = match self {
            Self::Shift(s) => format!("?day_offset_s={s}"),
            Self::Calendar(starts) => format!(
                "?day_starts_s={}",
                starts
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            _ => String::new(),
        };
        format!("{}{suffix}", self.name())
    }
    fn boundaries(&self, now: i64, r: &Value) -> Result<Vec<i64>> {
        let mut offset = OFFSET;
        match self {
            Self::Shift(s) => {
                ensure!(r["day_offset_s"] == *s, "unexpected history day offset");
                offset = s * 1000
            }
            Self::Calendar(starts) => {
                ensure!(
                    r.get("day_offset_s").is_none()
                        && r["day_starts_s"] == json!(starts)
                        && starts.len() == 31
                        && starts.windows(2).all(|w| w[0] < w[1])
                        && r.get("step_ms") == Some(&Value::Null),
                    "unexpected history day starts"
                );
                let bounds = starts.iter().map(|s| s * 1000).collect::<Vec<_>>();
                ensure!(
                    (bounds[29]..bounds[30]).contains(&now),
                    "history clock crossed the requested local midnight, retry"
                );
                return Ok(bounds[..30].to_vec());
            }
            _ => (),
        }
        let (n, step, end) = if matches!(self, Self::Hours) {
            (96, STEP, now.div_euclid(STEP) * STEP)
        } else {
            (30, DAY, (now + offset).div_euclid(DAY) * DAY - offset)
        };
        ensure!(r["step_ms"] == step, "unexpected history metadata");
        Ok((0..n).rev().map(|i| end - i * step).collect())
    }
}

pub struct Feed {
    pub window: Window,
    pub display: bool,
    pub data: Value,
    pub indexed: bool,
}
impl Feed {
    pub fn compare(&self, raw: &[Point], displayed: &[Point], boot: bool) -> Result<()> {
        let r = &self.data;
        let now = mark("now_ms", r)?;
        ensure!(
            r.get("offsets_applied")
                .map_or(!self.display, |v| v == self.display),
            "unexpected display correction flag"
        );
        let starts = self.window.boundaries(now, r)?;
        let count = starts.len();
        let name = self.window.name();
        ensure!(
            r["simulated"] == false
                && r["window"] == name
                && r["start_ms"] == starts[0]
                && r["end_ms"] == starts[count - 1]
                && r["sensors"].as_object().is_some_and(|v| v.len() == 5),
            "unexpected history metadata"
        );
        if self.indexed {
            ensure!(
                r["indices"].as_object().is_some_and(|v| v.len() == 2),
                "incomplete history indices"
            )
        } else {
            ensure!(r.get("indices").is_none(), "unexpected history indices")
        }
        let rows = if self.display { displayed } else { raw };
        ensure!(rows.len() == raw.len(), "inconsistent corrected rows");
        let mut groups = vec![[None::<(f64, f64)>; 7]; count];
        for (row, original) in rows.iter().zip(raw) {
            let at = row.slot;
            ensure!(at == original.slot && at % STEP == 0, "unaligned quarter");
            if at < starts[0] || at > now {
                continue;
            }
            let i = starts.partition_point(|t| *t <= at) - 1;
            let indices = derive(&original.values).map(|n| n.map(|v| v as f64));
            for (cell, val) in groups[i]
                .iter_mut()
                .zip(row.values.into_iter().chain(indices))
            {
                if let Some(v) = val {
                    ensure!(count != 96 || cell.is_none(), "duplicate quarter");
                    let (a, b) = cell.unwrap_or((v, v));
                    *cell = Some((a.min(v), b.max(v)));
                }
            }
        }
        for (col, k) in CHANNELS
            .into_iter()
            .chain(["poa", "pmv"])
            .take(if self.indexed { 7 } else { 5 })
            .enumerate()
        {
            let index = col >= 5;
            let series = r[if index { "indices" } else { "sensors" }][k]
                .as_array()
                .context("missing series")?;
            ensure!(series.len() == count, "{name} {k} unexpected length");
            let matches = |got: &Value, want: f64| {
                if index {
                    got.as_i64() == Some(want as i64)
                } else {
                    got.as_f64().is_some_and(|n| {
                        n == want || (boot && (n - want).abs() <= 1e-6 * n.abs().max(want.abs()))
                    })
                }
            };
            for (i, p) in series.iter().enumerate() {
                let valid = match groups[i][col] {
                    None => p.is_null(),
                    Some((a, _)) if count == 96 => matches(p, a),
                    Some((a, b)) => {
                        p.as_object().is_some_and(|m| m.len() == 2)
                            && matches(&p["min"], a)
                            && matches(&p["max"], b)
                    }
                };
                ensure!(valid, "{name} history mismatch for {k} at {}", starts[i]);
            }
        }
        Ok(())
    }
}
