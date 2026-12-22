//! Recognize the CGS1 firmware executables and shell entry points by basename,
//! and the CO₂ sensor its factory settings select.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// SHT3x, SGPC10 and the SCD30 of early boards share this bus.
pub const I2C_BUS: &str = "/sys/devices/2005e000.i2c/i2c-3";

/// Attributes that every SCD30 driver needs for measurement. The installer and
/// boot guard repeat this check in shell.
pub const SCD30_ATTRS: [&str; 5] = [
    "scd30_set_interval",
    "scd30_triggle_measure", // spelling in the vendor driver
    "scd30_ready_status",
    "scd30_read_data",
    "scd30_co2",
];

// The autonomous launcher owns the complete session. Keep the old boot
// probe limited to the display owner and its watchdog.
pub fn vendor_process(name: &[u8], station: bool) -> bool {
    matches!(name, b"watchdog.sh" | b"SnowApp")
        || station
            && matches!(
                name,
                b"miio_client"
                    | b"miio_helper"
                    | b"miio.sh"
                    | b"miio_client_helper_nomqtt.sh"
                    | b"miio_client_hel"
                    | b"miio_recv_line"
                    | b"miio_send_line"
            )
}

pub fn vendor_command(cmdline: &[u8], station: bool) -> bool {
    let mut argv = cmdline
        .split(|b| *b == 0)
        .map(|arg| arg.rsplit(|b| *b == b'/').next().unwrap_or_default());
    let command = match argv.next() {
        Some(b"ash" | b"sh") => argv.next(),
        Some(b"busybox") if matches!(argv.next(), Some(b"sh" | b"ash")) => argv.next(),
        first => first,
    };
    command.is_some_and(|name| vendor_process(name, station))
}

/// CO2Runner::run on the CGS1. An unknown or duplicate selector is not a
/// reason to probe a different bus.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Co2 {
    Scd30,
    S8,
}

impl Co2 {
    pub fn from_settings(ini: &str) -> Option<Self> {
        let mut fields = ini
            .lines()
            .filter_map(|line| line.strip_prefix("co2_type="));
        match (fields.next(), fields.next()) {
            (Some("1"), None) => Some(Self::Scd30),
            (Some("2"), None) => Some(Self::S8),
            _ => None,
        }
    }

    /// The SCD30 driver directory. The S8 profile uses it to rule out a conflict.
    pub fn driver(bus: &Path) -> PathBuf {
        bus.join("3-0061")
    }

    /// The bound driver must agree with the factory selector. The directory
    /// alone proves nothing: it also exists on S8 boards.
    pub fn check_driver(self, dir: &Path) -> io::Result<()> {
        match self {
            Self::S8 if dir.join("scd30_co2").try_exists()? => {
                return Err(io::Error::other("conflicting CO2 profiles"));
            }
            Self::S8 => (),
            Self::Scd30 => {
                if fs::read_to_string(dir.join("name"))?.trim() != "co2_scd30" {
                    return Err(io::Error::other("unexpected SCD30 driver"));
                }
                for attr in SCD30_ATTRS {
                    if !fs::symlink_metadata(dir.join(attr))?.is_file() {
                        return Err(io::Error::other("invalid SCD30 attribute"));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Scd30 => "Sensirion SCD30",
            Self::S8 => "Senseair S8",
        }
    }
}
