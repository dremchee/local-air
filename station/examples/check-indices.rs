//! Standalone host example for checking quarter-hour indices. No SQLite or window aggregation here.
use air_service::sensors::indices::{pmv, poa, Indices};
use std::io;

fn main() -> serde_json::Result<()> {
    let samples: Vec<[Option<f32>; 3]> = serde_json::from_reader(io::stdin().lock())?;
    let indices: Vec<_> = samples
        .into_iter()
        .map(|[co2, t, rh]| Indices {
            poa: co2.and_then(poa),
            pmv: t.zip(rh).and_then(|(t, rh)| pmv(t, rh)),
        })
        .collect();
    serde_json::to_writer(io::stdout().lock(), &indices)
}
