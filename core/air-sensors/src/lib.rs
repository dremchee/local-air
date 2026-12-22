//! One place that knows what a CGS1 measurement is. The collector, the
//! panel, the web panel, MQTT and packages read these facts instead of
//! keeping their own copies. Names, colors and screen order stay in the
//! panel. See `docs/SENSORS.md`.
#![forbid(unsafe_code)]

pub mod archive;
pub mod state;

/// A physical measurement of the CGS1.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Sensor {
    Pm25,
    Tvoc,
    Co2,
    Humidity,
    Temperature,
}

/// A comfort value derived from several sensors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Index {
    /// Predicted mean vote, from temperature and humidity.
    Pmv,
    /// Percentage of acceptable occupants, from CO2.
    Poa,
}

/// Anything with a history and a quality scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Metric {
    Sensor(Sensor),
    Index(Index),
}

/// The PM2.5 scale the owner chose. Other sensors have one scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standard {
    #[default]
    Us,
    China,
}

/// How Home Assistant should present a sensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeAssistant {
    pub name: &'static str,
    pub device_class: &'static str,
    pub unit: &'static str,
}

impl Sensor {
    /// Every sensor, for loops. No stored format depends on this order:
    /// each one keeps its own table next to the format.
    pub const ALL: [Self; 5] = [
        Self::Pm25,
        Self::Tvoc,
        Self::Co2,
        Self::Humidity,
        Self::Temperature,
    ];

    /// The stable key of JSON, MQTT topics, history columns and packages.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Pm25 => "pm25",
            Self::Tvoc => "tvoc",
            Self::Co2 => "co2",
            Self::Humidity => "humidity",
            Self::Temperature => "temperature",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    /// The chemical formula with its subscript, such as CO and 2, so every
    /// screen draws CO₂ the same way. None for a sensor without one.
    pub const fn formula(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Co2 => Some(("CO", "2")),
            _ => None,
        }
    }

    /// The unit the collector stores and the history keeps.
    pub const fn unit(self) -> &'static str {
        match self {
            Self::Pm25 => "μg/m³",
            Self::Tvoc => "ppb",
            Self::Co2 => "ppm",
            Self::Humidity => "%",
            Self::Temperature => "°C",
        }
    }

    /// Inclusive upper limits of the quality grades in the stored unit. The
    /// last grade has no upper limit.
    pub const fn bands(self, standard: Standard) -> &'static [f64] {
        match (self, standard) {
            (Self::Pm25, Standard::Us) => &bands::PM25,
            (Self::Pm25, Standard::China) => &bands::PM25_CN,
            (Self::Tvoc, _) => &bands::TVOC,
            (Self::Co2, _) => &bands::CO2,
            (Self::Humidity, _) => &bands::HUMIDITY,
            (Self::Temperature, _) => &bands::TEMPERATURE,
        }
    }

    /// The largest fixed correction the owner may set, in the stored unit.
    /// TVOC keeps its ppb limit from version 1 profiles.
    pub const fn max_offset(self) -> i32 {
        match self {
            Self::Pm25 => 999,
            Self::Tvoc => 2187,
            Self::Co2 => 9999,
            Self::Humidity => 100,
            Self::Temperature => 60,
        }
    }

    /// Whether a correction may be a percentage of the reading. A percentage
    /// of a temperature depends on its scale, so temperature takes degrees.
    pub const fn percent_offset(self) -> bool {
        !matches!(self, Self::Temperature)
    }

    pub const fn home_assistant(self) -> HomeAssistant {
        let (name, device_class) = match self {
            Self::Pm25 => ("PM2.5", "pm25"),
            Self::Tvoc => ("TVOC", "volatile_organic_compounds_parts"),
            Self::Co2 => ("CO₂", "carbon_dioxide"),
            Self::Humidity => ("Humidity", "humidity"),
            Self::Temperature => ("Temperature", "temperature"),
        };
        HomeAssistant {
            name,
            device_class,
            unit: self.unit(),
        }
    }

    /// The comfort index this sensor feeds, shown next to its reading.
    pub const fn index(self) -> Option<Index> {
        match self {
            Self::Co2 => Some(Index::Poa),
            Self::Humidity | Self::Temperature => Some(Index::Pmv),
            Self::Pm25 | Self::Tvoc => None,
        }
    }
}

impl Index {
    pub const ALL: [Self; 2] = [Self::Pmv, Self::Poa];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Pmv => "pmv",
            Self::Poa => "poa",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.key() == key)
    }

    pub const fn bands(self) -> &'static [f64] {
        match self {
            Self::Pmv => &bands::PMV,
            Self::Poa => &bands::POA,
        }
    }
}

impl Metric {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Sensor(s) => s.key(),
            Self::Index(i) => i.key(),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Sensor::from_key(key)
            .map(Self::Sensor)
            .or_else(|| Index::from_key(key).map(Self::Index))
    }
}

/// The quality limits, in the stored unit of each measurement.
pub mod bands {
    pub const CO2: [f64; 3] = [1000., 2000., 3000.];
    pub const TEMPERATURE: [f64; 4] = [20., 23., 26.5, 28.];
    pub const HUMIDITY: [f64; 4] = [20., 40., 60., 85.];
    pub const TVOC: [f64; 4] = [65., 220., 660., 2000.];
    pub const PM25: [f64; 5] = [9., 35., 55., 125., 255.];
    pub const PM25_CN: [f64; 5] = [35., 75., 115., 150., 250.];
    pub const PMV: [f64; 6] = [-2.5, -1.5, -0.5, 0.5, 1.5, 2.5];
    pub const POA: [f64; 1] = [80.];
}

/// The stock firmware's display conversion of TVOC from ppb to mg/m³
/// (unit 0x3004). The sensor's top reading maps to the top of the scale.
/// Callers keep their own float width, so these stay constants.
pub mod tvoc {
    /// The highest reading of the SGP sensor in ppb.
    pub const PPB_MAX: f64 = 2187.;
    pub const PPB_PER_MG_M3: f64 = 218.77;
    pub const MG_M3_MIN: f64 = 0.005;
    pub const MG_M3_MAX: f64 = 9.999;
}

#[cfg(test)]
mod tests;
