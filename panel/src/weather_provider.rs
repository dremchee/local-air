//! A weather profile is private: a provider URL may contain a token.
mod named;
use crate::locale::{Key, Locale};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write, net::SocketAddrV4, path::Path};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Off,
    OpenMeteo,
    OpenMeteoDirect,
    Local,
    Json,
    MetNorway,
    Wttr,
    WeatherApi,
    OpenWeather,
    VisualCrossing,
    PirateWeather,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fields {
    pub temperature: String,
    pub aqi: String,
    pub uv: String,
    pub sky: String,
    pub name: String,
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            temperature: "temperature".into(),
            aqi: String::new(),
            uv: String::new(),
            sky: String::new(),
            name: String::new(),
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub kind: Kind,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub query: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub fields: Fields,
}

// Display order shared by the LCD and the web form. The two custom formats
// share one additional row after the built-in choices.
pub(crate) const BUILTIN: [Kind; 8] = [
    Kind::Off,
    Kind::OpenMeteoDirect,
    Kind::MetNorway,
    Kind::Wttr,
    Kind::WeatherApi,
    Kind::OpenWeather,
    Kind::VisualCrossing,
    Kind::PirateWeather,
];

pub(crate) fn source(kind: Kind, locale: Locale) -> &'static str {
    match kind {
        Kind::Off => locale.text(Key::Disabled),
        Kind::OpenMeteo | Kind::OpenMeteoDirect => "Open-Meteo",
        Kind::Local => locale.text(Key::WeatherLocal),
        Kind::Json => locale.text(Key::WeatherJson),
        Kind::WeatherApi => "WeatherAPI.com",
        Kind::OpenWeather => "OpenWeather",
        Kind::VisualCrossing => "Visual Crossing",
        Kind::PirateWeather => "Pirate Weather",
        Kind::MetNorway => "MET Norway",
        Kind::Wttr => "wttr.in",
    }
}

impl Kind {
    pub fn keyed(self) -> bool {
        matches!(
            self,
            Self::WeatherApi | Self::OpenWeather | Self::VisualCrossing | Self::PirateWeather
        )
    }

    pub(crate) fn named_forecast(self) -> bool {
        matches!(
            self,
            Self::MetNorway | Self::VisualCrossing | Self::PirateWeather
        )
    }

    pub fn web(self) -> bool {
        self.keyed() || self.custom()
    }

    /// The local forecast server and the JSON feed share one "custom source" slot.
    pub fn custom(self) -> bool {
        matches!(self, Self::Local | Self::Json)
    }

    pub(crate) fn supports_legacy_city(self) -> bool {
        self.current_only() || self == Self::MetNorway
    }

