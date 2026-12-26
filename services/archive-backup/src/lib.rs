//! Portable LAH1 quarter samples and a private, single-request backup channel.
#![forbid(unsafe_code)]
use air_sensors::archive::{CLOCK, QUARTERS as LIMIT, STEP, TOLERANCE};
use serde::{de, Deserialize, Serialize};
use std::fmt;

pub mod channel;
#[cfg(feature = "storage")]
pub mod storage;

pub const MAX_RECORD: usize = 4096;
pub const MAX_BYTES: usize = 512 * 1024;

// UTC slot, observation, raw channels and sparse corrected values.
// Both arrays use `air_sensors::archive::ORDER`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Quarter(
    pub u64,
    pub u64,
    pub [Option<f32>; 5],
    pub Option<[Option<f64>; 5]>,
);

pub fn decode<'de, D: de::Deserializer<'de>>(d: D) -> Result<Vec<Quarter>, D::Error> {
    struct Rows;
    impl<'de> de::Visitor<'de> for Rows {
        type Value = Vec<Quarter>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("at most 31 days of quarters")
        }
        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            while let Some(row) = seq.next_element()? {
                if rows.len() == LIMIT {
                    return Err(de::Error::invalid_length(LIMIT + 1, &self));
                }
                rows.push(row);
            }
            Ok(rows)
        }
    }
    d.deserialize_seq(Rows)
}

pub fn check(rows: &[Quarter]) -> Result<(), u16> {
    let mut previous = 0;
    for &Quarter(slot, at, raw, display) in rows {
        if !CLOCK.contains(&slot)
            || !CLOCK.contains(&at)
            || !slot.is_multiple_of(STEP)
            || slot <= previous
            || at > slot
            || slot - at > TOLERANCE
            || display.is_some_and(|d| d.iter().all(Option::is_none))
        {
            return Err(422);
        }
        let changes = display.unwrap_or_default();
        for (i, (min, max)) in [
            (0., 9999.),
            (-20., 60.),
            (0., 100.),
            (0., 2187.),
            (0., 999.),
        ]
        .into_iter()
        .enumerate()
        {
            let range = min..=max;
            if raw[i].is_some_and(|x| !range.contains(&f64::from(x)))
                || changes[i].is_some_and(|x| raw[i].is_none() || !range.contains(&x))
            {
                return Err(422);
            }
        }
        previous = slot;
    }
    if let Some(first) = rows.first() {
        if previous - first.0 >= STEP * LIMIT as u64 {
            return Err(422);
        }
    }
    Ok(())
}
