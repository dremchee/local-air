//! Senseair S8, Modbus TDE2067, appendix A. IR1 through IR4, and the
//! holding registers HR1, HR2 and HR32 for calibration and ABC.
//! Transport is deliberately separate so replay never opens the serial port.

pub const READ_STATUS_AND_CO2: [u8; 8] = [0xfe, 4, 0, 0, 0, 4, 0xe5, 0xc6];

/// HR1, acknowledgement flags. The sensor sets a bit when a command completes.
pub const ACK: u16 = 0x0000;
/// HR2, special command register.
pub const COMMAND: u16 = 0x0001;
/// HR32, ABC period in hours. Zero disables automatic baseline correction.
pub const ABC_PERIOD: u16 = 0x001f;
/// Command 0x7C with parameter 6: background calibration to 400 ppm.
pub const BACKGROUND_CALIBRATION: u16 = 0x7c06;
/// HR1 bit 5 (CI6), set after a background calibration.
pub const BACKGROUND_DONE: u16 = 0x0020;
/// Factory ABC period of the S8 residential sensor, eight days.
pub const ABC_HOURS: u16 = 180;

fn framed<const N: usize>(head: [u8; 6]) -> [u8; N] {
    let mut frame = [0; N];
    frame[..6].copy_from_slice(&head);
    let crc = crc16(&head).to_le_bytes();
    frame[6..8].copy_from_slice(&crc);
    frame
}

/// Function 6, write single holding register. The reply echoes the request.
pub fn write_register(register: u16, value: u16) -> [u8; 8] {
    let [rh, rl] = register.to_be_bytes();
    let [vh, vl] = value.to_be_bytes();
    framed([0xfe, 6, rh, rl, vh, vl])
}

/// Function 3, read one holding register.
pub fn read_register(register: u16) -> [u8; 8] {
    let [rh, rl] = register.to_be_bytes();
    framed([0xfe, 3, rh, rl, 0, 1])
}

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

fn exception(frame: &[u8], function: u8) -> Option<Error> {
    (frame.len() == 5 && frame[..2] == [0xfe, function | 0x80]).then(|| {
        if crc16(frame) == 0 {
            Error::Exception(frame[2])
        } else {
            Error::Checksum
        }
    })
}

/// Check the reply to [`write_register`]: an exact echo of the request.
pub fn decode_write(request: &[u8; 8], frame: &[u8]) -> Result<(), Error> {
    if let Some(e) = exception(frame, 6) {
        return Err(e);
    }
    if frame.len() != 8 || frame[..2] != [0xfe, 6] {
        return Err(Error::Frame);
    }
    if crc16(frame) != 0 {
        return Err(Error::Checksum);
    }
    if frame != request {
        return Err(Error::Frame);
    }
    Ok(())
}

/// Decode the reply to [`read_register`].
pub fn decode_register(frame: &[u8]) -> Result<u16, Error> {
    if let Some(e) = exception(frame, 3) {
        return Err(e);
    }
    if frame.len() != 7 || frame[..3] != [0xfe, 3, 2] {
        return Err(Error::Frame);
    }
    if crc16(frame) != 0 {
        return Err(Error::Checksum);
    }
    Ok(u16::from_be_bytes([frame[3], frame[4]]))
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

    /// Frames from the Senseair S8 Modbus documentation (TDE2067 and the
    /// background calibration note), also sent by the stock CO2S8::restore.
    #[test]
    fn published_write_and_holding_frames() {
        let clear = [0xfe, 6, 0, 0, 0, 0, 0x9d, 0xc5];
        let calibrate = [0xfe, 6, 0, 1, 0x7c, 6, 0x6c, 0xc7];
        let read_ack = [0xfe, 3, 0, 0, 0, 1, 0x90, 5];
        assert_eq!(write_register(ACK, 0), clear);
        assert_eq!(write_register(COMMAND, BACKGROUND_CALIBRATION), calibrate);
        assert_eq!(read_register(ACK), read_ack);
        assert_eq!(
            read_register(ABC_PERIOD),
            [0xfe, 3, 0, 0x1f, 0, 1, 0xa1, 0xc3]
        );
        assert_eq!(
            write_register(ABC_PERIOD, 0),
            [0xfe, 6, 0, 0x1f, 0, 0, 0xac, 3]
        );
        assert_eq!(
            write_register(ABC_PERIOD, ABC_HOURS),
            [0xfe, 6, 0, 0x1f, 0, 0xb4, 0xac, 0x74]
        );
        let done = [0xfe, 3, 2, 0, 0x20, 0xad, 0x88];
        assert_eq!(decode_register(&done), Ok(BACKGROUND_DONE));
        assert_eq!(decode_register(&[0xfe, 3, 2, 0, 0xb4, 0xac, 0x27]), Ok(180));
        assert_eq!(decode_write(&calibrate, &calibrate), Ok(()));
    }

    #[test]
    fn write_reply_must_echo_the_request() {
        let request = write_register(ABC_PERIOD, 0);
        let other = write_register(ABC_PERIOD, ABC_HOURS);
        assert_eq!(decode_write(&request, &other), Err(Error::Frame));
        let mut damaged = request;
        damaged[5] ^= 1;
        assert_eq!(decode_write(&request, &damaged), Err(Error::Checksum));
        assert_eq!(decode_write(&request, &request[..7]), Err(Error::Frame));
        let mut refused = [0xfe, 0x86, 2, 0, 0];
        let crc = crc16(&refused[..3]).to_le_bytes();
        refused[3..].copy_from_slice(&crc);
        assert_eq!(decode_write(&request, &refused), Err(Error::Exception(2)));
        assert_eq!(decode_register(&refused), Err(Error::Frame));
        refused[1] = 0x83;
        let crc = crc16(&refused[..3]).to_le_bytes();
        refused[3..].copy_from_slice(&crc);
        assert_eq!(decode_register(&refused), Err(Error::Exception(2)));
        let mut done = [0xfe, 3, 2, 0, 0x20, 0xad, 0x88];
        done[4] = 0;
        assert_eq!(decode_register(&done), Err(Error::Checksum));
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
