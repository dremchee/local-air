//! Display settings. Keep sensor readings, history and quality thresholds in native units.
use crate::input::geometry::Point;
use crate::locale::{Key, Locale};
use crate::settings;
use crate::Sensor;
use crate::{app::App, nav::Page};
use air_ui::text::Measure;
use air_ui::widget::list::{Item, Line, List, Node, Tone};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Main,
    Standard,
    HistoryStandard,
    Temperature,
    Tvoc,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VocUnit {
    MgM3,
    #[default]
    Ppb,
    Ppm,
}

impl VocUnit {
    pub(crate) const OPTIONS: [Self; 3] = [Self::MgM3, Self::Ppb, Self::Ppm];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::MgM3 => "mg/m³",
            Self::Ppb => "ppb",
            Self::Ppm => "ppm",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Units {
    pub china: bool,
    pub fahrenheit: bool,
    pub tvoc: VocUnit,
}

impl Units {
    pub fn from_vendor(ini: &str) -> Self {
        let mut units = Self::default();
        let mut application = true;
        for line in ini.lines().map(str::trim) {
            if line.starts_with('[') {
                application = line == "[application]";
                continue;
            }
            if !application {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match (key.trim(), value.trim()) {
                ("standard", "16384") => units.china = true,
                ("standard", "16385") => units.china = false,
                ("temperature_unit", "12289") => units.fahrenheit = false,
                ("temperature_unit", "12290") => units.fahrenheit = true,
                ("tvoc_unit", "12292") => units.tvoc = VocUnit::MgM3,
                ("tvoc_unit", "12293") => units.tvoc = VocUnit::Ppb,
                ("tvoc_unit", "12294") => units.tvoc = VocUnit::Ppm,
                _ => {}
            }
        }
        units
    }

    pub fn valid(self) -> bool {
        // Both flags are booleans. Only offer tVOC units supported in the selector.
        VocUnit::OPTIONS.contains(&self.tvoc)
    }

    pub fn localized_label(self, sensor: Sensor, locale: crate::locale::Locale) -> &'static str {
        if sensor == Sensor::Pm25 {
            locale.text(crate::locale::Key::Micrograms)
        } else {
            self.label(sensor)
        }
    }
    pub fn label(self, sensor: Sensor) -> &'static str {
        match sensor {
            Sensor::Pm25 => crate::locale::Locale::Ru.text(crate::locale::Key::Micrograms),
            Sensor::Tvoc => self.tvoc.label(),
            Sensor::Temperature if self.fahrenheit => "°F",
            Sensor::Co2 | Sensor::Humidity | Sensor::Temperature => sensor.unit(),
        }
    }

    pub fn convert(self, sensor: Sensor, raw: f64) -> f64 {
        use air_sensors::tvoc::{MG_M3_MAX, MG_M3_MIN, PPB_MAX, PPB_PER_MG_M3};
        if !raw.is_finite() || raw.abs() >= 99999. {
            return raw;
        }
        match sensor {
            // CGS1 AirHandler uses a special upper endpoint (also see air_service::tvoc).
            Sensor::Tvoc => match self.tvoc {
                VocUnit::MgM3 if raw == PPB_MAX => MG_M3_MAX,
                VocUnit::MgM3 => (raw / PPB_PER_MG_M3).clamp(MG_M3_MIN, MG_M3_MAX),
                VocUnit::Ppm => raw / 1000.,
                VocUnit::Ppb => raw,
            },
            Sensor::Temperature if self.fahrenheit => raw.mul_add(1.8, 32.),
            _ => raw,
        }
    }

    pub fn format(self, sensor: Sensor, raw: f64) -> String {
        if !raw.is_finite() || raw.abs() >= 99999. {
            return "--".into();
        }
        // AirData and AirHandler both narrow the input and the converted
        // result to f32. Leave the native measurement intact for grading.
        let raw = raw as f32;
        let (value, places) = match sensor {
            Sensor::Tvoc if self.tvoc == VocUnit::Ppm => (raw / 1000., 3),
            Sensor::Tvoc if self.tvoc == VocUnit::MgM3 => {
                (self.convert(sensor, raw.into()) as f32, 3)
            }
            Sensor::Humidity | Sensor::Temperature => (self.convert(sensor, raw.into()) as f32, 1),
            _ => (raw, 0),
        };
        crate::app::measurements::sensor_text(value, places)
    }

