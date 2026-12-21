//! Sensirion SCD30 as exported by the factory co2_scd30 driver on 4.1.8_0287.
//! Text formats only. The collector's CO₂ adapter owns the attribute files, so
//! replay and tests never need a driver.
use super::Co2Reading;
use std::io;

/// The factory fresh-air reference in ppm.
pub const REFERENCE: u16 = 405;

/// `scd30_ready_status`: whether a new frame can be latched.
pub fn decode_ready(text: &str) -> io::Result<bool> {
    match text.trim() {
        "1" => Ok(true),
        "0" => Ok(false),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// `scd30_read_recalibration`, in the format "recalibration = %d".
pub fn decode_reference(text: &str) -> io::Result<u16> {
    text.trim()
        .split_once('=')
        .filter(|(key, _)| key.trim() == "recalibration")
        .map(|(_, value)| value.trim())
        .filter(|value| value.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|value| value.parse::<u16>().ok())
        .filter(|v| (400..=2000).contains(v))
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// `scd30_co2`: four big-endian IEEE-754 bytes as hexadecimal.
/// Never let zero, malformed data or NaN become a plausible clamped value.
pub fn decode(text: &str) -> io::Result<Co2Reading> {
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
mod tests {
    use super::*;

    #[test]
    fn driver_hex_decodes_a_finite_big_endian_sample() {
        for s in [
            "0x441d0000\n",
            "441D0000",
            "0x441d 0x0000",
            "0x440x1d0x000x00",
            "0x44 0x1d 0x00 0x00",
        ] {
            assert_eq!(decode(s).unwrap().raw_ppm, 628);
        }
        for raw in [
            "",
            "0",
            "0x00000000",
            "441d",
            "0x441d000000",
            "628.0",
            "0xGG1d0000",
            "7fc00000",
            "7f800000",
            "ff800000",
            "c41d0000",
            "00001d44",
        ] {
            assert!(decode(raw).is_err(), "{raw}");
        }
        let raw = |ppm: f32| decode(&format!("{:08x}", ppm.to_bits()));
        assert_eq!(raw(547.8).unwrap().ppm, 548.);
        assert_eq!(raw(377.).unwrap().raw_ppm, 377);
        assert_eq!(raw(377.).unwrap().ppm, 400.);
        assert_eq!(raw(12000.).unwrap().ppm, 9999.);
        assert!(raw(40001.).is_err());
    }

    #[test]
    fn status_and_reference_accept_only_the_driver_format() {
        assert!(decode_ready("1\n").unwrap());
        assert!(!decode_ready("0").unwrap());
        for text in ["", "2", "ready", "1 0"] {
            assert!(decode_ready(text).is_err(), "{text:?}");
        }
        assert_eq!(decode_reference("recalibration = 405\n").unwrap(), 405);
        assert_eq!(decode_reference("recalibration=2000").unwrap(), 2000);
        for text in [
            "",
            "405",
            "other = 405",
            "recalibration =",
            "recalibration = +405",
            "recalibration = 399",
            "recalibration = 2001",
            "recalibration = 70000",
        ] {
            assert!(decode_reference(text).is_err(), "{text:?}");
        }
    }
}
