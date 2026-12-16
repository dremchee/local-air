//! Optional humidity correction and hourly baseline storage for the station.
use super::{station, Result};
use crate::{
    history::archive::{Archive, Values},
    lifecycle::TvocStart,
    sensors::tvoc,
};
use std::{fs, io, path::Path, time::Duration};

const HOUR: Duration = Duration::from_secs(3600);

// TVOCAPI::setHumidity takes the last corrected °C and % RH before UI offsets.
// The CGS1 driver accepts a decimal integer in mg/m³.
fn absolute_humidity(celsius: f32, percent: f32) -> Option<u32> {
    if !(-20.0..=50.0).contains(&celsius) || !(0.0..=100.0).contains(&percent) {
        return None;
    }
    let t = f64::from(celsius);
    let vapour = 216.7 * f64::from(percent) * 6.112 * (17.62 * t / (243.12 + t)).exp();
    Some((vapour / 100.0 * 1000.0 / (273.15 + t)).round() as u32)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    Initializing(Duration),
    Preparing { left: Duration, total: Duration },
    Ready,
}

// A successful sysfs write only confirms that the driver accepted the command.
// The node is write-only. Keep the outcome separate from the next calculated value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(
    tag = "humidity_status",
    content = "humidity_mg_m3",
    rename_all = "snake_case"
)]
pub(super) enum Humidity {
    VersionUnknown,
    Unsupported,
    Waiting,
    Written(u32),
    WriteFailed(u32),
}

/// A humidity value sent to the driver and the outcome of the write.
pub(super) type Written = (u32, std::result::Result<(), String>);

/// TVOCRunner's I/O: optional humidity write, then iaq_measure. It touches no
/// shared state, so a stalled driver blocks only its own runner thread.
pub(super) fn measure(
    bus: &Path,
    humidity: Option<u32>,
) -> (Option<Written>, io::Result<tvoc::Reading>) {
    let written = humidity.map(|value| {
        let node = bus.join(station::VOC).join("absolute_humidity");
        let result = station::command(&node, &value.to_string()).map_err(|e| e.to_string());
        (value, result)
    });
    // SnowApp still calls iaq_measure after a failed optional write.
    (written, tvoc::Correction::default().read(bus))
}

pub(super) struct Sensor<'a> {
    bus: &'a Path,
    pub(super) humidity: Humidity,
    pub(super) humidity_failures: u64,
    last_humidity: Option<u32>,
    delay: Duration,
    initializing: bool,
    baseline_due: Duration,
}

impl<'a> Sensor<'a> {
    pub(super) fn new(bus: &'a Path, start: TvocStart) -> Self {
        let version = fs::read_to_string(bus.join(station::VOC).join("featureset_version"))
            .ok()
            .and_then(|v| v.trim().parse::<i32>().ok());
        Self {
            bus,
            humidity: match version {
                None => Humidity::VersionUnknown,
                Some(v) if v > 31 => Humidity::Waiting,
                Some(_) => Humidity::Unsupported,
            },
            humidity_failures: 0,
            last_humidity: None,
            delay: start.delay(),
            initializing: matches!(start, TvocStart::Initialize),
            baseline_due: start.delay().max(HOUR),
        }
    }

    #[cfg(test)]
    pub(super) fn read(&mut self) -> io::Result<tvoc::Reading> {
        let (written, reading) = measure(self.bus, self.last_humidity);
        self.written(written);
        reading
    }

    /// The compensation the TVOC runner should write before its next read.
    pub(super) fn target(&self) -> Option<u32> {
        self.last_humidity
    }

    /// Record the outcome of the runner's optional humidity write.
    pub(super) fn written(&mut self, outcome: Option<Written>) {
        let Some((value, result)) = outcome else {
            return;
        };
        self.humidity = match result {
            Ok(()) => Humidity::Written(value),
            Err(e) => {
                if !matches!(self.humidity, Humidity::WriteFailed(_)) {
                    eprintln!("TVOC humidity compensation unavailable: {e}");
                }
                self.humidity_failures = self.humidity_failures.saturating_add(1);
                Humidity::WriteFailed(value)
            }
        };
    }

    pub(super) fn compensate_next(&mut self, values: Values) {
        if !matches!(
            self.humidity,
            Humidity::VersionUnknown | Humidity::Unsupported
        ) {
            if let (Some(t), Some(rh)) = (values[1], values[2]) {
                if let Some(mg) = absolute_humidity(t, rh) {
                    self.last_humidity = Some(mg);
                }
            }
        }
    }

    pub(super) fn progress(&self, elapsed: Duration) -> Progress {
        let left = self.delay.saturating_sub(elapsed);
        if self.initializing {
            Progress::Initializing(left)
        } else if left.is_zero() {
            Progress::Ready
        } else {
            Progress::Preparing {
                left,
                total: self.delay,
            }
        }
    }

