//! How the panel presents each measurement: its name, and the color and
//! label of each quality grade. The registry in `air-sensors` holds what a
//! sensor is, including the grade limits; this module only dresses it.
//! Colors and labels follow CGS1 4.1.8_0287, AirEvalution::initHash.
use crate::locale::{Key, Locale};
use air_sensors::{Index, Metric, Sensor, Standard};

/// One quality grade: its inclusive upper limit in the stored unit, the
/// color as 0xRRGGBB and its label. The last grade has no upper limit.
pub type Grade = (f64, u32, Key);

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

/// The name of a sensor on cards, menus and history titles.
pub const fn name(sensor: Sensor) -> Key {
    match sensor {
        Sensor::Pm25 => Key::Pm25,
        Sensor::Tvoc => Key::Tvoc,
        // The subscript of the formula is drawn apart from the name.
        Sensor::Co2 => Key::Co,
        Sensor::Humidity => Key::Humidity,
        Sensor::Temperature => Key::Temperature,
    }
}

/// The name as one line of text, with the formula's subscript in Unicode
/// digits, for the web panel where it is not drawn apart.
pub fn text_name(sensor: Sensor, locale: Locale) -> String {
    let mut text = locale.text(name(sensor)).to_owned();
    if let Some((_, subscript)) = sensor.formula() {
        let digits = ['₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉'];
        text.extend(
            subscript
                .chars()
                .filter_map(|c| c.to_digit(10).map(|d| digits[d as usize])),
        );
    }
    text
}

/// The unit the collector stores, as the web panel shows it.
pub fn stored_unit(sensor: Sensor, locale: Locale) -> &'static str {
    match sensor {
        Sensor::Pm25 => locale.text(Key::Micrograms),
        _ => sensor.unit(),
    }
}

/// The unit of a fixed correction. A humidity correction is in percentage
/// points, so it cannot be mistaken for a relative one.
pub fn offset_unit(sensor: Sensor, locale: Locale) -> &'static str {
    match sensor {
        Sensor::Humidity => locale.text(Key::PercentagePoints),
        _ => stored_unit(sensor, locale),
    }
}

/// The grades of a metric, from the registry's limits.
pub fn grades(metric: Metric, standard: Standard) -> &'static [Grade] {
    match metric {
        Metric::Sensor(sensor) => sensor_grades(sensor, standard),
        Metric::Index(Index::Poa) => &POA,
        Metric::Index(Index::Pmv) => &PMV,
    }
}

const fn sensor_grades(sensor: Sensor, standard: Standard) -> &'static [Grade] {
    match (sensor, standard) {
        (Sensor::Co2, _) => &CO2,
        (Sensor::Tvoc, _) => &TVOC,
        (Sensor::Temperature, _) => &TEMPERATURE,
        (Sensor::Humidity, _) => &HUMIDITY,
        (Sensor::Pm25, Standard::China) => &PM25_CN,
        (Sensor::Pm25, Standard::Us) => &PM25,
    }
}

const POA: [Grade; 2] = [
    (Index::Poa.bands()[0], YELLOW, Key::Uncomfortable),
    (END, GREEN, Key::Comfortable),
];
const PMV: [Grade; 7] = {
    let l = Index::Pmv.bands();
    [
        (l[0], CYAN, Key::PmvCold),
        (l[1], MINT, Key::PmvCool),
        (l[2], SPRING_GREEN, Key::PmvSlightlyCool),
        (l[3], GREEN, Key::PmvNeutral),
        (l[4], OLIVE, Key::PmvSlightlyWarm),
        (l[5], ORANGE, Key::PmvWarm),
        (END, RED, Key::PmvHot),
    ]
};
const CO2: [Grade; 4] = {
    let l = Sensor::Co2.bands(Standard::Us);
    [
        (l[0], GREEN, Key::Normal),
        (l[1], YELLOW, Key::SlightlyHigh),
        (l[2], RED, Key::High),
        (END, MAROON, Key::VeryHigh),
    ]
};
const TVOC: [Grade; 5] = {
    let l = Sensor::Tvoc.bands(Standard::Us);
    [
        (l[0], GREEN, Key::Excellent),
        (l[1], GREEN, Key::Good),
        (l[2], YELLOW, Key::SlightlyHigh),
        (l[3], RED, Key::High),
        (END, MAROON, Key::VeryHigh),
    ]
};
const TEMPERATURE: [Grade; 5] = {
    let l = Sensor::Temperature.bands(Standard::Us);
    [
        (l[0], CYAN, Key::Cold),
        (l[1], CYAN, Key::SlightlyCool),
        (l[2], GREEN, Key::Comfortable),
        (l[3], YELLOW, Key::SlightlyHot),
        (END, ORANGE, Key::Hot),
    ]
};
const HUMIDITY: [Grade; 5] = {
    let l = Sensor::Humidity.bands(Standard::Us);
    [
        (l[0], ORANGE, Key::VeryDry),
        (l[1], YELLOW, Key::Dry),
        (l[2], GREEN, Key::Comfortable),
        (l[3], CYAN, Key::Humid),
        (END, CYAN, Key::VeryHumid),
    ]
};
const PM25_CN: [Grade; 6] = {
    let l = Sensor::Pm25.bands(Standard::China);
    [
        (l[0], GREEN, Key::Excellent),
        (l[1], YELLOW, Key::Good),
        (l[2], ORANGE, Key::LightPollution),
        (l[3], RED, Key::ModeratePollution),
        (l[4], PURPLE, Key::HeavyPollution),
        (END, MAROON, Key::SeverePollution),
    ]
};
const PM25: [Grade; 6] = {
    let l = Sensor::Pm25.bands(Standard::Us);
    [
        (l[0], GREEN, Key::Good),
        (l[1], YELLOW, Key::Moderate),
        (l[2], ORANGE, Key::SlightlyUnhealthy),
        (l[3], RED, Key::Unhealthy),
        (l[4], PURPLE, Key::VeryUnhealthy),
        (END, MAROON, Key::Hazardous),
    ]
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_grade_but_the_last_ends_at_a_registry_limit() {
        let metrics = Sensor::ALL
            .map(Metric::Sensor)
            .into_iter()
            .chain(Index::ALL.map(Metric::Index));
        for metric in metrics {
            for standard in [Standard::Us, Standard::China] {
                let grades = grades(metric, standard);
                let limits = match metric {
                    Metric::Sensor(s) => s.bands(standard),
                    Metric::Index(i) => i.bands(),
                };
                let (last, rest) = grades.split_last().unwrap();
                assert_eq!(last.0, END);
                assert_eq!(rest.iter().map(|g| g.0).collect::<Vec<_>>(), limits);
            }
        }
    }

    #[test]
    fn web_names_and_units_match_the_old_web_panel() {
        let en = Locale::En;
        assert_eq!(
            crate::SENSORS.map(|s| text_name(s, en)),
            ["PM2.5", "tVOC", "CO₂", "Humidity", "Temperature"]
        );
        let units = crate::SENSORS.map(|s| offset_unit(s, en));
        assert_eq!(
            units[1..],
            ["ppb", "ppm", en.text(Key::PercentagePoints), "°C"]
        );
        assert_eq!(units[0], en.text(Key::Micrograms));
        assert_eq!(stored_unit(Sensor::Humidity, en), "%");
    }

    #[test]
    fn names_follow_the_cards() {
        assert_eq!(
            crate::SENSORS.map(name),
            [
                Key::Pm25,
                Key::Tvoc,
                Key::Co,
                Key::Humidity,
                Key::Temperature
            ]
        );
    }
}