    pub fn limit(self, sensor: Sensor, raw: f64) -> String {
        let mut limit = self.format(sensor, raw);
        if limit.ends_with(".0") {
            limit.truncate(limit.len() - 2);
        }
        limit
    }
}

impl App {
    pub(crate) fn units_back(&mut self, view: View) {
        self.navigation.go_back(match view {
            View::Main | View::Standard => Page::Menu,
            View::HistoryStandard => Page::Legend,
            View::Temperature | View::Tvoc => Page::Units(View::Main),
        });
    }

    pub(crate) fn units_input(&mut self, view: View, start: Point, end: Point) -> bool {
        let prefs = &self.screen.prefs;
        let Some(action) = list(view, &prefs.units, prefs.locale, &self.text)
            .tap(start, end)
            .copied()
        else {
            return false;
        };
        let units = &mut self.screen.prefs.units;
        match action {
            Action::Open(view) => self.navigation.page = Page::Units(view),
            Action::China(china) => units.china = china,
            Action::Fahrenheit(fahrenheit) => units.fahrenheit = fahrenheit,
            Action::Tvoc(unit) => units.tvoc = unit,
        }
        true
    }
}

/// What a tap on a line of the units pages does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open(View),
    China(bool),
    Fahrenheit(bool),
    Tvoc(VocUnit),
}