    pub(super) fn check_baseline(
        &mut self,
        db: &Archive,
        at: Option<u64>,
        elapsed: Duration,
        measured: bool,
    ) -> Result<()> {
        // Cold initialization needs a driver baseline even without a wall
        // clock. Routine saves also require a sample and a trusted timestamp.
        if elapsed < self.baseline_due || (!self.initializing && (!measured || at.is_none())) {
            return Ok(());
        }
        // TVOCRunner starts its retry timer before reading the driver.
        self.baseline_due = elapsed + HOUR;
        let value = station::acquire_baseline(self.bus)?;
        self.initializing = false;
        if let Some(at) = at {
            station::save_baseline(db, value, at)?;
        } else {
            // Re-read on clock recovery. Never backdate the offline baseline.
            self.baseline_due = elapsed;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supervisor::shutdown::fixture;
    use serde_json::json;

    const AT: u64 = 1_797_336_000_000;
    const POINT: Values = [Some(800.), Some(25.), Some(50.), Some(210.)];

    #[test]
    fn stock_formula_uses_mg_per_cubic_metre() {
        for (c, rh, mg) in [
            (-20., 100., 1078),
            (0., 100., 4849),
            (15., 0., 0),
            (20., 50., 8621),
            (25., 50., 11484),
            (25.9, 37.3, 9010),
            (50., 100., 82785),
        ] {
            assert_eq!(absolute_humidity(c, rh), Some(mg));
        }
        for (c, rh) in [(99999., 10.), (20., 99999.), (f32::NAN, 1.), (10., -1.)] {
            assert!(absolute_humidity(c, rh).is_none());
        }
    }

    #[test]
    fn version_gate_and_humidity_write_failures_do_not_mask_measurements() {
        fixture("voc-compensate", |_, dir| {
            let node = dir.join(station::VOC);
            fs::create_dir(&node).unwrap();
            let version = node.join("featureset_version");
            let humidity = node.join("absolute_humidity");
            fs::write(node.join("iaq_measure"), "tvoc 250\n").unwrap();
            for v in [None, Some("31"), Some("0x22"), Some("32"), Some("34\n")] {
                if let Some(text) = v {
                    fs::write(&version, text).unwrap();
                }
                fs::write(&humidity, "").unwrap();
                let mut gas = Sensor::new(dir, TvocStart::Prepare(Duration::ZERO));
                let read = |gas: &mut Sensor| assert_eq!(gas.read().unwrap().ppb, 200.);
                let mut incomplete = POINT;
                incomplete[2] = None;
                gas.compensate_next(incomplete);
                read(&mut gas);
                assert_eq!(fs::read(&humidity).unwrap(), b"");
                gas.compensate_next(POINT);
                let expected = match v {
                    Some("32" | "34\n") => Humidity::Waiting,
                    Some("31") => Humidity::Unsupported,
                    _ => Humidity::VersionUnknown,
                };
                assert_eq!(gas.humidity, expected);
                read(&mut gas);
                if matches!(v, Some("32" | "34\n")) {
                    assert_eq!(gas.humidity, Humidity::Written(11484));
                    assert_eq!(fs::read(&humidity).unwrap(), b"11484\n");
                    fs::remove_file(&humidity).unwrap();
                    read(&mut gas);
                    assert_eq!(gas.humidity, Humidity::WriteFailed(11484));
                    assert!(!humidity.exists());
                    read(&mut gas);
                    assert_eq!(gas.humidity_failures, 2);
                    fs::write(&humidity, "").unwrap();
                    gas.compensate_next([None; 4]);
                    read(&mut gas);
                    assert_eq!(gas.humidity, Humidity::Written(11484));
                    assert_eq!(gas.humidity_failures, 2);
                    assert_eq!(fs::read(&humidity).unwrap(), b"11484\n");
                } else {
                    assert_eq!(gas.humidity, expected);
                    assert_eq!(gas.humidity_failures, 0);
                    assert!(fs::read(&humidity).unwrap().is_empty());
                }
            }
        });
    }

    #[test]
    fn due_baseline_waits_for_confirmed_time_without_stopping_compensation() {
        fixture("voc-clock", |_, dir| {
            let node = dir.join(station::VOC);
            fs::create_dir(&node).unwrap();
            fs::write(node.join("featureset_version"), "34").unwrap();
            fs::write(node.join("iaq_baseline"), "1234abcd").unwrap();
            let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            let mut gas = Sensor::new(dir, TvocStart::Prepare(Duration::ZERO));
            gas.compensate_next(POINT);
            gas.check_baseline(&db, None, HOUR, true).unwrap();
            assert_eq!(gas.last_humidity, Some(11484));
            assert!(db.get("baseline").unwrap().is_none());
            gas.check_baseline(&db, Some(AT), HOUR + Duration::from_secs(2), true)
                .unwrap();
            let data: serde_json::Value =
                serde_json::from_str(&db.get("baseline").unwrap().unwrap()).unwrap();
            assert_eq!(data["saved_s"], AT / 1000);
        });
    }

    #[test]
    fn cold_start_without_clock_qualifies_locally_then_reads_again_for_storage() {
        fixture("voc-undated", |_, dir| {
            let node = dir.join(station::VOC);
            fs::create_dir(&node).unwrap();
            let path = node.join("iaq_baseline");
            let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            let mut sensor = Sensor::new(dir, TvocStart::Initialize);
            fs::write(&path, "1234abcd").unwrap();
            // The baseline timer is independent of the current iaq_measure.
            sensor.check_baseline(&db, None, 4 * HOUR, false).unwrap();
            assert_eq!(sensor.progress(4 * HOUR), Progress::Ready);
            assert!(db.get("baseline").unwrap().is_none());
            fs::write(&path, "aabb0001").unwrap();
            sensor
                .check_baseline(&db, Some(AT), 4 * HOUR + Duration::from_secs(2), true)
                .unwrap();
            let b: serde_json::Value =
                serde_json::from_str(&db.get("baseline").unwrap().unwrap()).unwrap();
            assert_eq!(b, json!({"value":"aabb0001","saved_s":AT/1000}));
        });
    }

    #[test]
    fn storage_error_does_not_undo_driver_readiness_or_change_the_previous_baseline() {
        fixture("voc-store-error", |_, dir| {
            let node = dir.join(station::VOC);
            fs::create_dir(&node).unwrap();
            let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            let previous = r#"{"value":"abcdef12","saved_s":1577836800}"#;
            db.put("baseline", previous).unwrap();
            db.connection()
                .execute_batch("PRAGMA query_only=ON")
                .unwrap();
            let mut sensor = Sensor::new(dir, TvocStart::Initialize);
            fs::write(node.join("iaq_baseline"), "1234abcd").unwrap();
            assert!(sensor
                .check_baseline(&db, Some(AT), 4 * HOUR, true)
                .is_err());
            assert_eq!(sensor.progress(4 * HOUR), Progress::Ready);
            assert_eq!(db.get("baseline").unwrap().as_deref(), Some(previous));
            db.connection()
                .execute_batch("PRAGMA query_only=OFF")
                .unwrap();
            sensor
                .check_baseline(&db, Some(AT + 3600000), 5 * HOUR, true)
                .unwrap();
            assert!(db.get("baseline").unwrap().unwrap().contains("1234abcd"));
        });
    }

    #[test]
    fn hourly_baseline_only_after_ready_preserves_previous_on_failure() {
        fixture("voc-baseline", |_, dir| {
            let node = dir.join(station::VOC);
            fs::create_dir(&node).unwrap();
            let path = node.join("iaq_baseline");
            let db = Archive::open(&dir.join("history.sqlite3")).unwrap();
            let mut sensor = Sensor::new(dir, TvocStart::Prepare(Duration::from_secs(720)));
            assert_eq!(
                sensor.progress(Duration::from_secs(719)),
                Progress::Preparing {
                    left: Duration::from_secs(1),
                    total: Duration::from_secs(720)
                }
            );
            assert_eq!(sensor.progress(Duration::from_secs(720)), Progress::Ready);
            let mut update = |s, values: Values| {
                sensor.check_baseline(
                    &db,
                    Some(AT + s * 1000),
                    Duration::from_secs(s),
                    values[3].is_some(),
                )
            };
            fs::write(&path, "0xAB62ff09\n").unwrap();
            update(3599, POINT).unwrap();
            update(3600, [None; 4]).unwrap();
            assert!(db.get("baseline").unwrap().is_none());
            update(3602, POINT).unwrap();
            let good = db.get("baseline").unwrap().unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&good).unwrap(),
                json!({"value":"ab62ff09","saved_s":AT/1000+3602})
            );
            fs::write(&path, "0x0xab62ff09\n").unwrap();
            update(7201, POINT).unwrap();
            assert!(update(7202, POINT).is_err());
            fs::write(&path, "ffffffff\n").unwrap();
            assert!(update(10802, POINT).is_err());
            assert_eq!(db.get("baseline").unwrap(), Some(good));
            fs::write(&path, "1234abcd\n").unwrap();
            update(14402, POINT).unwrap();
            assert_eq!(sensor.progress(4 * HOUR), Progress::Ready);
            drop(db);
            let reopened = Archive::open(&dir.join("history.sqlite3")).unwrap();
            let latest = reopened.get("baseline").unwrap().unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&latest).unwrap(),
                json!({"value":"1234abcd","saved_s":AT/1000+14402})
            );
            let mut cold = Sensor::new(dir, TvocStart::Initialize);
            fs::write(&path, "c001beef\n").unwrap();
            cold.check_baseline(&reopened, Some(AT + 20_000_000), 3 * HOUR, true)
                .unwrap();
            assert_eq!(reopened.get("baseline").unwrap(), Some(latest.clone()));
            assert!(cold
                .check_baseline(&reopened, Some(1000), 4 * HOUR, true)
                .is_err());
            assert_eq!(reopened.get("baseline").unwrap(), Some(latest));
            cold.check_baseline(&reopened, Some(AT + 28_000_000), 5 * HOUR, true)
                .unwrap();
            assert!(reopened
                .get("baseline")
                .unwrap()
                .unwrap()
                .contains("c001beef"));
        });
    }
}
