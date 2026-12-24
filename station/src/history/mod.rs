//! Per-channel views and persistence for the 24-hour and 30-day tabs.
pub mod archive;
pub(crate) mod damaged;
pub(crate) mod database;
#[cfg(test)]
mod tests;

use crate::sensors::indices::Indices;
use air_sensors::{Index, Sensor};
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
    air_sensors::state::valid_reading(value)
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
    let mut out = [None; 96];
    for (time, value) in rows.into_iter().filter(|&(_, x)| valid(x)) {
        if let Some(slot) = day_slot(now, time) {
            out[slot] = Some(value);
        }
    }
    out
}

fn day_slot(now: u64, time: u64) -> Option<usize> {
    const STEP: u64 = 900;
    let ago = now.checked_sub(time)? / STEP;
    (time.is_multiple_of(STEP) && ago < 96).then(|| 95 - ago as usize)
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Range<T = f32> {
    pub min: T,
    pub max: T,
}

/// Both keys are local calendar day numbers, not seconds divided by 86400.
/// Supply all samples for the period, or both extrema per daily record.
pub fn month(today: i32, rows: impl IntoIterator<Item = (i32, f32)>) -> [Option<Range>; 30] {
    let mut out = [None; 30];
    for (date, x) in rows.into_iter().filter(|&(_, x)| valid(x)) {
        if let Some(slot) = month_slot(today, date) {
            include(&mut out[slot], x);
        }
    }
    out
}

fn month_slot(today: i32, date: i32) -> Option<usize> {
    let ago = today.abs_diff(date);
    (date <= today && ago < 30).then(|| 29 - ago as usize)
}

fn include<T: Copy + PartialOrd>(slot: &mut Option<Range<T>>, x: T) {
    let range = slot.get_or_insert(Range { min: x, max: x });
    if x < range.min {
        range.min = x;
    }
    if x > range.max {
        range.max = x;
    }
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum Column<T> {
    Day(Vec<Option<T>>),
    Month(Vec<Option<Range<T>>>),
}

impl<T: Copy + PartialOrd> Column<T> {
    fn new(window: Window) -> Self {
        match window {
            Window::Day => Self::Day(vec![None; 96]),
            Window::Month => Self::Month(vec![None; 30]),
        }
    }

    fn record(&mut self, slot: usize, value: Option<T>) {
        let Some(x) = value else { return };
        match self {
            Self::Day(values) => values[slot] = Some(x),
            Self::Month(ranges) => include(&mut ranges[slot], x),
        }
    }
}

pub(crate) struct Columns {
    sensors: Value,
    indices: Value,
    band_counts: Option<air_offsets::bands::BandCounts>,
}

impl Columns {
    pub(crate) fn attach(self, data: &mut Value) {
        data["sensors"] = self.sensors;
        data["indices"] = self.indices;
        if let Some(counts) = self.band_counts {
            data["daily_averages"] = json!(counts.daily_averages());
            data["band_counts"] = json!(counts);
        }
    }
}

/// Both databases select the slot time and the same five sensor columns.
/// Derive each index before grouping quarters into local calendar days.
pub(crate) fn series(
    rows: rusqlite::Rows<'_>,
    window: Window,
    now: u64,
    offset: u64,
) -> rusqlite::Result<Columns> {
    series_by_date(
        rows,
        window,
        now,
        &|ms| ((ms + offset) / 86_400_000) as i32,
        false,
        true,
    )
}

fn series_by_date(
    mut rows: rusqlite::Rows<'_>,
    window: Window,
    now: u64,
    date: &dyn Fn(u64) -> i32,
    with_changes: bool,
    display: bool,
) -> rusqlite::Result<Columns> {
    // Keep only the output slots. All seven columns share each row's calendar lookup.
    let today = matches!(window, Window::Month).then(|| date(now));
    let mut band_counts =
        (display && today.is_some()).then(air_offsets::bands::BandCounts::default);
    let mut columns = [(); 5].map(|_| Column::new(window));
    let mut pmv = Column::new(window);
    let mut poa = Column::new(window);
    while let Some(row) = rows.next()? {
        let at: u64 = row.get(0)?;
        let slot = match today {
            Some(today) => month_slot(today, date(at)),
            None => day_slot(now / 1000, at / 1000),
        };
        let Some(slot) = slot else { continue };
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
        if let Some(counts) = &mut band_counts {
            let keys = archive::CHANNELS.into_iter().chain([
                Sensor::Pm25.key(),
                Index::Pmv.key(),
                Index::Poa.key(),
            ]);
            let values = sensors
                .into_iter()
                .chain([indices.pmv.map(f64::from), indices.poa.map(f64::from)]);
            for (key, value) in keys.zip(values) {
                if let Some(v) = value {
                    counts.record(key, slot, v);
                }
            }
        }
        for (column, value) in columns.iter_mut().zip(sensors) {
            column.record(slot, value);
        }
        pmv.record(slot, indices.pmv);
        poa.record(slot, indices.poa);
    }

    let mut sensors = json!({});
    for (key, column) in archive::CHANNELS
        .into_iter()
        .chain([Sensor::Pm25.key()])
        .zip(columns)
    {
        sensors[key] = json!(column);
    }
    Ok(Columns {
        sensors,
        indices: json!({"pmv": pmv, "poa": poa}),
        band_counts,
    })
}
