//! Measurement state shared by physical sensors, simulation and publishers.
use crate::sensors::indices::Indices;
pub use air_sensors::state::{Reading, Sensors, Status};

pub(crate) fn indices(sensors: &Sensors) -> Indices {
    let fresh = |r: Reading| r.fresh_value(r.age_ms);
    Indices::from_sample(
        fresh(sensors.co2),
        fresh(sensors.temperature).filter(|_| sensors.climate_paired()),
        fresh(sensors.humidity),
    )
}
