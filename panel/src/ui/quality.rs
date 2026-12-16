//! Display bands from CGS1 4.1.8_0287, AirEvalution::initHash.
//! The first matching upper bound wins, including exact boundaries.
use crate::locale::Key;
use egui::Color32;
pub const INACTIVE: Color32 = Color32::from_rgb(102, 105, 121);
const GREEN: u32 = 0x00e400;
const YELLOW: u32 = 0xffd600;
const RED: u32 = 0xff0000;
const CYAN: u32 = 0x00e5ff;
const MINT: u32 = 0x02ffae;
const SPRING_GREEN: u32 = 0x00ff69;
const OLIVE: u32 = 0xa3b202;
const ORANGE: u32 = 0xff7e00;
const MAROON: u32 = 0x7e0023;
const PURPLE: u32 = 0xcc0065;
const END: f64 = f64::INFINITY;
type Band = (f64, u32, Key);

pub fn bands(key: &str, china: bool) -> &'static [Band] {
    match key {
        "poa" => &[
            (80., YELLOW, Key::Uncomfortable),
            (END, GREEN, Key::Comfortable),
        ],
        "pmv" => &[
            (-2.5, CYAN, Key::PmvCold),
            (-1.5, MINT, Key::PmvCool),
            (-0.5, SPRING_GREEN, Key::PmvSlightlyCool),
            (0.5, GREEN, Key::PmvNeutral),
            (1.5, OLIVE, Key::PmvSlightlyWarm),
            (2.5, ORANGE, Key::PmvWarm),
            (END, RED, Key::PmvHot),
        ],
        "co2" => &[
            (1000., GREEN, Key::Normal),
            (2000., YELLOW, Key::SlightlyHigh),
            (3000., RED, Key::High),
            (END, MAROON, Key::VeryHigh),
        ],
        "tvoc" => &[
            (65., GREEN, Key::Excellent),
            (220., GREEN, Key::Good),
            (660., YELLOW, Key::SlightlyHigh),
            (2000., RED, Key::High),
            (END, MAROON, Key::VeryHigh),
        ],
        "temperature" => &[
            (20., CYAN, Key::Cold),
            (23., CYAN, Key::SlightlyCool),
            (26.5, GREEN, Key::Comfortable),
            (28., YELLOW, Key::SlightlyHot),
            (END, ORANGE, Key::Hot),
        ],
        "humidity" => &[
            (20., ORANGE, Key::VeryDry),
            (40., YELLOW, Key::Dry),
            (60., GREEN, Key::Comfortable),
            (85., CYAN, Key::Humid),
            (END, CYAN, Key::VeryHumid),
        ],
        "pm25" if china => &[
            (35., GREEN, Key::Excellent),
            (75., YELLOW, Key::Good),
            (115., ORANGE, Key::LightPollution),
            (150., RED, Key::ModeratePollution),
            (250., PURPLE, Key::HeavyPollution),
            (END, MAROON, Key::SeverePollution),
        ],
        "pm25" => &[
            (9., GREEN, Key::Good),
            (35., YELLOW, Key::Moderate),
            (55., ORANGE, Key::SlightlyUnhealthy),
            (125., RED, Key::Unhealthy),
            (255., PURPLE, Key::VeryUnhealthy),
            (END, MAROON, Key::Hazardous),
        ],
        _ => &[],
    }
}
pub fn color(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}
pub fn grade(key: &str, n: f64, china: bool) -> (Color32, Key) {
    bands(key, china)
        .iter()
        .find(|b| n <= b.0)
        .map(|b| (color(b.1), b.2))
        .unwrap_or((INACTIVE, Key::NoData))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn poa_improves_above_eighty() {
        for china in [false, true] {
            assert_eq!(
                grade("poa", 80., china),
                (color(YELLOW), Key::Uncomfortable)
            );
            assert_eq!(grade("poa", 81., china), (color(GREEN), Key::Comfortable));
        }
    }

    #[test]
    fn pmv_uses_seven_thermal_sensations() {
        for (score, rgb, label) in [
            (-3., 0x00e5ff, Key::PmvCold),
            (-2., 0x02ffae, Key::PmvCool),
            (-1., 0x00ff69, Key::PmvSlightlyCool),
            (0., 0x00e400, Key::PmvNeutral),
            (1., 0xa3b202, Key::PmvSlightlyWarm),
            (2., 0xff7e00, Key::PmvWarm),
            (3., 0xff0000, Key::PmvHot),
        ] {
            for china in [false, true] {
                for value in [score - 0.499, score, score + 0.5] {
                    assert_eq!(grade("pmv", value, china), (color(rgb), label));
                }
            }
        }
    }

    #[test]
    fn boundaries_belong_to_lower_band() {
        for china in [false, true] {
            for k in crate::KEYS {
                for pair in bands(k, china).windows(2) {
                    let (limit, rgb, label) = pair[0];
                    assert_eq!(grade(k, limit, china), (color(rgb), label));
                    assert_eq!(grade(k, limit + 0.001, china).1, pair[1].2);
                }
            }
        }
        assert_eq!(grade("co2", 1055., false).0, Color32::from_rgb(255, 214, 0));
        assert_ne!(grade("pm25", 20., false).0, grade("pm25", 20., true).0);
        assert_eq!(grade("humidity", 31., false).1, Key::Dry);
    }
}
