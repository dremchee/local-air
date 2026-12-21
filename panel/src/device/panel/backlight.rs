//! Physical LCD brightness and ambient-light access.
use crate::{fs, Result};

const LIGHT: &str = "/sys/class/backlight/rk28_bl/brightness";
const ACTUAL: &str = "/sys/class/backlight/rk28_bl/actual_brightness";
const LUX: &str = "/sys/bus/i2c/devices/3-0023/bh1721";

fn number(file: &str) -> Result<u16> {
    Ok(fs::read_to_string(file)?.trim().parse()?)
}

pub(super) fn supported() -> Result<bool> {
    Ok(number("/sys/class/backlight/rk28_bl/max_brightness")? == 1000)
}

pub(super) fn current() -> Result<u16> {
    number(LIGHT)
}

pub(super) fn read_actual() -> Result<u16> {
    number(ACTUAL)
}

pub(super) fn read_lux() -> Option<u32> {
    fs::read_to_string(LUX).ok()?.trim().parse().ok()
}

pub(super) struct Backlight {
    original: u16,
    applied: u16,
    pub actual: u16,
    pub lux: Option<u32>,
}

impl Backlight {
    pub fn new(applied: u16, station: bool) -> Self {
        let original = if station {
            applied
        } else {
            std::env::var("AIR_INITIAL_LIGHT")
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(applied)
        }
        .clamp(20, 1000);
        Self {
            original,
            applied,
            actual: applied,
            lux: None,
        }
    }

    pub fn initial(&self) -> u16 {
        self.original
    }

    pub fn applied(&self) -> u16 {
        self.applied
    }

    pub fn refresh_actual(&mut self) -> Result<()> {
        self.actual = read_actual()?;
        Ok(())
    }

    pub fn apply(&mut self, level: u16) -> Result<()> {
        if level != self.applied {
            fs::write(LIGHT, format!("{level}\n"))?;
            self.applied = level;
            self.refresh_actual()?;
        }
        Ok(())
    }
}

impl Drop for Backlight {
    fn drop(&mut self) {
        if self.applied != self.original {
            let _ = fs::write(LIGHT, format!("{}\n", self.original));
        }
    }
}
