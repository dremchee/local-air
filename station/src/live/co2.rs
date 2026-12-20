//! CO₂ on CGS1 4.1.8_0287. Only the S8 owns ttyS0. The SCD30 is
//! already bound to the factory I²C driver. Never touch the raw bus or PMIC.
use super::{direct::BUS, probe, station::command, Result};
use crate::sensors::{uart, Co2Reading};
pub(super) use device_paths::vendor::Co2;
use std::{
    fs::{self, File},
    io::{self, Read, Seek},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

const ATTRS: [&str; 5] = [
    "scd30_set_interval",
    "scd30_triggle_measure", // spelling in the vendor driver
    "scd30_ready_status",
    "scd30_read_data",
    "scd30_co2",
];

pub(super) fn configured() -> Result<Co2> {
    Co2::from_settings(&fs::read_to_string("/data/etc/setting.ini")?)
        .ok_or_else(|| "unknown or ambiguous CO2 profile".into())
}

pub(crate) fn co2_ready() -> Result<bool> {
    Ok(match configured()? {
        Co2::S8 => Path::new("/dev/ttyS0").try_exists()?,
        Co2::Scd30 => check(Co2::Scd30, &driver()).is_ok(),
    })
}

pub(super) fn driver() -> PathBuf {
    Path::new(BUS).join("3-0061")
}

pub(super) fn check(kind: Co2, dir: &Path) -> Result<()> {
    match kind {
        Co2::S8 if dir.join("scd30_co2").try_exists()? => {
            return Err("conflicting CO2 profiles".into())
        }
        Co2::S8 => (),
        Co2::Scd30 => {
            if fs::read_to_string(dir.join("name"))?.trim() != "co2_scd30" {
                return Err("unexpected SCD30 driver".into());
            }
            for attr in ATTRS {
                if !fs::symlink_metadata(dir.join(attr))?.is_file() {
                    return Err("invalid SCD30 attribute".into());
                }
            }
        }
    }
    Ok(())
}

pub(super) fn available(kind: Co2, owner: Option<probe::Handoff>) -> Result<()> {
    check(kind, &driver())?;
    match kind {
        Co2::S8 => probe::available(owner),
        Co2::Scd30 => {
            probe::attribute_available(Path::new("/proc"), &driver().join("scd30_co2"), owner)
        }
    }
}

pub(super) enum Sensor {
    S8(uart::Co2),
    Scd30(Scd30),
}

impl Sensor {
    pub(super) fn calibration_supported(&self) -> bool {
        match self {
            Self::S8(_) => true,
            Self::Scd30(dev) => dev.calibration_files().is_ok(),
        }
    }

    pub(super) fn acquire(kind: Co2, owner: Option<probe::Handoff>) -> Result<Self> {
        match kind {
            Co2::S8 => {
                check(kind, &driver())?;
                Ok(Self::S8(probe::acquire(owner)?))
            }
            Co2::Scd30 => {
                available(kind, owner)?;
                let sensor = Scd30::open(driver())?;
                available(kind, owner)?;
                Ok(Self::Scd30(sensor))
            }
        }
    }

    pub(super) fn sample(
        &mut self,
        timeout: Duration,
    ) -> std::result::Result<Co2Reading, uart::Error> {
        match self {
            Self::S8(port) => port.sample_with_timeout(timeout),
            Self::Scd30(dev) => Ok(dev.sample(timeout)?),
        }
    }
}

pub(super) struct Scd30 {
    dir: PathBuf,
    // Keep the attribute open so the USB verifier can check the worker's FD.
    value: File,
}

impl Scd30 {
    pub(super) fn open(dir: PathBuf) -> io::Result<Self> {
        let value = File::open(dir.join("scd30_co2"))?;
        Ok(Self { dir, value })
    }

    pub(super) fn start(dir: &Path) -> Result<()> {
        check(Co2::Scd30, dir)?;
        command(&dir.join("scd30_set_interval"), "2")?;
        command(&dir.join("scd30_triggle_measure"), "1")
    }

    // These optional attributes are independent of normal measurement.
    const SET: &str = "scd30_set_recalibration";
    const READ: &str = "scd30_read_recalibration";
    pub(super) const REFERENCE: u16 = 405;

    fn calibration_files(&self) -> io::Result<()> {
        for attr in [Self::SET, Self::READ] {
            if !fs::symlink_metadata(self.dir.join(attr))?.is_file() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
        }
        Ok(())
    }

    pub(super) fn reference(&self) -> io::Result<u16> {
        let mut text = String::new();
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(self.dir.join(Self::READ))?
            .read_to_string(&mut text)?;
        // Factory 4.1.8_0287 sysfs format: "recalibration = %d".
        let (key, value) = text
            .trim()
            .split_once('=')
            .ok_or(io::ErrorKind::InvalidData)?;
        if key.trim() != "recalibration" || !value.trim().bytes().all(|b| b.is_ascii_digit()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        value
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|v| (400..=2000).contains(v))
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    pub(super) fn recalibrate(&self) -> io::Result<bool> {
        check(Co2::Scd30, &self.dir).map_err(|_| io::ErrorKind::InvalidData)?;
        self.calibration_files()?;
        // Never start a persistent write if confirmation is unavailable.
        self.reference()?;
        // CO2SCD30::restore retries a mismatched reference up to twice.
        // An I/O error leaves the write outcome unknown, so stop immediately.
        for _ in 0..3 {
            let mut out = fs::OpenOptions::new()
                .write(true)
                .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
                .open(self.dir.join(Self::SET))?;
            io::Write::write_all(&mut out, format!("{}\n", Self::REFERENCE).as_bytes())?;
            drop(out);
            if self.reference()? == Self::REFERENCE {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn sample(&mut self, timeout: Duration) -> io::Result<Co2Reading> {
        let deadline = Instant::now() + timeout;
        loop {
            match fs::read_to_string(self.dir.join("scd30_ready_status"))?.trim() {
                "1" => break,
                "0" => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    thread::sleep(left.min(Duration::from_millis(50)));
                }
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
        // SnowApp's refreshValue latches the new frame before reading ppm.
        let mut latch = fs::OpenOptions::new()
            .write(true)
            .open(self.dir.join("scd30_read_data"))?;
        io::Write::write_all(&mut latch, b"0\n")?;
        self.value.rewind()?;
        let mut text = String::new();
        self.value.read_to_string(&mut text)?;
        decode(&text)
    }
}

// The driver exports the four big-endian IEEE-754 bytes as hexadecimal.
// Never let zero, malformed data or NaN become a plausible clamped value.
fn decode(text: &str) -> io::Result<Co2Reading> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "invalid SCD30 CO2");
    let mut digits = String::new();
    for hex in text
        .split_ascii_whitespace()
        .flat_map(|group| group.strip_prefix("0x").unwrap_or(group).split("0x"))
    {
        if !matches!(hex.len(), 2 | 4 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        digits.push_str(hex);
    }
    if digits.len() != 8 {
        return Err(bad());
    }
    let ppm = f32::from_bits(u32::from_str_radix(&digits, 16).map_err(|_| bad())?);
    if !(1.0..=40_000.0).contains(&ppm) {
        return Err(bad());
    }
    let raw_ppm = ppm.round() as u16;
    Ok(Co2Reading {
        raw_ppm,
        ppm: f32::from(raw_ppm).clamp(400., 9999.),
    })
}

#[cfg(test)]
mod tests;
