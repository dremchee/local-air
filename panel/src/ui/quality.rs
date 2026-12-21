//! Quality grades by key, for screens and packages that name a metric by its
//! key. The first matching upper limit wins, including exact boundaries.
use crate::locale::Key;
use crate::sensor::{self, Grade};
use air_sensors::{Metric, Standard};
use egui::Color32;
#[cfg(test)]
const GREEN: u32 = 0x00e400;
#[cfg(test)]
const YELLOW: u32 = 0xffd600;

pub fn bands(key: &str, china: bool) -> &'static [Grade] {
    let standard = if china { Standard::China } else { Standard::Us };
    Metric::from_key(key).map_or(&[], |metric| sensor::grades(metric, standard))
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
