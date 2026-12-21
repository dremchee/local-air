//! BH1721 to LCD backlight, CGS1 firmware 4.1.8_0287.
//! Only active levels are handled here. The sleep level is a separate state.

const MIN: u16 = 20;
const MAX: u16 = 1000;

/// ScreenAPI::getBrightness(int), 0x1e4334. Keep the four original f32
/// segments, one fused operation and truncation to the driver's integer scale.
pub fn target(lux: u32) -> u16 {
    let (slope, offset) = match lux {
        0..=3 => return MIN,
        4..=20 => (4.9375, 1.25),
        21..=100 => (f32::from_bits(0x3ff1_6af0), f32::from_bits(0x4275_91d2)),
        101..=300 => (f32::from_bits(0x4031_8713), f32::from_bits(0xc1e9_4950)),
        301..=500 => (f32::from_bits(0x3f7c_28f6), 507.5),
        _ => return MAX,
    };
    (lux as f32).mul_add(slope, offset) as u16
}

/// One 30 ms adjustment after the once-per-second deadband check.
/// ScreenAPI::adjustBrightness, 0x1e4cac, snaps the last two units after moving.
pub fn step(current: u16, target: u16) -> u16 {
    let current = current.clamp(MIN, MAX);
    let target = target.clamp(MIN, MAX);
    if current.abs_diff(target) <= 5 {
        target
    } else if current < target {
        current + 3
    } else {
        current - 3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_curve_matches_firmware_boundaries_and_truncation() {
        for (lux, expected) in [
            (0, 20),
            (3, 20),
            (4, 21),
            (5, 25),
            (20, 100),
            (21, 101),
            (22, 102),
            (100, 250),
            (101, 251),
            (200, 525),
            (300, 803),
            (301, 803),
            (400, 901),
            (499, 999),
            (500, 1000),
            (501, 1000),
            (u32::MAX, 1000),
        ] {
            assert_eq!(target(lux), expected, "lux={lux}");
        }
        assert!((0..=500).all(|lux| target(lux) <= target(lux + 1)));
    }

    #[test]
    fn ramp_moves_three_units_until_the_last_step() {
        for (from, to, next) in [
            (20, 26, 23),
            (20, 25, 25),
            (20, 20, 20),
            (1000, 994, 997),
            (1000, 995, 995),
            (1000, 999, 999),
            (0, 0, 20),
            (u16::MAX, u16::MAX, 1000),
        ] {
            assert_eq!(step(from, to), next);
        }
        for (mut value, end) in [(MIN, MAX), (MAX, MIN)] {
            while value != end {
                let next = step(value, end);
                assert!(next.abs_diff(end) < value.abs_diff(end));
                assert!((MIN..=MAX).contains(&next));
                value = next;
            }
        }
    }
}
