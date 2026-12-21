//! Optional humidity correction and hourly baseline storage for the station.
use super::{hardware, station, Result};
use crate::{
    history::archive::{Archive, Values},
    lifecycle::TvocStart,
    sensors::tvoc,
};
use std::{fs, io, path::Path, time::Duration};

const HOUR: Duration = Duration::from_secs(3600);
/// TVOCRunner::restoreSensor repeats iaq_init after 900 s (cleanBaseline)
/// and reads the new baseline when the 14400 s countdown ends.
const RESET_CLEAN: Duration = Duration::from_secs(900);
const RESET_TOTAL: Duration = Duration::from_secs(14_400);
const RESET_KEY: &str = "tvoc_reset_run";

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
        let node = bus.join(hardware::VOC).join("absolute_humidity");
        let result = station::command(&node, &value.to_string()).map_err(|e| e.to_string());
        (value, result)
    });
    // SnowApp still calls iaq_measure after a failed optional write.
    (written, tvoc::Correction::default().read(bus))
}

/// cleanBaseline: restart the driver's algorithm. SnowApp ignores the result.
pub(super) fn clean(bus: &Path) {
    if let Err(e) = station::command(&bus.join(hardware::VOC).join("iaq_init"), "1") {
        air_journal::report!("TVOC iaq_init failed: {e}");
    }
}

/// The run number of the owner's latest TVOC reset in the display profile.
/// A profile saved before the field existed reads as run 0, so the station
/// reports a run and the panel offers the reset without a settings change.
pub(super) fn reset_request(snapshot: Option<&[u8]>) -> Option<u64> {
    #[derive(serde::Deserialize)]
    struct Fields {
        version: u8,
        #[serde(default)]
        tvoc_reset_run: u64,
    }
    let f = serde_json::from_slice::<Fields>(snapshot?).ok()?;
    (f.version == 1).then_some(f.tvoc_reset_run)
}

/// The last reset run the station acted on, kept in the archive so a
/// restart neither repeats nor loses a request.
pub(super) struct ResetRuns {
    applied: Option<u64>,
}

impl ResetRuns {
    pub(super) fn load(db: &Archive) -> Result<Self> {
        let applied = db.get(RESET_KEY)?.and_then(|v| v.parse().ok());
        Ok(Self { applied })
    }

    pub(super) fn applied(&self) -> Option<u64> {
        self.applied
    }

    /// True for a new request. The saved baseline is removed first, so a
    /// crash after it still ends in a full initialization. The first run
    /// seen and a lower run (lost panel preferences) are only adopted.
    pub(super) fn take(&mut self, db: &Archive, run: Option<u64>) -> Result<bool> {
        let Some(run) = run else {
            return Ok(false);
        };
        if self.applied == Some(run) {
            return Ok(false);
        }
        let new = self.applied.is_some_and(|a| run > a);
        if new {
            db.remove("baseline")?;
        }
        db.put(RESET_KEY, &run.to_string())?;
        self.applied = Some(run);
        Ok(new)
    }
}

pub(super) struct Sensor<'a> {
    bus: &'a Path,
    pub(super) humidity: Humidity,
    pub(super) humidity_failures: u64,
    last_humidity: Option<u32>,
    delay: Duration,
    initializing: bool,
    baseline_due: Duration,
    clean_due: Option<Duration>,
}

impl<'a> Sensor<'a> {
    pub(super) fn new(bus: &'a Path, start: TvocStart) -> Self {
        let version = fs::read_to_string(bus.join(hardware::VOC).join("featureset_version"))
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
            clean_due: None,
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
                    air_journal::report!("TVOC humidity compensation unavailable: {e}");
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

    /// Start the owner's reset: four hours of initialization from now.
    pub(super) fn reset(&mut self, elapsed: Duration) {
        self.initializing = true;
        self.delay = elapsed + RESET_TOTAL;
        self.baseline_due = elapsed + RESET_TOTAL;
        self.clean_due = Some(elapsed + RESET_CLEAN);
    }

    /// True once, when the runner should repeat iaq_init.
    pub(super) fn clean_due(&mut self, elapsed: Duration) -> bool {
        if self.clean_due.is_some_and(|due| elapsed >= due) {
            self.clean_due = None;
            return true;
        }
        false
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
mod tests;
