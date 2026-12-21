//! Display bands from CGS1 4.1.8_0287, AirEvalution::initHash.
//! The first matching upper bound wins, including exact boundaries.
use crate::locale::Key;
use air_offsets::bands as limits;
use egui::Color32;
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
            (limits::POA[0], YELLOW, Key::Uncomfortable),
            (END, GREEN, Key::Comfortable),
        ],
        "pmv" => &[
            (limits::PMV[0], CYAN, Key::PmvCold),
            (limits::PMV[1], MINT, Key::PmvCool),
            (limits::PMV[2], SPRING_GREEN, Key::PmvSlightlyCool),
            (limits::PMV[3], GREEN, Key::PmvNeutral),
            (limits::PMV[4], OLIVE, Key::PmvSlightlyWarm),
            (limits::PMV[5], ORANGE, Key::PmvWarm),
            (END, RED, Key::PmvHot),
        ],
        "co2" => &[
            (limits::CO2[0], GREEN, Key::Normal),
            (limits::CO2[1], YELLOW, Key::SlightlyHigh),
            (limits::CO2[2], RED, Key::High),
            (END, MAROON, Key::VeryHigh),
        ],
        "tvoc" => &[
            (limits::TVOC[0], GREEN, Key::Excellent),
            (limits::TVOC[1], GREEN, Key::Good),
            (limits::TVOC[2], YELLOW, Key::SlightlyHigh),
            (limits::TVOC[3], RED, Key::High),
            (END, MAROON, Key::VeryHigh),
        ],
        "temperature" => &[
            (limits::TEMPERATURE[0], CYAN, Key::Cold),
            (limits::TEMPERATURE[1], CYAN, Key::SlightlyCool),
            (limits::TEMPERATURE[2], GREEN, Key::Comfortable),
            (limits::TEMPERATURE[3], YELLOW, Key::SlightlyHot),
            (END, ORANGE, Key::Hot),
        ],
        "humidity" => &[
            (limits::HUMIDITY[0], ORANGE, Key::VeryDry),
            (limits::HUMIDITY[1], YELLOW, Key::Dry),
            (limits::HUMIDITY[2], GREEN, Key::Comfortable),
            (limits::HUMIDITY[3], CYAN, Key::Humid),
            (END, CYAN, Key::VeryHumid),
        ],
        "pm25" if china => &[
            (limits::PM25_CN[0], GREEN, Key::Excellent),
            (limits::PM25_CN[1], YELLOW, Key::Good),
            (limits::PM25_CN[2], ORANGE, Key::LightPollution),
            (limits::PM25_CN[3], RED, Key::ModeratePollution),
            (limits::PM25_CN[4], PURPLE, Key::HeavyPollution),
            (END, MAROON, Key::SeverePollution),
        ],
        "pm25" => &[
            (limits::PM25[0], GREEN, Key::Good),
            (limits::PM25[1], YELLOW, Key::Moderate),
            (limits::PM25[2], ORANGE, Key::SlightlyUnhealthy),
            (limits::PM25[3], RED, Key::Unhealthy),
            (limits::PM25[4], PURPLE, Key::VeryUnhealthy),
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
        .unwrap_or((air_ui::color::READING_INACTIVE, Key::NoData))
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
