//! Per-channel views and persistence for the 24-hour and 30-day tabs.
pub mod archive;
pub(crate) mod database;

use crate::sensors::indices::Indices;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Copy)]
pub enum Window {
    Day,
    Month,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Disabled,
    Preparing,
    Initializing,
    Abnormal,
    Collecting(f32),
}

pub(crate) fn valid(value: f32) -> bool {
    value.is_finite() && value != 99999.0
}

impl State {
    /// Age comes from a monotonic clock. The caller sets a limit per source.
    pub fn current(self, age: Duration, max_age: Duration) -> Option<f32> {
        match self {
            Self::Collecting(x) if age < max_age && valid(x) => Some(x),
            _ => None,
        }
    }
}

/// Unix seconds. Include the latest quarter boundary, oldest slot first.
/// Preserve holes and ignore off-grid rows. Last valid duplicate wins.
pub fn day(now: u64, rows: impl IntoIterator<Item = (u64, f32)>) -> [Option<f32>; 96] {
    day_slots(now, rows.into_iter().filter(|&(_, x)| valid(x)))
}

fn day_slots<T: Copy>(now: u64, rows: impl Iterator<Item = (u64, T)>) -> [Option<T>; 96] {
    const STEP: u64 = 900;
    let mut out = [None; 96];
    for (time, value) in rows {
        if !time.is_multiple_of(STEP) || time > now {
            continue;
        }
        let ago = (now - time) / STEP;
        if ago < 96 {
            out[95 - ago as usize] = Some(value);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Range<T = f32> {
    pub min: T,
    pub max: T,
}

/// Both keys are local calendar day numbers, not seconds divided by 86400.
/// Supply all samples for the period, or both extrema per daily record.
pub fn month(today: i32, rows: impl IntoIterator<Item = (i32, f32)>) -> [Option<Range>; 30] {
    month_ranges(today, rows.into_iter().filter(|&(_, x)| valid(x)))
}

fn month_ranges<T: Copy + PartialOrd>(
    today: i32,
    rows: impl Iterator<Item = (i32, T)>,
) -> [Option<Range<T>>; 30] {
    let mut out = [None; 30];
    for (date, x) in rows {
        if date > today {
            continue;
        }
        let ago = today.abs_diff(date);
        if ago < 30 {
            let range = out[29 - ago as usize].get_or_insert(Range { min: x, max: x });
            if x < range.min {
                range.min = x;
            }
            if x > range.max {
                range.max = x;
            }
        }
    }
    out
}

/// Both databases select the slot time and the same five sensor columns.
/// Derive each index before grouping quarters into local calendar days.
pub(crate) fn series(
    rows: rusqlite::Rows<'_>,
    window: Window,
    now: u64,
    offset: u64,
) -> rusqlite::Result<(Value, Value)> {
    series_by_date(
        rows,
        window,
        now,
        &|ms| ((ms + offset) / 86_400_000) as i32,
        false,
    )
}

fn series_by_date(
    mut rows: rusqlite::Rows<'_>,
    window: Window,
    now: u64,
    date: &dyn Fn(u64) -> i32,
    with_changes: bool,
) -> rusqlite::Result<(Value, Value)> {
    let mut quarters = Vec::new();
    while let Some(row) = rows.next()? {
        let at: u64 = row.get(0)?;
        let mut values = [None; 5];
        for (i, value) in values.iter_mut().enumerate() {
            *value = row.get::<_, Option<f32>>(i + 1)?.filter(|&x| valid(x));
        }
        let [co2, temperature, humidity, ..] = values;
        let indices = Indices::from_sample(co2, temperature, humidity);
        let mut sensors = values.map(|v| v.map(f64::from));
        if with_changes {
            // The archive query appends five sparse display columns in the
            // same order. Only replace existing samples, never fill a gap.
            for (i, sensor) in sensors.iter_mut().enumerate() {
                if let (Some(raw), Some(change)) = (sensor, row.get::<_, Option<f64>>(6 + i)?) {
                    *raw = change;
                }
            }
        }
        quarters.push((at, sensors, indices));
    }

    fn column<T: Copy + PartialOrd + serde::Serialize>(
        samples: impl Iterator<Item = (u64, T)>,
        window: Window,
        now: u64,
        date: &dyn Fn(u64) -> i32,
    ) -> Value {
        match window {
            Window::Day => json!(&day_slots(now / 1000, samples.map(|(t, v)| (t / 1000, v)))[..]),
            Window::Month => json!(month_ranges(date(now), samples.map(|(t, v)| (date(t), v)))),
        }
    }

    let mut sensors = json!({});
    for (i, key) in archive::CHANNELS.into_iter().chain(["pm25"]).enumerate() {
        let samples = quarters
            .iter()
            .filter_map(|&(at, values, _)| Some((at, values[i]?)));
        sensors[key] = column(samples, window, now, date);
    }
    let pmv = quarters.iter().filter_map(|&(at, _, x)| Some((at, x.pmv?)));
    let poa = quarters.iter().filter_map(|&(at, _, x)| Some((at, x.poa?)));
    let indices = json!({
        "pmv": column(pmv, window, now, date),
        "poa": column(poa, window, now, date),
    });
    Ok((sensors, indices))
}
