//! What this CGS1 has: the CO₂ sensor chosen by the factory settings, checked
//! against the bound drivers, and what that sensor supports. Read-only.
use super::{
    co2::{self, Co2},
    Result,
};
use crate::sensors::trh::DEVICE as CLIMATE;
pub(super) use crate::sensors::tvoc::DEVICE as VOC;
use device_paths::vendor::I2C_BUS;
use std::{
    fs,
    path::{Path, PathBuf},
};

const SETTINGS: &str = "/data/etc/setting.ini";
const CO2_PORT: &str = "/dev/ttyS0";
pub(super) const SENSOR_POWER: &str = "/sys/devices/pwm-sensor.27/enable";
pub(super) const CO2_POWER: &str = "/sys/devices/pwm-co2.29/enable";

/// The detection result shared by the sensor adapters and the published state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Hardware {
    pub co2: Co2,
    /// Fresh-air calibration. Optional in the SCD30 driver.
    pub co2_calibration: bool,
}

/// The file system to inspect. Tests use a directory with a virtual CGS1.
pub(super) struct Board {
    root: PathBuf,
}

impl Board {
    pub fn device() -> Self {
        Self { root: "/".into() }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    pub fn bus(&self) -> PathBuf {
        self.at(I2C_BUS)
    }

    pub fn sys(&self) -> PathBuf {
        self.at("/sys")
    }

    /// The factory selector alone, before any driver is available.
    pub fn configured(&self) -> Result<Co2> {
        Co2::from_settings(&fs::read_to_string(self.at(SETTINGS))?)
            .ok_or_else(|| "unknown or ambiguous CO2 profile".into())
    }

    /// The selected sensor's interface has appeared during a cold start.
    pub fn co2_ready(&self) -> Result<bool> {
        let kind = self.configured()?;
        Ok(match kind {
            Co2::S8 => self.port_present(kind)?,
            Co2::Scd30 => self.check_co2(kind).is_ok(),
        })
    }

    pub fn port_present(&self, kind: Co2) -> Result<bool> {
        Ok(match kind {
            Co2::S8 => self.at(CO2_PORT).try_exists()?,
            Co2::Scd30 => true,
        })
    }

    pub fn check_co2(&self, kind: Co2) -> Result<()> {
        Ok(kind.check_driver(&Co2::driver(&self.bus()))?)
    }

    pub fn detect(&self) -> Result<Hardware> {
        self.verify(self.configured()?)
    }

    /// Check the whole sensor board against an already selected profile.
    pub fn verify(&self, kind: Co2) -> Result<Hardware> {
        self.check_co2(kind)?;
        for (sensor, name) in [(CLIMATE, "sht3x_sensor"), (VOC, "voc_sgpc10")] {
            if fs::read_to_string(self.bus().join(sensor).join("name"))?.trim() != name {
                return Err("unexpected I2C device".into());
            }
        }
        let s8_power = (kind == Co2::S8).then_some(CO2_POWER);
        for node in [Some(SENSOR_POWER), s8_power].into_iter().flatten() {
            if !fs::symlink_metadata(self.at(node))?.is_file() {
                return Err("missing sensor power control".into());
            }
        }
        Ok(Hardware {
            co2: kind,
            co2_calibration: match kind {
                Co2::S8 => true,
                Co2::Scd30 => co2::calibration_files(&Co2::driver(&self.bus())).is_ok(),
            },
        })
    }
}

pub(super) fn driver() -> PathBuf {
    Co2::driver(Path::new(I2C_BUS))
}

#[cfg(test)]
pub(super) mod tests;
