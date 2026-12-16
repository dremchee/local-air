//! Senseair S8, Modbus TDE2067, appendix A. IR1 through IR4.
//! Transport is deliberately separate so replay never opens the serial port.

pub const READ_STATUS_AND_CO2: [u8; 8] = [0xfe, 4, 0, 0, 0, 4, 0xe5, 0xc6];

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Frame,
    Checksum,
    SensorStatus(u16),
    Exception(u8),
    InvalidReading(i16),
}

pub(crate) fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xffff;
    for &byte in data {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xa001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// Decode a complete response to READ_STATUS_AND_CO2, including Modbus exceptions.
pub fn decode(frame: &[u8]) -> Result<u16, Error> {
    if frame.len() == 5 && frame[..2] == [0xfe, 0x84] {
        return Err(if crc16(frame) == 0 {
            Error::Exception(frame[2])
        } else {
            Error::Checksum
        });
    }
    if frame.len() != 13 || frame[..3] != [0xfe, 4, 8] {
        return Err(Error::Frame);
    }
    if crc16(&frame[..11]).to_le_bytes() != frame[11..] {
        return Err(Error::Checksum);
    }
    let status = u16::from_be_bytes([frame[3], frame[4]]);
    if status != 0 {
        return Err(Error::SensorStatus(status));
    }
    Ok(u16::from_be_bytes([frame[9], frame[10]]))
}

/// Corrections for CGS1 firmware 4.1.8_0287. A nonzero percentage takes
/// precedence over the fixed offset. These are display corrections only.
#[derive(Clone, Copy, Debug, Default)]
pub struct Correction {
    pub offset_ppm: i32,
    pub percent: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub raw_ppm: u16,
    pub ppm: f32,
}

impl Correction {
    pub fn reading(self, frame: &[u8]) -> Result<Reading, Error> {
        let raw_ppm = decode(frame)?;
        // Do not turn a failed measurement into a plausible 400 ppm sample.
        if (raw_ppm as i16) <= 0 {
            return Err(Error::InvalidReading(raw_ppm as i16));
        }
        let raw = f32::from(raw_ppm);
        let value = if self.percent == 0 {
            raw + self.offset_ppm as f32
        } else {
            (self.percent as f32 / 100.0).mul_add(raw, raw)
        };
        Ok(Reading {
            raw_ppm,
            ppm: value.clamp(400.0, 9999.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: [u8; 13] = [0xfe, 4, 8, 0, 0, 0, 0, 0, 0, 1, 0x90, 0x16, 0xe6];

    #[test]
    fn published_vectors() {
        assert_eq!(crc16(&READ_STATUS_AND_CO2), 0);
        assert_eq!(decode(&SAMPLE), Ok(400));
    }

    #[test]
    fn bad_or_incomplete_response() {
        for end in 0..SAMPLE.len() {
            assert_eq!(decode(&SAMPLE[..end]), Err(Error::Frame));
        }
        let mut frame = SAMPLE;
        frame[10] ^= 1;
        assert_eq!(decode(&frame), Err(Error::Checksum));
        frame[1] = 3;
        assert_eq!(decode(&frame), Err(Error::Frame));
    }

    #[test]
    fn valid_crc_with_fault() {
        let mut frame = SAMPLE;
        frame[4] = 1;
        let crc = crc16(&frame[..11]);
        frame[11..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(decode(&frame), Err(Error::SensorStatus(1)));
    }

    #[test]
    fn corrections_match_firmware_limits_and_priority() {
        let ppm = |offset_ppm, percent| {
            Correction {
                offset_ppm,
                percent,
            }
            .reading(&SAMPLE)
            .unwrap()
            .ppm
        };
        assert_eq!(ppm(15, 0), 415.0);
        assert_eq!(ppm(15, 10), 440.0);
        assert_eq!(ppm(-1, 0), 400.0);
        assert_eq!(ppm(0, -10), 400.0);
        assert_eq!(ppm(10000, 0), 9999.0);
    }

    #[test]
    fn invalid_samples_are_not_substituted() {
        for raw in [0_i16, -1, i16::MIN] {
            let mut frame = SAMPLE;
            frame[9..11].copy_from_slice(&raw.to_be_bytes());
            let crc = crc16(&frame[..11]);
            frame[11..].copy_from_slice(&crc.to_le_bytes());
            assert_eq!(
                Correction::default().reading(&frame),
                Err(Error::InvalidReading(raw))
            );
        }
    }

    #[test]
    fn exception_requires_valid_crc() {
        let mut frame = [0xfe, 0x84, 2, 0, 0];
        let crc = crc16(&frame[..3]);
        frame[3..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(decode(&frame), Err(Error::Exception(2)));
        frame[2] ^= 1;
        assert_eq!(decode(&frame), Err(Error::Checksum));
    }
}