/// The lines of a units page.
pub fn list(view: View, units: &Units, locale: Locale, text: &Measure) -> List<'static, Action> {
    let link = |name, value: &str, action| {
        Item::new(
            Line::Link {
                name,
                value: value.into(),
            },
            action,
        )
    };
    let choice = |name: &str, chosen, action| {
        Item::new(
            Line::Choice {
                name: name.into(),
                detail: "",
                chosen,
            },
            action,
        )
    };
    let items = match view {
        View::Main => vec![
            link(
                locale.text(Key::Temperature),
                units.label(Sensor::Temperature),
                Action::Open(View::Temperature),
            ),
            link("tVOC", units.label(Sensor::Tvoc), Action::Open(View::Tvoc)),
        ],
        View::Standard | View::HistoryStandard => vec![
            choice(
                locale.text(Key::ChinaStandard),
                units.china,
                Action::China(true),
            ),
            choice(
                locale.text(Key::UsStandard),
                !units.china,
                Action::China(false),
            ),
        ],
        View::Temperature => vec![
            choice("°C", !units.fahrenheit, Action::Fahrenheit(false)),
            choice("°F", units.fahrenheit, Action::Fahrenheit(true)),
        ],
        View::Tvoc => VocUnit::OPTIONS
            .iter()
            .map(|&unit| choice(unit.label(), unit == units.tvoc, Action::Tvoc(unit)))
            .collect(),
    };
    let mut page: Vec<_> = items.into_iter().map(Node::from).collect();
    if matches!(view, View::Standard | View::HistoryStandard) {
        let note = locale.text(Key::AirStandardNote).into();
        page.push(Node::paragraph(note, Tone::Muted, text));
    }
    Node::column(page).list(settings::LIST.min, settings::WIDTH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::geometry::point;
    use crate::SENSORS;

    #[test]
    fn imports_application_settings_and_rejects_invalid_json_units() {
        let backup = Units::from_vendor("[application]\nstandard=16385\ntemperature_unit=12289\ntvoc_unit=12292\n[other]\nstandard=16384");
        assert_eq!(
            backup,
            Units {
                tvoc: VocUnit::MgM3,
                ..Units::default()
            }
        );
        let other = Units::from_vendor("standard=16384\ntemperature_unit = 12290\ntvoc_unit=12294");
        assert!(other.valid() && other.china && other.fahrenheit);
        assert_eq!(other.tvoc, VocUnit::Ppm);
        assert_eq!(
            Units::from_vendor("tvoc_unit=12293\ntvoc_unit=0"),
            Units::default()
        );
        let json = serde_json::to_string(&other).unwrap();
        assert_eq!(serde_json::from_str::<Units>(&json).unwrap(), other);
        assert!(serde_json::from_str::<Units>(r#"{"tvoc":"bogus"}"#).is_err());
    }

    #[test]
    fn sensor_text_matches_qt5_after_each_unit_conversion() {
        let mut units = Units::default();
        for (sensor, raw, expected) in [
            (0, 98.5, "99"),
            (2, 800.5, "801"),
            (3, 32.25, "32.3"),
            (4, -2.25, "-2.3"),
            (4, 2.25, "2.3"),
            (4, 2.35, "2.3"), // f32 immediately below 2.35
            (4, -0.0, "0.0"),
            (4, -0.01, "-0.0"),
            (1, 62.5, "63"),
        ] {
            assert_eq!(units.format(SENSORS[sensor], raw), expected);
        }
        units.fahrenheit = true;
        assert_eq!(units.format(Sensor::Temperature, -19.75), "-3.5");
        assert_eq!(units.format(Sensor::Temperature, -16.75), "1.9");
        units.tvoc = VocUnit::Ppm;
        assert_eq!(units.format(Sensor::Tvoc, 98.5), "0.098");
        assert_eq!(units.format(Sensor::Tvoc, 62.5), "0.063");
        units.tvoc = VocUnit::MgM3;
        assert_eq!(units.format(Sensor::Tvoc, 348.61), "1.593");
        assert_eq!(units.format(Sensor::Tvoc, 704.33), "3.220");
    }

    #[test]
    fn voc_units_have_distinct_precision_and_firmware_limits() {
        let mut units = Units::default();
        assert_eq!(units.label(Sensor::Tvoc), "ppb");
        assert_eq!(units.format(Sensor::Tvoc, 299.87), "300");
        units.tvoc = VocUnit::Ppm;
        assert_eq!(units.label(Sensor::Tvoc), "ppm");
        assert_eq!(units.format(Sensor::Tvoc, 299.87), "0.300");
        assert_eq!(units.limit(Sensor::Tvoc, 2000.), "2.000");
        units.tvoc = VocUnit::MgM3;
        assert_eq!(units.label(Sensor::Tvoc), "mg/m³");
        for (raw, expected) in [
            (0., "0.005"),
            (218.77, "1.000"),
            (2187., "9.999"),
            (99999., "--"),
            (f64::NAN, "--"),
            (f64::INFINITY, "--"),
        ] {
            assert_eq!(units.format(Sensor::Tvoc, raw), expected);
        }
        assert_eq!(units.convert(Sensor::Tvoc, f64::INFINITY), f64::INFINITY);
    }

    #[test]
    fn fahrenheit_only_changes_temperature() {
        let units = Units {
            fahrenheit: true,
            ..Units::default()
        };
        assert_eq!(units.label(Sensor::Temperature), "°F");
        assert_eq!(units.format(Sensor::Temperature, -40.), "-40.0");
        assert_eq!(units.format(Sensor::Temperature, 0.), "32.0");
        assert_eq!(units.limit(Sensor::Temperature, 20.), "68");
        assert_eq!(units.limit(Sensor::Temperature, 26.5), "79.7");
        assert_eq!(units.format(Sensor::Humidity, 27.), "27.0");
        assert_eq!(units.format(Sensor::Co2, 743.), "743");
        assert_eq!(units.format(Sensor::Pm25, 20.), "20");
    }

    #[test]
    fn choices_persist_when_returning_and_gaps_are_inert() {
        fn tap(nav: &mut App, x: f32, y: f32) -> bool {
            nav.input(crate::touch::Pointer::Down(point(x, y)));
            nav.input(crate::touch::Pointer::Up(point(x, y)))
        }
        let mut nav = App::co2();
        nav.navigation.page = Page::Units(View::Main);
        assert!(!tap(&mut nav, 300., 210.));
        assert!(!nav.units_input(View::Main, point(300., 199.), point(300., 202.)));
        assert!(tap(&mut nav, 300., 160.));
        assert!(tap(&mut nav, 300., 260.));
        assert_eq!(nav.navigation.page, Page::Units(View::Temperature));
        assert!(tap(&mut nav, 60., 60.));
        assert!(tap(&mut nav, 300., 260.));
        assert!(tap(&mut nav, 300., 360.));
        assert_eq!(nav.navigation.page, Page::Units(View::Tvoc));
        assert!(tap(&mut nav, 60., 60.));
        assert!(tap(&mut nav, 60., 60.));
        assert_eq!(nav.navigation.page, Page::Menu);
        nav.navigation.page = Page::Units(View::Standard);
        assert!(tap(&mut nav, 300., 160.));
        assert!(tap(&mut nav, 60., 60.));
        assert_eq!(nav.navigation.page, Page::Menu);
        assert_eq!(
            nav.screen.prefs.units,
            Units {
                china: true,
                fahrenheit: true,
                tvoc: VocUnit::Ppm
            }
        );
    }
}
