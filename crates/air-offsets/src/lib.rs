//! Schema of display.json's offsets. Keep the v1 positions and signed thousandths.
//! Raw acquisition, gas compensation, POA, PMV and MQTT never use these corrections.
#![forbid(unsafe_code)]
pub mod bands;
pub mod profile;
pub mod time;
use serde::{Deserialize, Serialize};

use air_sensors::Sensor;

/// The sensor at each position of display.json's offsets. Stored profiles
/// depend on this order, so it never follows `Sensor::ALL`.
pub const ORDER: [Sensor; 5] = [
    Sensor::Pm25,
    Sensor::Tvoc,
    Sensor::Co2,
    Sensor::Humidity,
    Sensor::Temperature,
];
pub const PM25: usize = 0;
pub const TVOC: usize = 1;
pub const CO2: usize = 2;
pub const HUMIDITY: usize = 3;
pub const TEMPERATURE: usize = 4;
pub const MAX: [i32; 5] = [
    ORDER[0].max_offset(),
    ORDER[1].max_offset(),
    ORDER[2].max_offset(),
    ORDER[3].max_offset(),
    ORDER[4].max_offset(),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adjustment {
    pub milli: i32,
    pub percent: bool,
}

impl Adjustment {
    pub fn valid(self, i: usize) -> bool {
        let Some(&limit) = MAX.get(i) else {
            return false;
        };
        if self.percent {
            ORDER[i].percent_offset() && self.milli.unsigned_abs() <= 100_000
        } else {
            // Fixed TVOC offsets in ppb are supported for existing v1 profiles.
            self.milli.unsigned_abs() <= (limit * 1000) as u32
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "[Stored; 5]", into = "[Stored; 5]")]
pub struct Offsets(pub [Adjustment; 5]);

// A v1 panel rejects the *entire* display profile if percent is true on TVOC.
// Give that reader a neutral adjustment and store the new mode separately.
#[derive(Serialize, Deserialize)]
struct Stored {
    milli: i32,
    percent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tvoc_percent_milli: Option<i32>,
}

impl From<Offsets> for [Stored; 5] {
    fn from(offsets: Offsets) -> Self {
        std::array::from_fn(|i| {
            let a = offsets.0[i];
            if i == TVOC && a.percent {
                Stored {
                    milli: 0,
                    percent: false,
                    tvoc_percent_milli: Some(a.milli),
                }
            } else {
                Stored {
                    milli: a.milli,
                    percent: a.percent,
                    tvoc_percent_milli: None,
                }
            }
        })
    }
}

impl TryFrom<[Stored; 5]> for Offsets {
    type Error = &'static str;
    fn try_from(entries: [Stored; 5]) -> Result<Self, Self::Error> {
        let mut offsets = Self::default();
        for (i, a) in entries.into_iter().enumerate() {
            offsets.0[i] = match a.tvoc_percent_milli {
                None => Adjustment {
                    milli: a.milli,
                    percent: a.percent,
                },
                Some(milli) if i == TVOC && !a.percent && a.milli == 0 => Adjustment {
                    milli,
                    percent: true,
                },
                Some(_) => return Err("ambiguous TVOC offset"),
            };
        }
        Ok(offsets)
    }
}

impl Offsets {
    pub fn set_for(&self, i: usize) -> bool {
        self.0.get(i).is_some_and(|a| a.milli != 0)
    }

    pub fn valid(&self) -> bool {
        self.0.iter().enumerate().all(|(i, a)| a.valid(i))
    }

    /// Apply once in the sensor's native units, before display-unit conversion.
    pub fn apply(&self, i: usize, value: f64) -> f64 {
        let Some(&a) = self.0.get(i) else {
            return value;
        };
        if a.milli == 0 || !a.valid(i) || !value.is_finite() || value.abs() >= 99999. {
            return value;
        }
        let amount = f64::from(a.milli) / 1000.;
        let adjusted = if a.percent {
            value + value * amount / 100.
        } else {
            value + amount
        };
        match i {
            PM25 => adjusted.clamp(0., 999.),
            TVOC => adjusted.clamp(0., 2187.),
            // S8 reports 400-9999 ppm. Keep that floor, but never let it raise
            // a raw reading below 400 when the offset lowers it.
            CO2 => adjusted.clamp(value.min(400.), 9999.),
            HUMIDITY => adjusted.clamp(0., 100.),
            TEMPERATURE => adjusted.clamp(-20., 60.),
            _ => value,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_positions_name_the_same_sensors_as_before() {
        assert_eq!(
            ORDER.map(air_sensors::Sensor::key),
            ["pm25", "tvoc", "co2", "humidity", "temperature"]
        );
        assert_eq!(
            [PM25, TVOC, CO2, HUMIDITY, TEMPERATURE].map(|i| ORDER[i].key()),
            ORDER.map(air_sensors::Sensor::key)
        );
        assert_eq!(MAX, [999, 2187, 9999, 100, 60]);
    }

    #[test]
    fn native_corrections_are_shared_by_the_panel_and_archive() {
        let mut offsets = Offsets::default();
        for (sensor, milli, percent, input, expected) in [
            (PM25, -11_000, false, 3., 0.),
            (TVOC, 100_000, false, 2150., 2187.),
            (TVOC, -10_000, true, 250., 225.),
            (TVOC, 100_000, true, 1500., 2187.),
            (CO2, -70_000, true, 550., 400.),
            (CO2, 50_000, true, 600., 900.),
            (CO2, 500_000, false, 9900., 9999.),
            (CO2, -1_000, false, 380., 380.),
            (CO2, 10_000, false, 380., 390.),
            (HUMIDITY, 10_000, false, 50., 60.),
            (HUMIDITY, 10_000, true, 50., 55.),
            (HUMIDITY, 100_000, true, 76., 100.),
            (TEMPERATURE, -1500, false, 24., 22.5),
            (TEMPERATURE, -50_000, false, 0., -20.),
            (TEMPERATURE, 7000, false, 49., 56.),
            (TEMPERATURE, 20000, false, 49., 60.),
        ] {
            offsets.0[sensor] = Adjustment { milli, percent };
            assert!(offsets.valid());
            assert_eq!(offsets.apply(sensor, input), expected);
            assert_eq!(offsets.apply(sensor, 99999.), 99999.);
            assert!(offsets.apply(sensor, f64::NAN).is_nan());
        }
        assert!(!offsets.set_for(5));
        assert_eq!(offsets.apply(5, 88.), 88.);
    }
}
