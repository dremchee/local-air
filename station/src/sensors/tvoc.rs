//! CGS1 voc_sgpc10. The co2_eq field is unrelated to the S8 measurement.
use std::{fs, io, path::Path};

/// SGPC10 directory on the sensor I²C bus.
pub const DEVICE: &str = "3-0058";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub raw_ppb: f32,
    pub ppb: f32,
}

impl Reading {
    /// Display conversion for firmware unit 0x3004. History uses ppb.
    pub fn mg_m3(self) -> f32 {
        use air_sensors::tvoc::{MG_M3_MAX, MG_M3_MIN, PPB_MAX, PPB_PER_MG_M3};
        if self.ppb == PPB_MAX as f32 {
            MG_M3_MAX as f32
        } else {
            (self.ppb / PPB_PER_MG_M3 as f32).clamp(MG_M3_MIN as f32, MG_M3_MAX as f32)
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Correction {
    pub offset_ppb: i32,
    pub percent: i32,
}

impl Correction {
    /// Read one measurement relative to the i2c-3 directory.
    pub fn read(self, bus: &Path) -> io::Result<Reading> {
        self.decode(&fs::read_to_string(bus.join(DEVICE).join("iaq_measure"))?)
    }

    pub fn decode(self, text: &str) -> io::Result<Reading> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid iaq_measure");
        let mut raw = None;
        for line in text.lines() {
            let mut fields = line.split_whitespace();
            if fields.next() != Some("tvoc") {
                continue;
            }
            let value = fields
                .next()
                .and_then(|s| s.parse::<f32>().ok())
                .ok_or_else(invalid)?;
            if raw.is_some() || fields.next().is_some() || !(0.0..99999.0).contains(&value) {
                return Err(invalid());
            }
            raw = Some(value);
        }
        let raw_ppb = raw.ok_or_else(invalid)?;
        // TVOCAPI::updateValue switches branches at 218, not at their intersection.
        let scaled = raw_ppb * 0.8;
        let ppb = if scaled > 218.0 {
            ((f64::from(scaled) / 200.0).sqrt() * 200.0) as f32
        } else {
            scaled
        }
        .clamp(1.0, air_sensors::tvoc::PPB_MAX as f32);
        let adjusted = if self.percent == 0 {
            ppb + self.offset_ppb as f32
        } else {
            (self.percent as f32 / 100.0).mul_add(ppb, ppb)
        };
        Ok(Reading {
            raw_ppb,
            ppb: adjusted.clamp(0.0, air_sensors::tvoc::PPB_MAX as f32),
        })
    }
}
