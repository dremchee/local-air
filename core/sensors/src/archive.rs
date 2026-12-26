//! The LAH1 archive format, shared by the collector that records it and the
//! backup helper that exports and imports quarters. Stored files depend on every
//! value here. Durability settings stay with each writer.
use crate::Sensor;
use std::ops::Range;

/// SQLite `application_id`.
pub const ID: u32 = u32::from_be_bytes(*b"LAH1");
/// SQLite `user_version`.
pub const VERSION: u32 = 1;
/// One quarter hour in milliseconds. Slots are UTC multiples of it.
pub const STEP: u64 = 900_000;
/// How long before its slot a quarter may have been observed, in milliseconds.
pub const TOLERANCE: u64 = 6000;
/// The most quarters an archive keeps: the current one and 31 days in all.
pub const QUARTERS: usize = 31 * 96;
/// SQLite `max_page_count`, a limit on flash use.
pub const MAX_PAGES: u32 = 512;
/// Accepted wall times in milliseconds, 2020 to 2100 UTC.
pub const CLOCK: Range<u64> = 1_577_836_800_000..4_102_444_800_000;
/// Channel order of the `readings` columns. PM2.5 comes last, from its own
/// table. Backup files use the same order.
pub const ORDER: [Sensor; 5] = [
    Sensor::Co2,
    Sensor::Temperature,
    Sensor::Humidity,
    Sensor::Tvoc,
    Sensor::Pm25,
];
