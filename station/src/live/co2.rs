//! CO₂ on CGS1 4.1.8_0287. Only the S8 owns ttyS0. The SCD30 is
//! already bound to the factory I²C driver. Never touch the raw bus or PMIC.
use super::{
    calibration,
    hardware::{driver, Board},
    probe,
    station::command,
    Result,
};
use crate::sensors::{scd30, uart, Co2Reading};
pub(super) use device_paths::vendor::Co2;
use std::{
    fs::{self, File},
    io::{self, Read, Seek},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

pub(super) fn available(kind: Co2, owner: Option<probe::Handoff>) -> Result<()> {
    Board::device().check_co2(kind)?;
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
    pub(super) fn acquire(kind: Co2, owner: Option<probe::Handoff>) -> Result<Self> {
        match kind {
            Co2::S8 => {
                Board::device().check_co2(kind)?;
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

    /// One step of the owner's calibration request, between two samples.
    pub(super) fn calibrate(
        &mut self,
        service: &mut calibration::Service,
        control: &calibration::Control,
        now: Instant,
    ) {
        match self {
            Self::S8(port) => calibration::step(service, control, port, now),
            Self::Scd30(dev) => calibration::step(service, control, dev, now),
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
        Co2::Scd30.check_driver(dir)?;
        command(&dir.join("scd30_set_interval"), "2")?;
        command(&dir.join("scd30_triggle_measure"), "1")
    }

    // These optional attributes are independent of normal measurement.
    const SET: &str = "scd30_set_recalibration";
    const READ: &str = "scd30_read_recalibration";

    pub(super) fn reference(&self) -> io::Result<u16> {
        let mut text = String::new();
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(self.dir.join(Self::READ))?
            .read_to_string(&mut text)?;
        scd30::decode_reference(&text)
    }

    pub(super) fn recalibrate(&self) -> io::Result<bool> {
        Co2::Scd30
            .check_driver(&self.dir)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        calibration_files(&self.dir)?;
        // Never start a persistent write if confirmation is unavailable.
        self.reference()?;
        // CO2SCD30::restore retries a mismatched reference up to twice.
        // An I/O error leaves the write outcome unknown, so stop immediately.
        for _ in 0..3 {
            let mut out = fs::OpenOptions::new()
                .write(true)
                .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
                .open(self.dir.join(Self::SET))?;
            io::Write::write_all(&mut out, format!("{}\n", scd30::REFERENCE).as_bytes())?;
            drop(out);
            if self.reference()? == scd30::REFERENCE {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn sample(&mut self, timeout: Duration) -> io::Result<Co2Reading> {
        let deadline = Instant::now() + timeout;
        loop {
            if scd30::decode_ready(&fs::read_to_string(self.dir.join("scd30_ready_status"))?)? {
                break;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(left.min(Duration::from_millis(50)));
        }
        // SnowApp's refreshValue latches the new frame before reading ppm.
        let mut latch = fs::OpenOptions::new()
            .write(true)
            .open(self.dir.join("scd30_read_data"))?;
        io::Write::write_all(&mut latch, b"0\n")?;
        self.value.rewind()?;
        let mut text = String::new();
        self.value.read_to_string(&mut text)?;
        scd30::decode(&text)
    }
}

/// Both files are needed: a write that cannot be read back is never started.
pub(super) fn calibration_files(dir: &Path) -> io::Result<()> {
    for attr in [Scd30::SET, Scd30::READ] {
        if !fs::symlink_metadata(dir.join(attr))?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
