use super::{Config, Kind};
use crate::location::Selection;
use std::fmt::Write;

fn encode(query: &str) -> String {
    let mut result = String::new();
    for b in query.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            result.push(char::from(b));
        } else {
            write!(result, "%{b:02X}").unwrap();
        }
    }
    result
}

fn coordinate(value: &str, limit: f64) -> Option<f64> {
    let n = value.trim().parse::<f64>().ok()?;
    (n.abs() <= limit).then_some(n)
}

// MET Norway asks clients to truncate coordinates to at most four decimals.
fn met_coordinate(value: f64) -> String {
    let mut s = value.to_string();
    if let Some(i) = s.find('.') {
        s.truncate(i + 5);
    }
    s
}

impl Config {
    pub(super) fn valid_credentials(&self) -> bool {
        let key = &self.api_key;
        match self.kind {
            Kind::MetNorway | Kind::Wttr => {
                let label = &self.label;
                key.is_empty()
                    && (label.is_empty()
                        || (label.trim() == label
                            && label.chars().count() <= 48
                            && label.chars().any(char::is_alphabetic)
                            && label.chars().all(|c| {
                                c.is_alphabetic() || c.is_ascii_digit() || " -.'’‑".contains(c)
                            })))
            }
            kind if kind.keyed() => {
                (1..=128).contains(&key.len())
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            }
            _ => false,
        }
    }

    pub(crate) fn named_for(&self, city: Selection) -> Option<String> {
        if city.key().is_none() {
            // Existing profiles may predate the shared city setting.
            return self.named_url();
        }
        let (lat, lon) = city.coordinates()?;
        self.build_url(&format!("{lat},{lon}"))
    }

    pub(crate) fn named_url(&self) -> Option<String> {
        self.build_url(&self.query)
    }

    fn build_url(&self, query: &str) -> Option<String> {
        let key = &self.api_key;
        if !self.valid_credentials()
            || !(1..=96).contains(&query.len())
            || query.trim() != query
            || query.chars().any(char::is_control)
        {
            return None;
        }
        let first = query.split(',').next()?;
        let location = if first.trim().parse::<f64>().is_ok() {
            let (lat, lon) = query.split_once(',')?;
            let lat = coordinate(lat, 90.)?;
            let lon = coordinate(lon, 180.)?;
            match self.kind {
                Kind::OpenWeather => format!("lat={lat}&lon={lon}"),
                Kind::MetNorway => {
                    format!("lat={}&lon={}", met_coordinate(lat), met_coordinate(lon))
                }
                Kind::Wttr | Kind::VisualCrossing | Kind::PirateWeather => format!("{lat},{lon}"),
                _ => format!("q={lat},{lon}"),
            }
        } else {
            if !first.chars().any(char::is_alphabetic)
                || query.split(',').any(|s| s.trim().is_empty())
                || !query
                    .chars()
                    .all(|c| c.is_alphanumeric() || " ,.-'’‑".contains(c))
            {
                return None;
            }
            match self.kind {
                Kind::MetNorway | Kind::VisualCrossing | Kind::PirateWeather => return None,
                Kind::Wttr => encode(query),
                _ => format!("q={}", encode(query)),
            }
        };
        match self.kind {
            Kind::MetNorway => Some(format!(
                "https://api.met.no/weatherapi/locationforecast/2.0/compact?{location}"
            )),
            Kind::VisualCrossing => Some(format!(
                "https://weather.visualcrossing.com/VisualCrossingWebServices/rest/services/timeline/{location}?unitGroup=metric&include=days,hours&elements=datetimeEpoch,temp,tempmin,tempmax,icon,uvindex&contentType=json&key={key}"
            )),
            Kind::PirateWeather => Some(format!(
                "https://api.pirateweather.net/forecast/{key}/{location}?units=si&exclude=currently,minutely,alerts,flags"
            )),
            Kind::Wttr => Some(format!("https://wttr.in/{location}?format=j2")),
            Kind::WeatherApi => Some(format!(
                "https://api.weatherapi.com/v1/current.json?{location}&aqi=no&key={key}"
            )),
            Kind::OpenWeather => Some(format!(
                "https://api.openweathermap.org/data/2.5/weather?{location}&units=metric&appid={key}"
            )),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(kind: Kind, name: &str) -> Config {
        Config {
            kind,
            api_key: "test-key".into(),
            query: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn fixed_hosts_and_encoded_cities() {
        assert_eq!(config(Kind::WeatherApi, "São Paulo,BR").named_url().unwrap(),
            "https://api.weatherapi.com/v1/current.json?q=S%C3%A3o%20Paulo%2CBR&aqi=no&key=test-key");
        assert_eq!(config(Kind::OpenWeather, "Ryazan,RU").named_url().unwrap(),
            "https://api.openweathermap.org/data/2.5/weather?q=Ryazan%2CRU&units=metric&appid=test-key");
        assert!(config(Kind::Json, "London").named_url().is_none());
    }

    #[test]
    fn coordinates_and_invalid_parameters() {
        for kind in [Kind::WeatherApi, Kind::OpenWeather] {
            let url = config(kind, "54.62696, 39.70415").named_url().unwrap();
            assert!(url.contains(if kind == Kind::OpenWeather {
                "?lat=54.62696&lon=39.70415&"
            } else {
                "?q=54.62696,39.70415&"
            }));
            for query in [
                "", "NaN,0", "-91,0", "0,181", "0,x", "a&key=b", "auto:ip", "London,",
            ] {
                assert!(config(kind, query).named_url().is_none());
            }
            for key in ["", "abc&x=1", "https://example.com", "abc\n"] {
                let mut c = config(kind, "London");
                c.api_key = key.into();
                assert!(c.named_url().is_none());
            }
        }
    }

    #[test]
    fn public_services_reject_keys_and_keep_location_in_bounds() {
        let mut c = config(Kind::MetNorway, "54.62696, -39.70415");
        assert!(c.named_url().is_none());
        c.api_key.clear();
        assert_eq!(
            c.named_url().unwrap(),
            "https://api.met.no/weatherapi/locationforecast/2.0/compact?lat=54.6269&lon=-39.7041"
        );
        c.query = "New York".into();
        assert!(c.named_url().is_none());
        c.kind = Kind::Wttr;
        assert_eq!(
            c.named_url().unwrap(),
            "https://wttr.in/New%20York?format=j2"
        );
        c.query = "54.62696,39.70415".into();
        assert_eq!(
            c.named_url().unwrap(),
            "https://wttr.in/54.62696,39.70415?format=j2"
        );
        c.api_key = "secret".into();
        assert!(c.named_url().is_none());
        c.api_key.clear();
        for bad in ["../London", "Ryazan?format=j1", "99,0"] {
            c.query = bad.into();
            assert!(c.named_url().is_none());
        }
    }
}
