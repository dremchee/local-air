//! SHT3x and CGS1 enclosure heat compensation (firmware 4.1.8_0287).
use std::{fs, io, path::Path};

/// SHT3x directory on the sensor I²C bus.
pub const DEVICE: &str = "3-0044";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub milli_celsius: i32,
    pub milli_percent: i32,
}

pub fn read(bus: &Path) -> io::Result<Sample> {
    // The spelling is part of the CGS1 kernel ABI.
    decode(&fs::read_to_string(bus.join(DEVICE).join("temper_humidy"))?)
}

pub fn decode(text: &str) -> io::Result<Sample> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid temper_humidy");
    let (t, h) = text.trim().split_once(',').ok_or_else(invalid)?;
    let milli_celsius = t.parse().map_err(|_| invalid())?;
    let milli_percent = h.parse().map_err(|_| invalid())?;
    if !(-45000..=130000).contains(&milli_celsius) || !(0..=100000).contains(&milli_percent) {
        return Err(invalid());
    }
    Ok(Sample {
        milli_celsius,
        milli_percent,
    })
}

/// Inputs sampled alongside each measurement. Brightness and load are per mille.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DeviceState {
    pub wifi: bool,
    pub screen_on: bool,
    /// Thermal input (node brightness), already adjusted for the LCD driver.
    pub brightness: u16,
    pub cpu_load: u16,
    pub charging: bool,
    /// Firmware's node.m_CurrentMA field, in its original units.
    pub current_ma: i32,
}

/// Temperature contributions in degrees Celsius. Default starts cold.
#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Heat {
    pub basic: f64,
    pub wifi: f64,
    pub brightness: f64,
    pub cpu_load: f64,
    pub battery: f64,
    pub charging: f64,
    pub warm_start: f64,
    pub warm_target: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub filtered_celsius: f32,
    pub celsius: f32,
    pub relative_percent: f32,
}

#[derive(Default)]
pub struct Filter {
    heat: Heat,
    window: [f32; 20],
    next: usize,
    count: usize,
}

impl Sample {
    fn temperature(self) -> f32 {
        tenth(self.milli_celsius as f32 / 1000.0).clamp(-20.0, 60.0)
    }
}

fn tenth(value: f32) -> f32 {
    ((f64::from(value) * 10.0).round() / 10.0) as f32
}

// TempFixPart::adjust uses ten time constants per source. On cooling,
// progress is measured from full power towards the new target.
fn adjust(current: &mut f64, full: f64, level: f64, times: &[u16; 10]) -> f32 {
    let target = full * level;
    let (progress, delta) = if current.abs() > target.abs() {
        if full == target {
            return *current as f32;
        }
        ((full - *current) / (full - target), target - full)
    } else {
        if target == 0.0 {
            return *current as f32;
        }
        (*current / target, target)
    };
    if progress < 1.0 {
        let band = (10.0 * progress.max(0.0)) as usize;
        *current += delta / 10.0 / f64::from(times[band]);
    }
    *current as f32
}

const BASIC: [u16; 10] = [165, 132, 189, 243, 324, 306, 471, 584, 1016, 3053];
const SWITCH: [u16; 10] = [154, 208, 310, 221, 270, 293, 422, 562, 1118, 2376];
const LCD: [u16; 10] = [20, 84, 112, 124, 148, 241, 323, 375, 658, 2054];
const CPU: [u16; 10] = [400, 300, 300, 300, 430, 418, 418, 418, 818, 1481];
const BATTERY: [u16; 10] = [88, 134, 874, 1612, 1770, 1957, 2481, 2870, 2746, 4860];
const WARM: [u16; 10] = [165, 182, 219, 263, 324, 406, 571, 684, 1016, 3053];

impl Filter {
    pub fn new(heat: Heat) -> Self {
        Self {
            heat,
            ..Self::default()
        }
    }

    pub fn heat(&self) -> Heat {
        self.heat
    }

    fn push_temperature(&mut self, raw: f32, state: DeviceState) {
        let level = |v: u16| f64::from(v.min(1000)) / 1000.0;
        let brightness = if state.screen_on {
            level(state.brightness)
        } else {
            0.0
        };
        let h = &mut self.heat;
        let mut t = raw;
        t -= adjust(&mut h.basic, 1.5, 1.0, &BASIC);
        t -= adjust(&mut h.wifi, 0.1, f64::from(state.wifi), &SWITCH);
        t -= adjust(&mut h.brightness, 1.1, brightness, &LCD);
        t -= adjust(&mut h.cpu_load, 2.0, level(state.cpu_load), &CPU);
        t -= adjust(&mut h.battery, -0.2, f64::from(!state.charging), &BATTERY);
        t -= adjust(
            &mut h.charging,
            0.7,
            f64::from(state.current_ma > 300),
            &SWITCH,
        );
        t -= adjust(&mut h.warm_start, h.warm_target, 0.0, &WARM);

        self.window[self.next] = (f64::from(t) + 0.1) as f32;
        self.next = (self.next + 1) % self.window.len();
        self.count = (self.count + 1).min(self.window.len());
    }

    /// The OEM warm-start loop advances the thermal parts and their mean
    /// once per elapsed second, using the first new sample and device state.
    /// These iterations are internal to the filter, never sensor observations.
    pub(crate) fn prime(&mut self, seconds: u64, sample: Sample, state: DeviceState) {
        let raw = sample.temperature();
        for _ in 0..seconds {
            self.push_temperature(raw, state);
        }
    }

    /// Advance once per valid two-second sample, before user offsets.
    pub fn update(&mut self, sample: Sample, state: DeviceState) -> Reading {
        let raw = sample.temperature();
        let humidity = tenth(sample.milli_percent as f32 / 1000.0).clamp(0.0, 100.0);
        self.push_temperature(raw, state);
        let filtered = self.window[..self.count].iter().sum::<f32>() / self.count as f32;
        // Humidity depends on the unrounded filtered temperature.
        let exponent = 4283.78 * f64::from(raw - filtered)
            / (f64::from(filtered) + 243.12)
            / (f64::from(raw) + 243.12);
        let relative = (f64::from(humidity) * exponent.exp()) as f32;
        Reading {
            filtered_celsius: filtered,
            celsius: tenth(filtered.clamp(-20.0, 50.0)),
            relative_percent: tenth(relative.clamp(0.0, 100.0)),
        }
    }
}