    pub fn current_only(self) -> bool {
        matches!(
            self,
            Self::Json | Self::WeatherApi | Self::OpenWeather | Self::Wttr
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    active: Config,
    custom: Option<Config>,
    // Inactive local and keyed profiles, so the LCD can switch back to them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    saved: Vec<Config>,
}

impl Config {
    /// Used only when no profile exists. Explicit Off and invalid profiles stay off.
    pub fn initial() -> Self {
        Self {
            kind: Kind::OpenMeteoDirect,
            ..Self::default()
        }
    }

    pub(crate) fn follows_city(&self) -> bool {
        match self.kind {
            Kind::OpenMeteoDirect
            | Kind::MetNorway
            | Kind::Wttr
            | Kind::WeatherApi
            | Kind::OpenWeather
            | Kind::VisualCrossing
            | Kind::PirateWeather => true,
            Kind::Json | Kind::Local => self.url.contains("{lat}") || self.url.contains("{lon}"),
            _ => false,
        }
    }

    // Only the path/query can use coordinates. Never interpolate a host or credentials.
    fn custom_url_valid(&self) -> bool {
        let Some((_, rest)) = self.url.split_once("://") else {
            return false;
        };
        let authority = rest.split(['/', '?']).next().unwrap_or_default();
        if authority.contains(['{', '}'])
            || self.url.contains("{lat}") != self.url.contains("{lon}")
        {
            return false;
        }
        let sample = self.url.replace("{lat}", "0").replace("{lon}", "0");
        !sample.contains(['{', '}']) && crate::outdoor::valid_url(&sample)
    }

    /// Profiles that replace each other: the same kind, or both custom sources.
    pub(crate) fn same_slot(&self, other: &Self) -> bool {
        self.kind == other.kind || (self.kind.custom() && other.kind.custom())
    }

    /// The URL a single web check requests for a web-configured source.
    pub(crate) fn target(&self, city: crate::location::Selection) -> Option<String> {
        match self.kind {
            Kind::Local | Kind::Json => self.url_for(city),
            kind if kind.keyed() => self.named_for(city),
            _ => None,
        }
    }

    pub(crate) fn url_for(&self, city: crate::location::Selection) -> Option<String> {
        if !self.custom_url_valid() {
            return None;
        }
        if !self.follows_city() {
            return Some(self.url.clone());
        }
        let (lat, lon) = city.coordinates()?;
        let url = self
            .url
            .replace("{lat}", &lat.to_string())
            .replace("{lon}", &lon.to_string());
        crate::outdoor::valid_url(&url).then_some(url)
    }

    pub fn valid(&self) -> bool {
        let f = &self.fields;
        if self.url.len() > 512
            || self
                .url
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
        {
            return false;
        }
        match self.kind {
            Kind::Off => self.url.is_empty(),
            Kind::OpenMeteoDirect => {
                self.url.is_empty()
                    && self.api_key.is_empty()
                    && self.query.is_empty()
                    && self.label.is_empty()
            }
            Kind::OpenMeteo => self
                .url
                .parse::<SocketAddrV4>()
                .is_ok_and(|a| a.port() != 0 && (a.ip().is_loopback() || a.ip().is_private())),
            Kind::VisualCrossing | Kind::PirateWeather => {
                self.url.is_empty()
                    && self.query.is_empty()
                    && self.label.is_empty()
                    && self.valid_credentials()
            }
            Kind::MetNorway | Kind::Wttr | Kind::WeatherApi | Kind::OpenWeather => {
                self.url.is_empty()
                    && if self.query.is_empty() {
                        self.label.is_empty() && self.valid_credentials()
                    } else {
                        self.named_url().is_some()
                    }
            }
            Kind::Local | Kind::Json => {
                self.custom_url_valid()
                    && (self.kind != Kind::Json
                        || (!f.temperature.is_empty()
                            && [&f.temperature, &f.aqi, &f.uv, &f.name, &f.sky]
                                .iter()
                                .all(|s| {
                                    s.len() <= 96
                                        && s.trim() == *s
                                        && !s.chars().any(char::is_control)
                                })))
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn load(dir: &Path) -> crate::Result<(Self, Option<Self>)> {
        let (config, profiles) = Self::load_all(dir)?;
        let custom = profiles.into_iter().find(|p| p.kind == Kind::Json);
        Ok((config, custom))
    }

    /// Returns the active profile and every stored web profile, the active one included.
    pub(crate) fn load_all(dir: &Path) -> crate::Result<(Self, Vec<Self>)> {
        use std::os::unix::fs::MetadataExt;
        let data = air_offsets::profile::read(
            &dir.join("weather.json"),
            fs::symlink_metadata(dir)?.uid(),
        )?;
        let Stored {
            active: config,
            custom,
            saved,
        } = match serde_json::from_slice(&data) {
            Ok(profile) => profile,
            Err(_) => Stored {
                active: serde_json::from_slice(&data)?,
                custom: None,
                saved: Vec::new(),
            },
        };
        let slots_valid = custom.as_ref().is_none_or(|c| c.kind == Kind::Json)
            && saved.iter().all(|p| p.kind.web() && p.kind != Kind::Json);
        let mut profiles: Vec<Self> = custom.into_iter().chain(saved).collect();
        let duplicate = profiles
            .iter()
            .enumerate()
            .any(|(i, p)| profiles[..i].iter().any(|q| q.kind == p.kind));
        if !config.valid() || !slots_valid || duplicate || !profiles.iter().all(Self::valid) {
            return Err("invalid weather profile".into());
        }
        if config.kind.web() {
            profiles.retain(|p| !p.same_slot(&config));
            profiles.push(config.clone());
        }
        Ok((config, profiles))
    }

    #[cfg(test)]
    pub(crate) fn save(&self, dir: &Path, custom: Option<&Self>) -> crate::Result<()> {
        self.save_all(dir, &custom.into_iter().cloned().collect::<Vec<_>>())
    }

    /// Stores the active profile and the other web profiles. Each kind is kept once.
    pub(crate) fn save_all(&self, dir: &Path, profiles: &[Self]) -> crate::Result<()> {
        if !self.valid() {
            return Err("invalid weather profile".into());
        }
        let others = || {
            profiles
                .iter()
                .filter(|p| !p.same_slot(self) && p.kind.web() && p.valid())
        };
        let mut saved: Vec<Self> = Vec::new();
        for p in others().filter(|p| p.kind != Kind::Json) {
            if !saved.iter().any(|q| q.kind == p.kind) {
                saved.push(p.clone());
            }
        }
        let path = dir.join("weather.json");
        let (tmp, mut file) = crate::app::profile::temporary(&path)?;
        let result = (|| -> crate::Result<()> {
            let stored = Stored {
                active: self.clone(),
                custom: others().find(|p| p.kind == Kind::Json).cloned(),
                saved,
            };
            file.write_all(&serde_json::to_vec(&stored)?)?;
            file.sync_all()?;
            fs::rename(&tmp, &path)?;
            fs::File::open(dir)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn profile(kind: Kind, value: &str) -> Config {
        let mut c = Config {
            kind,
            ..Default::default()
        };
        if kind.keyed() {
            c.api_key = value.into();
        } else {
            c.url = format!("http://192.168.1.2/{value}");
        }
        c
    }

    #[test]
    fn inactive_web_profiles_survive_a_switch_and_old_files_still_load() {
        let dir = std::env::temp_dir().join(format!("weather-profiles-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let json = profile(Kind::Json, "json");
        let local = profile(Kind::Local, "local");
        let key = profile(Kind::WeatherApi, "key-1");
        let active = Config {
            kind: Kind::Wttr,
            ..Default::default()
        };
        let all = [
            json.clone(),
            local.clone(),
            key.clone(),
            profile(Kind::Local, "dup"),
        ];
        active.save_all(&dir, &all).unwrap();
        let (loaded, profiles) = Config::load_all(&dir).unwrap();
        assert!(loaded == active && profiles == [json.clone(), local.clone(), key.clone()]);
        assert!(Config::load(&dir).unwrap().1 == Some(json.clone()));

        // The active profile is stored once and listed last.
        key.save_all(&dir, &profiles).unwrap();
        let text = fs::read_to_string(dir.join("weather.json")).unwrap();
        assert_eq!(text.matches("key-1").count(), 1);
        assert!(Config::load_all(&dir).unwrap().1 == [json.clone(), local.clone(), key.clone()]);

        // Activating one custom format replaces the other.
        json.save_all(&dir, &[local.clone(), key.clone()]).unwrap();
        assert!(Config::load_all(&dir).unwrap().1 == [key, json.clone()]);

        // A profile written before stored web profiles existed.
        fs::write(
            dir.join("weather.json"),
            serde_json::to_vec(&json!({"active":active,"custom":json})).unwrap(),
        )
        .unwrap();
        assert!(Config::load_all(&dir).unwrap().1 == [json.clone()]);
        for bad in [
            json!({"active":active,"custom":null,"saved":[json]}),
            json!({"active":active,"custom":null,"saved":[active]}),
            json!({"active":active,"custom":null,"saved":[profile(Kind::Local, "a"), profile(Kind::Local, "b")]}),
        ] {
            fs::write(dir.join("weather.json"), serde_json::to_vec(&bad).unwrap()).unwrap();
            assert!(Config::load_all(&dir).is_err(), "{bad}");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
