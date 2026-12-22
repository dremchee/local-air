//! Daily counts of the LCD grades. The limits themselves live in the
//! sensor registry. PM2.5 is counted on both selectable scales.
pub use air_sensors::bands::*;
use std::collections::BTreeMap;

pub type Counts = [u8; 7];

/// Count valid quarters while the archive is already scanning the month.
/// A local day can contain at most 112 quarter hours (28 hours).
#[derive(Default, serde::Serialize)]
#[serde(transparent)]
pub struct BandCounts {
    bands: BTreeMap<&'static str, [Counts; 30]>,
    #[serde(skip)]
    sums: BTreeMap<&'static str, [f64; 30]>,
}

impl BandCounts {
    pub fn record(&mut self, key: &'static str, day: usize, value: f64) {
        let limits: &[f64] = match key {
            "co2" => &CO2,
            "temperature" => &TEMPERATURE,
            "humidity" => &HUMIDITY,
            "tvoc" => &TVOC,
            "pm25" => {
                self.increment("pm25_cn", day, value, &PM25_CN);
                &PM25
            }
            "pmv" => &PMV,
            "poa" => &POA,
            _ => return,
        };
        self.increment(key, day, value, limits);
        if matches!(key, "pmv" | "poa" | "temperature" | "humidity") {
            self.sums.entry(key).or_insert([0.; 30])[day] += value;
        }
    }

    /// Use exactly the same valid, corrected quarters as the daily extrema.
    pub fn daily_averages(&self) -> BTreeMap<&'static str, [Option<f64>; 30]> {
        self.sums
            .iter()
            .map(|(&key, sums)| {
                let counts = &self.bands[key];
                let days = std::array::from_fn(|day| {
                    let n: u32 = counts[day].iter().copied().map(u32::from).sum();
                    (n > 0).then(|| sums[day] / f64::from(n))
                });
                (key, days)
            })
            .collect()
    }

    fn increment(&mut self, key: &'static str, day: usize, value: f64, limits: &[f64]) {
        let bin = limits.partition_point(|&limit| value > limit);
        let count = &mut self.bands.entry(key).or_insert_with(|| [[0; 7]; 30])[day][bin];
        *count = count.saturating_add(1);
    }
}
