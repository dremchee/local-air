//! Display settings. Keep sensor readings, history and quality thresholds in native units.
mod view;
use crate::locale::{Key, Locale};
use crate::nav::{Navigation, Page};
use crate::settings;
use air_ui::widget::list::{Item, Line, List};
use egui::Pos2;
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

    pub fn localized_label(self, i: usize, locale: crate::locale::Locale) -> &'static str {
        if i == 0 {
            locale.text(crate::locale::Key::Micrograms)
        } else {
            self.label(i)
        }
    }
    pub fn label(self, i: usize) -> &'static str {
        match i {
            0 => crate::locale::Locale::Ru.text(crate::locale::Key::Micrograms),
            1 => self.tvoc.label(),
            2 => "ppm",
            3 => "%",
            4 if self.fahrenheit => "°F",
            4 => "°C",
            _ => "",
        }
    }

    pub fn convert(self, i: usize, raw: f64) -> f64 {
        if !raw.is_finite() || raw.abs() >= 99999. {
            return raw;
        }
        match i {
            // CGS1 AirHandler uses a special upper endpoint (also see air_service::tvoc).
            1 => match self.tvoc {
                VocUnit::MgM3 if raw == 2187. => 9.999,
                VocUnit::MgM3 => (raw / 218.77).clamp(0.005, 9.999),
                VocUnit::Ppm => raw / 1000.,
                VocUnit::Ppb => raw,
            },
            4 if self.fahrenheit => raw.mul_add(1.8, 32.),
            _ => raw,
        }
    }

    pub fn format(self, i: usize, raw: f64) -> String {
        if !raw.is_finite() || raw.abs() >= 99999. {
            return "--".into();
        }
        // AirData and AirHandler both narrow the input and the converted
        // result to f32. Leave the native measurement intact for grading.
        let raw = raw as f32;
        let (value, places) = match i {
            1 if self.tvoc == VocUnit::Ppm => (raw / 1000., 3),
            1 if self.tvoc == VocUnit::MgM3 => (self.convert(i, raw.into()) as f32, 3),
            3 | 4 => (self.convert(i, raw.into()) as f32, 1),
            _ => (raw, 0),
        };
        crate::app::measurements::sensor_text(value, places)
    }

    pub fn limit(self, i: usize, raw: f64) -> String {
        let mut limit = self.format(i, raw);
        if limit.ends_with(".0") {
            limit.truncate(limit.len() - 2);
        }
        limit
    }
}

impl Navigation {
    pub(crate) fn units_back(&mut self, view: View) {
        self.go_back(match view {
            View::Main | View::Standard => Page::Menu,
            View::HistoryStandard => Page::Legend,
            View::Temperature | View::Tvoc => Page::Units(View::Main),
        });
    }

    pub(crate) fn units_input(&mut self, view: View, start: Pos2, end: Pos2) -> bool {
        let prefs = &self.screen.prefs;
        let Some(action) = list(view, &prefs.units, prefs.locale)
            .tap(start, end)
            .copied()
        else {
            return false;
        };
        let units = &mut self.screen.prefs.units;
        match action {
            Action::Open(view) => self.page = Page::Units(view),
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

/// The lines of a units page. The air standard page adds a note below them.
pub fn list(view: View, units: &Units, locale: Locale) -> List<'static, Action> {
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
                units.label(4),
                Action::Open(View::Temperature),
            ),
            link("tVOC", units.label(1), Action::Open(View::Tvoc)),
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
    List::new(settings::LIST_ROWS, items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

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
            assert_eq!(units.format(sensor, raw), expected);
        }
        units.fahrenheit = true;
        assert_eq!(units.format(4, -19.75), "-3.5");
        assert_eq!(units.format(4, -16.75), "1.9");
        units.tvoc = VocUnit::Ppm;
        assert_eq!(units.format(1, 98.5), "0.098");
        assert_eq!(units.format(1, 62.5), "0.063");
        units.tvoc = VocUnit::MgM3;
        assert_eq!(units.format(1, 348.61), "1.593");
        assert_eq!(units.format(1, 704.33), "3.220");
    }

    #[test]
    fn voc_units_have_distinct_precision_and_firmware_limits() {
        let mut units = Units::default();
        assert_eq!(units.label(1), "ppb");
        assert_eq!(units.format(1, 299.87), "300");
        units.tvoc = VocUnit::Ppm;
        assert_eq!(units.label(1), "ppm");
        assert_eq!(units.format(1, 299.87), "0.300");
        assert_eq!(units.limit(1, 2000.), "2.000");
        units.tvoc = VocUnit::MgM3;
        assert_eq!(units.label(1), "mg/m³");
        for (raw, expected) in [
            (0., "0.005"),
            (218.77, "1.000"),
            (2187., "9.999"),
            (99999., "--"),
            (f64::NAN, "--"),
            (f64::INFINITY, "--"),
        ] {
            assert_eq!(units.format(1, raw), expected);
        }
        assert_eq!(units.convert(1, f64::INFINITY), f64::INFINITY);
    }

    #[test]
    fn fahrenheit_only_changes_temperature() {
        let units = Units {
            fahrenheit: true,
            ..Units::default()
        };
        assert_eq!(units.label(4), "°F");
        assert_eq!(units.format(4, -40.), "-40.0");
        assert_eq!(units.format(4, 0.), "32.0");
        assert_eq!(units.limit(4, 20.), "68");
        assert_eq!(units.limit(4, 26.5), "79.7");
        assert_eq!(units.format(3, 27.), "27.0");
        assert_eq!(units.format(2, 743.), "743");
        assert_eq!(units.format(0, 20.), "20");
    }

    #[test]
    fn choices_persist_when_returning_and_gaps_are_inert() {
        fn tap(nav: &mut Navigation, x: f32, y: f32) -> bool {
            nav.input(crate::touch::Pointer::Down(pos2(x, y)));
            nav.input(crate::touch::Pointer::Up(pos2(x, y)))
        }
        let mut nav = Navigation::co2();
        nav.page = Page::Units(View::Main);
        assert!(!tap(&mut nav, 300., 210.));
        assert!(!nav.units_input(View::Main, pos2(300., 199.), pos2(300., 202.)));
        assert!(tap(&mut nav, 300., 160.));
        assert!(tap(&mut nav, 300., 260.));
        assert_eq!(nav.page, Page::Units(View::Temperature));
        assert!(tap(&mut nav, 60., 60.));
        assert!(tap(&mut nav, 300., 260.));
        assert!(tap(&mut nav, 300., 360.));
        assert_eq!(nav.page, Page::Units(View::Tvoc));
        assert!(tap(&mut nav, 60., 60.));
        assert!(tap(&mut nav, 60., 60.));
        assert_eq!(nav.page, Page::Menu);
        nav.page = Page::Units(View::Standard);
        assert!(tap(&mut nav, 300., 160.));
        assert!(tap(&mut nav, 60., 60.));
        assert_eq!(nav.page, Page::Menu);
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
