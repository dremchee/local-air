//! A weather profile is private: a provider URL may contain a token.
mod named;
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

impl Kind {
    pub fn current_only(self) -> bool {
        matches!(
            self,
            Self::Json | Self::WeatherApi | Self::OpenWeather | Self::MetNorway | Self::Wttr
        )
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    active: Config,
    custom: Option<Config>,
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
            | Kind::OpenWeather => true,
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

    pub(crate) fn load(dir: &Path) -> crate::Result<(Self, Option<Self>)> {
        use std::os::unix::fs::MetadataExt;
        let data = air_offsets::profile::read(
            &dir.join("weather.json"),
            fs::symlink_metadata(dir)?.uid(),
        )?;
        let Stored {
            active: config,
            custom,
        } = match serde_json::from_slice(&data) {
            Ok(profile) => profile,
            Err(_) => Stored {
                active: serde_json::from_slice(&data)?,
                custom: None,
            },
        };
        if !config.valid()
            || custom
                .as_ref()
                .is_some_and(|c| c.kind != Kind::Json || !c.valid())
        {
            return Err("invalid weather profile".into());
        }
        Ok((config, custom))
    }

    pub(crate) fn save(&self, dir: &Path, custom: Option<&Self>) -> crate::Result<()> {
        if !self.valid() {
            return Err("invalid weather profile".into());
        }
        let path = dir.join("weather.json");
        let (tmp, mut file) = crate::app::profile::temporary(&path)?;
        let result = (|| -> crate::Result<()> {
            let saved = Stored {
                active: self.clone(),
                custom: custom.filter(|_| self.kind != Kind::Json).cloned(),
            };
            file.write_all(&serde_json::to_vec(&saved)?)?;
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
