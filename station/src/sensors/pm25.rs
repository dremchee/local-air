//! Passive CGS1 particle stream on ttyS2. All offsets are zero-based.
pub const FRAME_LEN: usize = 60;
pub const HEADER: [u8; 2] = [0x5a, 0xa5];

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Frame,
    Checksum,
    InvalidReading,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// Channel at offset 16 divided by 100, before the firmware correction.
    pub raw_ug_m3: f32,
    /// Firmware curve after applying the calibration factor, without the pseudorandom display term.
    pub corrected_ug_m3: f32,
}

pub fn decode(frame: &[u8]) -> Result<Reading, Error> {
    Calibration::default().decode(frame)
}

/// Firmware PM2.5 multiplier. Parsing never writes to the sensor or its settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration(f32);

impl Default for Calibration {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Calibration {
    /// Parse the contents of pm25_calibrate. Callers can report invalid
    /// settings before falling back to the factory default.
    pub fn parse(text: &str) -> Option<Self> {
        let k = text.trim().parse::<f64>().ok()? as f32;
        // PM25API at 0x1476c0 promotes the rounded float back to double.
        (f64::from(k) > 0.4 && k < 2.5).then_some(Self(k))
    }

    pub fn decode(self, frame: &[u8]) -> Result<Reading, Error> {
        if frame.len() != FRAME_LEN || !frame.starts_with(&HEADER) {
            return Err(Error::Frame);
        }
        // PM25API::dataHandle sums bytes 0 and 1 and byte 2 shifted by eight
        // of each 4-byte group. Byte 3 and bytes 56..57 are not covered.
        let checksum = frame[..56]
            .as_chunks::<4>()
            .0
            .iter()
            .fold(0u16, |sum, group| {
                sum.wrapping_add(u16::from(group[0]))
                    .wrapping_add(u16::from_le_bytes([group[1], group[2]]))
            });
        if checksum != u16::from_be_bytes([frame[58], frame[59]]) {
            return Err(Error::Checksum);
        }
        let raw = i32::from_le_bytes(frame[16..20].try_into().unwrap());
        if raw < 0 {
            return Err(Error::InvalidReading);
        }
        let x = raw as f32 * self.0 / 100.0;
        let value = if x <= 287.0 {
            (x * x).mul_add(-0.0007, 1.423 * x)
        } else {
            x + 63.0
        };
        Ok(Reading {
            raw_ug_m3: raw as f32 / 100.0,
            corrected_ug_m3: value.min(999.0),
        })
    }
}
